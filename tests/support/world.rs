//! The computer of one user, in one temporary folder.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, UNIX_EPOCH};

use rustix::process::Signal;
use serde_json::Value;
use tempfile::TempDir;

use super::agent::{Agent, AgentProfile};
use super::desktop::Desktop;
use super::notifications::Notifications;
use super::output::Output;
use super::packages::{self, PYTHON, Packages};
use super::process::{self, family, is_running};
use super::programs::{CommandRun, Editor};
use super::project::Project;
use super::protocol::{Answer, Role, Wait};
use super::pty::{Pty, Size, WIDE};
use super::server::{Fake, Registry};
use super::service::Service;
use super::terminal::{Tab, TabOfAnOpening, Terminal};
use super::wait::{SOON, look_until, wait_for, wait_up_to};

/// The limit of one command. A rule gives the longest wait of a command, which
/// is the 60 seconds of an opening.
pub(super) const COMMAND_LIMIT: Duration = Duration::from_secs(75);

/// A brief with an order and a condition of completion.
pub const BRIEF: &str = "## Order\n\nDo the work.\n\n## Done when\n\nThe work is done.\n";

/// A text of another author as an output of the program shows it, with the mark
/// in front of each line.
#[must_use]
pub fn marked(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(|line| format!("> {line}")).collect();
    lines.join("\n")
}

/// An entry of `agents.list`: its id, and its text.
fn entry(id: &str, command: &[&str], profile: &str) -> (String, String) {
    let text =
        format!("\n[[agents.list]]\nid = {id:?}\ncommand = {command:?}\nprofile = {profile:?}\n");
    (id.to_owned(), text)
}

/// The files that a new login shell of the user reads, one for each shell.
const LOGIN_FILES: [&str; 3] = ["~/.bash_profile", "~/.profile", "~/.zprofile"];

/// The programs of the host that each test finds on its `PATH`.
const HOST_TOOLS: [&str; 41] = [
    "awk",
    "basename",
    "bash",
    "cat",
    "chmod",
    "comm",
    "cp",
    "cut",
    "date",
    "dirname",
    "env",
    "false",
    "git",
    "grep",
    "head",
    "id",
    "ls",
    "mkdir",
    "mktemp",
    "mv",
    "paste",
    "printf",
    "readlink",
    "realpath",
    "rm",
    "rmdir",
    "sed",
    "sh",
    "sha256sum",
    "sleep",
    "sort",
    "stat",
    "tail",
    "tee",
    "test",
    "touch",
    "tr",
    "true",
    "uname",
    "uniq",
    "wc",
];

/// The file that tells `lark` to start a program for each session.
const SESSIONS_ARE_PROGRAMS: &str = "sessions-are-programs";

/// Each path below a folder, with its mode and its content.
pub type Snapshot = BTreeMap<PathBuf, (u32, Vec<u8>)>;

/// The result of a look at a path, or `None` where nothing is there.
#[track_caller]
fn unless_gone<T>(path: &Path, result: std::io::Result<T>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("{}: {error}", path.display()),
    }
}

/// The fake program that cargo built for this run.
pub(super) fn fake_program() -> PathBuf {
    std::env::var_os("FAKE_PROGRAM").map_or_else(
        || {
            panic!(
                "run the tests with `cargo nextest run`: its configuration builds the fake \
                 programs and gives each test its own processes"
            )
        },
        PathBuf::from,
    )
}

/// The program under test: `AGENTS_ARMY_BIN`, else the build of cargo.
fn program_under_test() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::env::var_os("AGENTS_ARMY_BIN").map_or_else(
        || PathBuf::from(env!("CARGO_BIN_EXE_agents-army")),
        |program| root.join(program),
    )
}

/// The number of the version that this program prints.
#[track_caller]
fn version_of(program: &Path) -> String {
    let output = Command::new(program)
        .arg("--version")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|error| panic!("{}: {error}", program.display()));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let last = text.split_whitespace().last();
    last.unwrap_or_else(|| panic!("no version in `{text}`"))
        .to_owned()
}

/// The program under test with another number of its version. The number has the
/// same length, so nothing in the file moves.
#[track_caller]
fn content_of_another_version() -> Vec<u8> {
    let program = program_under_test();
    let own = version_of(&program);
    let last = if own.ends_with('9') { "8" } else { "9" };
    let other = format!("{}{last}", &own[..own.len() - 1]);
    let mut content = fs::read(&program).unwrap();
    let mut at = 0;
    while at + own.len() <= content.len() {
        if content[at] == own.as_bytes()[0] && content[at..].starts_with(own.as_bytes()) {
            content[at..at + own.len()].copy_from_slice(other.as_bytes());
        }
        at += 1;
    }
    content
}

fn find_on_the_host(tool: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|folder| folder.join(tool))
        .find(|file| {
            fs::metadata(file).is_ok_and(|data| data.is_file() && data.mode() & 0o111 != 0)
        })
}

/// The `config.toml` of the user, as far as the test wrote it here.
struct Configuration {
    /// The text of [`World::configure`].
    text: Option<String>,
    /// The entries of `agents.list`, each with its id and its text.
    agents: Vec<(String, String)>,
}

/// One host with one user, the program, and a fake for each border.
///
/// It has the agent `claude`, the terminal `lark`, the desktop `roost`, the
/// editor `quill`, and no `config.toml`, so each value of the configuration has
/// its default.
pub struct World {
    root: TempDir,
    pub(super) registry: Arc<Registry>,
    /// The windows, the desktops, and the focus of the user.
    pub desktop: Desktop,
    /// The terminal `lark`.
    pub terminal: Terminal,
    /// The background service of the program.
    pub service: Service,
    env: BTreeMap<String, String>,
    /// The program that the commands of the user run.
    program: PathBuf,
    configuration: Mutex<Configuration>,
    boots: u32,
    /// The socket of the window system, while one runs.
    window_system: Option<UnixListener>,
}

impl World {
    /// A host where the service runs.
    #[track_caller]
    #[must_use]
    pub fn new() -> Self {
        let world = Self::without_service();
        world.start_service();
        world
    }

    /// A host with the unit of the service, which does not run.
    #[track_caller]
    #[must_use]
    pub fn without_service() -> Self {
        let world = Self::before_setup();
        world.write(
            "~/.config/systemd/user/agents-army.service",
            &format!(
                "[Unit]\nDescription=agents-army\n\n[Service]\nExecStart={} service run\n\
                 Restart=always\n\n[Install]\nWantedBy=default.target\n",
                world.bin("agents-army").display()
            ),
        );
        world.service.set_enabled(true);
        world
    }

    /// A host where the user did not run the setup, so no unit exists.
    #[track_caller]
    #[must_use]
    pub fn before_setup() -> Self {
        process::must_be_isolated();
        // A socket has a short path, so the folder is directly in /tmp.
        let root = tempfile::Builder::new()
            .prefix("aa-")
            .tempdir_in("/tmp")
            .unwrap_or_else(|error| panic!("the folder of the test: {error}"));
        let path = root.path().to_owned();
        for folder in ["bin", "roles", "run", "home"] {
            make_folder(&path.join(folder));
        }
        private(&path.join("run"));
        let home = path.join("home");
        let word = |path: PathBuf| path.to_string_lossy().into_owned();
        let env: BTreeMap<String, String> = [
            ("HOME", word(home.clone())),
            ("USER", "me".to_owned()),
            ("LOGNAME", "me".to_owned()),
            ("LANG", "C.UTF-8".to_owned()),
            ("SHELL", word(path.join("bin/bash"))),
            ("PATH", word(path.join("bin"))),
            ("XDG_CONFIG_HOME", word(home.join(".config"))),
            ("XDG_STATE_HOME", word(home.join(".local/state"))),
            ("XDG_DATA_HOME", word(home.join(".local/share"))),
            ("XDG_CACHE_HOME", word(home.join(".cache"))),
            ("XDG_RUNTIME_DIR", word(path.join("run"))),
            ("SSH_AUTH_SOCK", word(path.join("run/ssh-agent"))),
            // The desktop session. Nothing listens at these places.
            ("DISPLAY", ":90".to_owned()),
            ("WAYLAND_DISPLAY", "wayland-90".to_owned()),
            ("XAUTHORITY", word(path.join("run/xauthority"))),
            (
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", word(path.join("bus"))),
            ),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        // It is a copy, so that each fake is a program with a name of its own.
        fs::copy(fake_program(), path.join("bin/.fake"))
            .unwrap_or_else(|error| panic!("the fake program: {error}"));

        let registry =
            Registry::listen(&path).unwrap_or_else(|error| panic!("world.sock: {error}"));
        let desktop = Desktop::new();
        let world = Self {
            program: path.join("bin/agents-army"),
            registry,
            terminal: Terminal::new(desktop.clone()),
            desktop,
            service: Service::new(
                home.join(".config/systemd/user/agents-army.service"),
                path.join("run/agents-army/user.sock"),
                path.join("service.log"),
                path.join("scopes"),
                home,
                env.clone(),
            ),
            root,
            env,
            configuration: Mutex::new(Configuration {
                text: None,
                agents: vec![entry("claude", &["claude"], "claude")],
            }),
            boots: 0,
            window_system: None,
        };
        world.fill();
        world
    }

    fn fill(&self) {
        for tool in HOST_TOOLS {
            self.install_host_tool(tool);
        }
        self.link(&program_under_test(), "agents-army");
        self.write_the_login_files();
        self.write(
            "~/.gitconfig",
            "[user]\n\tname = Me\n\temail = me@example.com\n[init]\n\tdefaultBranch = main\n",
        );
        self.install("quill", Role::Editor);
        self.install("systemctl", Role::Systemctl);
        let service = self.service.clone();
        self.registry
            .answer_with("systemctl", move |hello, _| service.systemctl(&hello.argv));
        self.install("systemd-run", Role::SystemdRun);
        let service = self.service.clone();
        self.registry.answer_with("systemd-run", move |_, unit| {
            serde_json::from_str(unit).map_or_else(
                |error| super::terminal::failure(&format!("systemd-run: {error}")),
                |unit| service.run_a_unit(&unit),
            )
        });

        self.install("lark", Role::Terminal);
        let terminal = self.terminal.clone();
        let registry = Arc::downgrade(&self.registry);
        let programs = self.root.path().join(SESSIONS_ARE_PROGRAMS);
        self.registry.answer_with("lark", move |hello, stdin| {
            let action = hello.argv.get(1).map_or("", String::as_str);
            let input: Value = serde_json::from_str(stdin).unwrap_or_default();
            let new = action == "open" && input["session"].is_null() && programs.exists();
            // The action started it, and gave it the number of its own process.
            let own = hello.pid.to_string();
            let program = new.then(|| {
                look_until(SOON, || {
                    let mut all = registry.upgrade()?.all(Role::Session).into_iter();
                    all.find(|fake| fake.hello.argv.get(2) == Some(&own))
                })
            });
            terminal.act(action, &input, program.flatten())
        });
        self.write_terminal_profile(&["list", "open", "focus", "close", "screen"]);

        self.install("roost", Role::Desktop);
        let desktop = self.desktop.clone();
        self.registry.answer_with("roost", move |hello, stdin| {
            let action = hello.argv.get(1).map_or("", String::as_str);
            desktop.act(action, &serde_json::from_str(stdin).unwrap_or_default())
        });
        self.write(
            "~/.config/agents-army/desktops/roost.toml",
            &actions("roost", &["desktops", "place", "focus"]),
        );
        self.install_agent(&AgentProfile::new("claude"));
    }

    /// A new login shell of the user reads one of these files. The login of the
    /// host sets the folders before it, and these lines stand for that.
    fn write_the_login_files(&self) {
        let mut login = String::from("export EDITOR=quill\n");
        for (name, value) in &self.env {
            if name == "PATH" || name.starts_with("XDG_") {
                let _ = writeln!(login, "export {name}='{value}'");
            }
        }
        for file in LOGIN_FILES {
            self.write(file, &login);
        }
    }

    // --- Files ---------------------------------------------------------------

    /// A path of the user. `~` stands for the home folder of the test, alone or
    /// before a `/`.
    #[must_use]
    pub fn path(&self, path: &str) -> PathBuf {
        let home = self.root.path().join("home");
        if path == "~" {
            return home;
        }
        path.strip_prefix("~/")
            .map_or_else(|| PathBuf::from(path), |rest| home.join(rest))
    }

    #[track_caller]
    pub fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        if let Some(parent) = path.parent() {
            make_folder(parent);
        }
        fs::write(&path, text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    }

    #[track_caller]
    #[must_use]
    pub fn read(&self, path: &str) -> String {
        let path = self.path(path);
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// Write `config.toml`: this text, and after it the entries of
    /// `agents.list`. The host has no list while `claude` is its only agent, so
    /// the file then holds only this text. A test of the list itself writes the
    /// file with [`World::write`].
    #[track_caller]
    pub fn configure(&self, text: &str) {
        self.configuration().text = Some(text.to_owned());
        self.write_configuration();
    }

    /// Add an entry to `agents.list`, or replace the one with this id. The
    /// command is the program and the words before the arguments of the profile.
    #[track_caller]
    pub fn enable_agent(&self, id: &str, command: &[&str], profile: &str) {
        let new = entry(id, command, profile);
        let mut configuration = self.configuration();
        let agents = &mut configuration.agents;
        match agents.iter_mut().find(|(known, _)| known == id) {
            Some(known) => *known = new,
            None => agents.push(new),
        }
        drop(configuration);
        self.write_configuration();
    }

    /// Add or replace an entry as [`World::enable_agent`] does, with arguments
    /// of the user for the agent.
    #[track_caller]
    pub fn enable_agent_with(&self, id: &str, command: &[&str], profile: &str, args: &[&str]) {
        self.enable_agent(id, command, profile);
        let mut configuration = self.configuration();
        let agents = &mut configuration.agents;
        let own = agents.iter_mut().find(|(known, _)| known == id).unwrap();
        own.1 = format!("{}args = {args:?}\n", own.1);
        drop(configuration);
        self.write_configuration();
    }

    /// Remove an entry from `agents.list`. Its profile and its program stay.
    #[track_caller]
    pub fn disable_agent(&self, id: &str) {
        let mut configuration = self.configuration();
        let before = configuration.agents.len();
        configuration.agents.retain(|(known, _)| known != id);
        let after = configuration.agents.len();
        drop(configuration);
        assert!(after < before, "no entry `{id}`");
        assert!(after > 0, "the list needs an entry");
        self.write_configuration();
    }

    fn configuration(&self) -> MutexGuard<'_, Configuration> {
        self.configuration
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[track_caller]
    fn write_configuration(&self) {
        let configuration = self.configuration();
        let is_the_default = configuration.agents == [entry("claude", &["claude"], "claude")];
        let list = configuration.agents.iter().map(|(_, text)| text.as_str());
        let list: String = list.collect();
        let text = configuration.text.clone();
        drop(configuration);
        let file = "~/.config/agents-army/config.toml";
        let text = match text {
            // A new host has no such file, and an older one holds an old list.
            None if is_the_default && !self.path(file).exists() => return,
            text if is_the_default => text.unwrap_or_default(),
            text => format!("{}{list}", text.unwrap_or_default()),
        };
        self.write(file, &text);
    }

    /// Each file below a folder with its mode and its content, to compare the
    /// folder before and after an action. The folder must exist, because two
    /// snapshots of nothing are always equal.
    #[track_caller]
    #[must_use]
    pub fn snapshot(&self, path: &str) -> Snapshot {
        self.snapshot_if_any(path)
            .unwrap_or_else(|| panic!("no folder for a snapshot: {}", self.path(path).display()))
    }

    /// As [`World::snapshot`], for a folder that possibly does not exist yet. The
    /// result is `None` then, so a folder that comes into being is a difference.
    #[track_caller]
    #[must_use]
    pub fn snapshot_if_any(&self, path: &str) -> Option<Snapshot> {
        let top = self.path(path);
        let mut files = Snapshot::new();
        let mut entries = vec![unless_gone(&top, fs::read_dir(&top))?];
        while let Some(folder) = entries.pop() {
            for entry in folder.flatten() {
                let path = entry.path();
                // The program can remove a file while this looks at its folder.
                let Some(data) = unless_gone(&path, fs::symlink_metadata(&path)) else {
                    continue;
                };
                let mut content = Vec::new();
                if data.is_dir() {
                    entries.extend(unless_gone(&path, fs::read_dir(&path)));
                } else if data.is_file() {
                    let Some(bytes) = unless_gone(&path, fs::read(&path)) else {
                        continue;
                    };
                    content = bytes;
                }
                files.insert(path, (data.mode(), content));
            }
        }
        Some(files)
    }

    /// The folder of the state of the program.
    #[must_use]
    pub fn state_dir(&self) -> PathBuf {
        self.path("~/.local/state/agents-army")
    }

    /// Start a window system, which a new world does not have. A terminal such as
    /// `kitty` opens a window only while one runs. No window comes from this one.
    #[track_caller]
    pub fn start_a_window_system(&mut self) {
        let socket = self
            .root
            .path()
            .join("run")
            .join(&self.env["WAYLAND_DISPLAY"]);
        self.window_system = Some(UnixListener::bind(socket).unwrap());
    }

    /// The folder of the sockets of the program.
    #[must_use]
    pub fn runtime_dir(&self) -> PathBuf {
        self.root.path().join("run/agents-army")
    }

    /// The git repository `~/Projects/<name>`.
    #[track_caller]
    #[must_use]
    pub fn project(&self, name: &str) -> Project {
        self.project_at(&format!("~/Projects/{name}"))
    }

    #[track_caller]
    #[must_use]
    pub fn project_at(&self, path: &str) -> Project {
        Project::create(self.path(path), self.env.clone())
    }

    // --- Programs ------------------------------------------------------------

    fn bin(&self, name: &str) -> PathBuf {
        self.root.path().join("bin").join(name)
    }

    fn link(&self, target: &Path, name: &str) {
        let place = self.bin(name);
        let _ = fs::remove_file(&place);
        symlink(target, &place).unwrap_or_else(|error| panic!("{name}: {error}"));
    }

    /// Put a fake on the `PATH` under this name.
    pub(super) fn install(&self, name: &str, role: Role) {
        let place = self.bin(name);
        let _ = fs::remove_file(&place);
        fs::hard_link(self.bin(".fake"), &place).unwrap_or_else(|error| panic!("{name}: {error}"));
        let role = serde_json::to_string(&role).unwrap_or_default();
        let file = self.root.path().join("roles").join(name);
        fs::write(file, role).unwrap_or_else(|error| panic!("{name}: {error}"));
    }

    /// Put a program of the host on the `PATH` of the user, such as `uv`.
    #[track_caller]
    pub fn install_host_tool(&self, tool: &str) {
        let program =
            find_on_the_host(tool).unwrap_or_else(|| panic!("the tests need `{tool}` on the host"));
        self.link(&program, tool);
    }

    /// The program under test stands at this path now, as a file of its own, and
    /// no longer in the folder of the other programs. With `at_login`, its folder
    /// is the first one in the `PATH` of the user, also in a new login shell.
    /// Gives the whole path.
    #[track_caller]
    pub fn put_the_program_at(&mut self, path: &str, at_login: bool) -> PathBuf {
        let _ = fs::remove_file(&self.program);
        self.program = self.path(path);
        self.replace_the_program(&fs::read(program_under_test()).unwrap());
        if at_login {
            let folder = self.program.parent().unwrap().display();
            let bin = self.root.path().join("bin");
            let folders = format!("{folder}:{}", bin.display());
            self.env.insert("PATH".to_owned(), folders);
            self.write_the_login_files();
        }
        self.program.clone()
    }

    /// The user installs another version: a new file, with another content, takes
    /// the place of the program in one step. It works as the one before, because
    /// no second version exists.
    #[track_caller]
    pub fn install_a_new_version(&self) {
        let mut content = fs::read(program_under_test()).unwrap();
        content.extend_from_slice(b"\n# a new version\n");
        self.replace_the_program(&content);
    }

    /// A new file with this content takes the place of the program in one step.
    #[track_caller]
    pub fn replace_the_program(&self, content: &[u8]) {
        let place = fs::canonicalize(&self.program).unwrap_or_else(|_| self.program.clone());
        // The world starts with a link to the build of cargo, which must stay.
        assert!(
            place.starts_with(self.root.path()),
            "call `put_the_program_at` first"
        );
        make_folder(place.parent().unwrap());
        let new = place.with_extension("new");
        fs::write(&new, content)
            .and_then(|()| fs::set_permissions(&new, fs::Permissions::from_mode(0o755)))
            .and_then(|()| fs::rename(&new, &place))
            .unwrap_or_else(|error| panic!("{}: {error}", place.display()));
    }

    /// The link to the program on the `PATH` gets a new target: a copy of the
    /// program that holds another number of its version, as after an update of a
    /// profile of Nix. The commands of the user run it from now on.
    #[track_caller]
    pub fn link_to_another_version(&mut self) {
        let next = self.path("~/next/agents-army");
        make_folder(next.parent().unwrap());
        fs::write(&next, content_of_another_version())
            .and_then(|()| fs::set_permissions(&next, fs::Permissions::from_mode(0o755)))
            .unwrap_or_else(|error| panic!("{}: {error}", next.display()));
        let link = self.bin("agents-army");
        let new = self.bin("agents-army.new");
        symlink(&next, &new)
            .and_then(|()| fs::rename(&new, &link))
            .unwrap_or_else(|error| panic!("{}: {error}", link.display()));
        assert_ne!(version_of(&next), version_of(&program_under_test()));
        self.program = link;
    }

    /// The words before a program that runs on a host with these packages in
    /// `/nix/store`, and with this folder as `/run`.
    #[must_use]
    pub fn on_a_host_with_nix(store: &Path, run: &Path) -> Vec<String> {
        vec![
            fake_program().display().to_string(),
            "with-nix".to_owned(),
            store.display().to_string(),
            run.display().to_string(),
        ]
    }

    /// The user deletes the program.
    #[track_caller]
    pub fn delete_the_program(&self) {
        fs::remove_file(&self.program).unwrap();
    }

    /// Remove a program from the `PATH`.
    pub fn uninstall(&self, name: &str) {
        fs::remove_file(self.bin(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
    }

    /// Put a shell script of the user on the `PATH`.
    #[track_caller]
    pub fn install_shell_program(&self, name: &str, text: &str) {
        let place = self.bin(name);
        // The name can be a link to a program outside this folder.
        let _ = fs::remove_file(&place);
        fs::write(&place, format!("#!{}\n{text}", self.bin("bash").display()))
            .and_then(|()| fs::set_permissions(&place, fs::Permissions::from_mode(0o755)))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
    }

    /// Put the command `setsid` on the `PATH`. It starts a program that has no
    /// terminal.
    #[track_caller]
    pub fn install_setsid(&self) {
        let fake = fake_program();
        let line = format!("exec \"{}\" own-session \"$@\"\n", fake.display());
        self.install_shell_program("setsid", &line);
    }

    /// Install an agent and enable it: its program, its settings, its profile,
    /// and an entry of `agents.list` with its name as the id and as the command.
    #[track_caller]
    pub fn install_agent(&self, profile: &AgentProfile) {
        self.install_disabled_agent(profile);
        self.enable_agent(&profile.name, &[&profile.name], &profile.name);
    }

    /// Install an agent with no entry in `agents.list`. The user can start it by
    /// hand, and the program cannot.
    #[track_caller]
    pub fn install_disabled_agent(&self, profile: &AgentProfile) {
        let name = &profile.name;
        self.install_agent_program(name);
        if let Some(settings) = profile.settings() {
            self.write(&format!("~/.{name}/hooks.json"), &settings);
        }
        self.write(
            &format!("~/.config/agents-army/agents/{name}.toml"),
            &profile.toml(),
        );
    }

    /// Install the program of an agent alone, for a test that writes the
    /// profile itself.
    pub fn install_agent_program(&self, name: &str) {
        self.install(name, Role::Agent);
        let registry = Arc::downgrade(&self.registry);
        self.registry.answer_with(name, move |hello, _| {
            // `<name> queue <conversation> <message>`. An agent that starts right
            // now gets the message too.
            let agent = hello.argv.get(2).and_then(|id| {
                look_until(Duration::from_secs(2), || {
                    registry.upgrade()?.agent_with(id)
                })
            });
            match (agent, hello.argv.get(3)) {
                (Some(agent), Some(text)) => {
                    let agent = Agent { fake: agent };
                    agent.deliver(text);
                    Answer::default()
                }
                _ => super::terminal::failure("no such conversation runs"),
            }
        });
    }

    /// Put the program of an installed agent at another path too, such as the
    /// file of one version.
    #[track_caller]
    #[must_use]
    pub fn install_agent_at(&self, name: &str, path: &str) -> PathBuf {
        let place = self.path(path);
        let folder = place.parent().unwrap_or(&place);
        let mut plays = place.clone().into_os_string();
        plays.push(".plays");
        fs::create_dir_all(folder)
            .and_then(|()| fs::hard_link(self.bin(".fake"), &place))
            .and_then(|()| symlink(self.bin(name), plays))
            .unwrap_or_else(|error| panic!("{path}: {error}"));
        place
    }

    /// Put an installed agent at another path too, as a script of `node`.
    #[track_caller]
    #[must_use]
    pub fn install_agent_script(&self, name: &str, path: &str) -> PathBuf {
        self.install("node", Role::Interpreter);
        self.write(path, &format!("#!/usr/bin/env node\n{name}\n"));
        let place = self.path(path);
        fs::set_permissions(&place, fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|error| panic!("{path}: {error}"));
        place
    }

    /// Each later start of this program prints a text and ends.
    pub fn program_fails(&self, name: &str, text: &str) {
        self.program_fails_with(name, text, 1);
    }

    /// As [`World::program_fails`], with this exit code.
    pub fn program_fails_with(&self, name: &str, text: &str, code: i32) {
        self.registry.plan(name, |plan| {
            plan.end_at_once = Some(Answer {
                code,
                stdout: format!("{text}\n"),
                stderr: String::new(),
            });
        });
    }

    /// Each later start of this program works again.
    pub fn program_works(&self, name: &str) {
        self.registry.plan(name, |plan| plan.end_at_once = None);
    }

    /// Each agent of this name starts with long turns, its first one included.
    pub fn long_turns_from_the_start(&self, name: &str) {
        self.registry.plan(name, |plan| plan.long_turns = true);
    }

    /// Each agent of this name leaves its messages unread after their notices,
    /// its first one included.
    pub fn leaves_notices_from_the_start(&self, name: &str) {
        self.registry.plan(name, |plan| plan.leaves_notices = true);
    }

    /// Each agent of this name asks the user before its first event. The key `y`
    /// answers it.
    pub fn asks_at_the_start(&self, name: &str) {
        self.registry
            .plan(name, |plan| plan.asks_at_the_start = Some(Wait::Dialog));
    }

    /// Install a command that waits for the test, for a step of a script.
    pub fn install_command(&self, name: &str) {
        self.install(name, Role::Command);
    }

    /// Install a command that prints nothing and ends at once.
    pub fn install_command_that_ends(&self, name: &str, code: i32) {
        self.install(name, Role::Command);
        self.registry.plan(name, |plan| {
            plan.end_at_once = Some(Answer {
                code,
                ..Answer::default()
            });
        });
    }

    /// Install a `sudo` that asks for a password on the terminal, takes each
    /// one, and gives no rights.
    pub fn install_sudo(&self) {
        self.install("sudo", Role::Sudo);
    }

    /// Install the sandbox `cage`, and enable the agent `caged`: `claude` inside
    /// it. It closes the state, the data, the sockets, and the keys of the user,
    /// except the two folders of the soldier. More options are `--no-network`
    /// and `--open=<path>`.
    #[track_caller]
    pub fn install_cage(&self, options: &[&str]) {
        self.install("cage", Role::Cage);
        let mut words = vec!["cage".to_owned()];
        for folder in [
            self.path("~/.ssh"),
            self.path("~/.local/state"),
            self.path("~/.local/share"),
            self.root.path().join("run"),
        ] {
            words.push(format!("--close={}", folder.display()));
        }
        // The agent can read its rules in a file of the program.
        let rules = self.path("~/.local/state/agents-army/rules");
        words.push(format!("--open-if-there={}", rules.display()));
        words.extend(options.iter().map(|option| (*option).to_owned()));
        words.extend(
            ["--write={socket_dir}", "--write={scratch}", "--", "claude"].map(str::to_owned),
        );
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        self.enable_agent("caged", &words, "claude");
    }

    /// Install the command `caged-wait`: `agents-army message wait --exit-code 7` in
    /// a sandbox with a list of processes of its own. It keeps each result for
    /// [`World::caged_waits`], also after the end of its agent.
    #[track_caller]
    pub fn install_caged_wait(&self) {
        self.install("cage", Role::Cage);
        let folder = self.path("~/waits");
        make_folder(&folder);
        let script = format!(
            "#!{}\n\
             text=$(cage --own-processes -- agents-army message wait --exit-code 7)\n\
             code=$?\n\
             printf '%s\\n%s' \"$code\" \"$text\" > \"{folder}/new-$$\"\n\
             mv \"{folder}/new-$$\" \"{folder}/$$\"\n\
             printf '%s' \"$text\"\n\
             exit $code\n",
            self.bin("sh").display(),
            folder = folder.display()
        );
        let place = self.bin("caged-wait");
        fs::write(&place, script)
            .and_then(|()| fs::set_permissions(&place, fs::Permissions::from_mode(0o755)))
            .unwrap_or_else(|error| panic!("caged-wait: {error}"));
    }

    /// Each run of one command in the own sandbox of an agent: its arguments in
    /// `argv`, its folder in `dir`, and `AGENTS_ARMY_SOCKET` in `socket`.
    #[track_caller]
    #[must_use]
    pub fn sandbox_calls(&self, name: &str) -> Vec<Value> {
        let file = self.path(&format!("~/.{name}/sandbox.calls"));
        let text = fs::read_to_string(file).unwrap_or_default();
        let calls = text.lines().map(serde_json::from_str);
        calls.collect::<Result<_, _>>().unwrap()
    }

    /// The exit code and the output of each run of `caged-wait` that ended.
    #[track_caller]
    #[must_use]
    pub fn caged_waits(&self) -> Vec<(String, String)> {
        let folder = self.path("~/waits");
        let entries = fs::read_dir(&folder).unwrap_or_else(|error| panic!("waits: {error}"));
        let names = entries.flatten().map(|entry| entry.path());
        let is_new = |path: &PathBuf| path.to_string_lossy().contains("/new-");
        names
            .filter(|path| !is_new(path))
            .filter_map(|path| fs::read_to_string(path).ok())
            .map(|text| {
                let (code, text) = text.split_once('\n').unwrap_or((&text, ""));
                (code.to_owned(), text.to_owned())
            })
            .collect()
    }

    /// No systemd of the user answers, as in a container.
    #[track_caller]
    pub fn without_systemd(&self) {
        const CAUSE: &str = "Failed to connect to the bus: no such file";
        self.registry
            .answer_with("systemctl", |_, _| super::terminal::failure(CAUSE));
        // The stand-in starts a scope with no question, so another one fails.
        self.install_shell_program("systemd-run", &format!("echo '{CAUSE}' >&2\nexit 1\n"));
    }

    /// Start the session bus with a server of notifications. Before it, no
    /// notification can show. Start it before the service.
    #[track_caller]
    #[must_use]
    pub fn notifications(&self) -> Notifications {
        Notifications::start(self.root.path())
    }

    /// Install `uv` and a Python, and write a `scripts/pyproject.toml` that
    /// takes every package from a folder. The folder holds ruff, mypy, and
    /// pytest.
    #[track_caller]
    #[must_use]
    pub fn install_python_scripts(&self) -> Packages {
        self.install_host_tool("uv");
        self.link(&packages::python(), &format!("python{PYTHON}"));
        let packages = Packages::create(self.path("~/packages"));
        packages.add_the_tools_of_the_checks();
        self.write(
            "~/.config/agents-army/scripts/pyproject.toml",
            &packages.pyproject(),
        );
        packages
    }

    /// The package environments of the scripts in Python that exist now.
    #[must_use]
    pub fn package_environments(&self) -> Vec<PathBuf> {
        let folder = self.path("~/.local/share/agents-army/python/envs");
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let mut all: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
        all.sort();
        all
    }

    /// From now on, each new session of `lark` is a program of its own. The action
    /// `open` starts it in the background, as a terminal that did not run.
    #[track_caller]
    pub fn each_session_is_a_program(&self) {
        let file = self.root.path().join(SESSIONS_ARE_PROGRAMS);
        fs::write(file, "").unwrap_or_else(|error| panic!("lark: {error}"));
    }

    /// The next new session of `lark` belongs to a program that this soldier started,
    /// so each program in its tabs runs below the agent of the soldier.
    #[track_caller]
    pub fn the_next_session_starts_in(&self, agent: &Agent) {
        let word = format!("of-{}", agent.pid());
        let _ = agent.start_program(&["lark", "session", &word]);
        let program = wait_for("program of the session", || {
            let mut all = self.registry.all(Role::Session).into_iter();
            all.find(|fake| fake.hello.argv.get(2) == Some(&word))
        });
        self.terminal.set_next_program(program);
    }

    /// The service starts with ignored signals, as below a program that ignores
    /// them. Call this before the service starts.
    #[track_caller]
    pub fn service_ignores_signals(&self) {
        let unit = "~/.config/systemd/user/agents-army.service";
        let text = self.read(unit);
        let start = text
            .lines()
            .find_map(|line| line.strip_prefix("ExecStart="))
            .unwrap_or_else(|| panic!("no `ExecStart` in {text}"));
        let ignore = format!("trap '' HUP INT QUIT USR1 PIPE\nexec {start}\n");
        self.install_shell_program("ignoring-service", &ignore);
        let program = self.bin("ignoring-service").display().to_string();
        self.write(unit, &text.replace(start, &program));
    }

    /// Let a test change the actions of `lark` and `roost` with
    /// [`World::before_the_action`].
    #[track_caller]
    pub fn script_the_actions(&self) {
        let of_lark = ["list", "open", "focus", "close", "screen"];
        let of_roost = ["desktops", "place", "focus"];
        for (kind, name, names) in [
            ("terminals", "lark", &of_lark[..]),
            ("desktops", "roost", &of_roost),
        ] {
            let program = format!("own-{name}");
            let text = format!(
                "part=~/on-{name}-\"$1\"\nif [ -e \"$part\" ]; then . \"$part\"; fi\n\
                 exec {name} \"$1\"\n"
            );
            self.install_shell_program(&program, &text);
            let file = format!("~/.config/agents-army/{kind}/{name}.toml");
            self.write(&file, &actions(&program, names));
        }
    }

    /// Run these lines of a shell script before each such action, such as
    /// `lark-close`. An `exit` there ends the action.
    #[track_caller]
    pub fn before_the_action(&self, action: &str, lines: &str) {
        self.write(&format!("~/on-{action}"), lines);
    }

    /// The action works as before again.
    #[track_caller]
    pub fn mend_the_action(&self, action: &str) {
        let part = self.path(&format!("~/on-{action}"));
        fs::remove_file(part).unwrap_or_else(|error| panic!("{action}: {error}"));
    }

    /// Write the profile of `lark` with these actions only.
    #[track_caller]
    pub fn write_terminal_profile(&self, names: &[&str]) {
        self.write(
            "~/.config/agents-army/terminals/lark.toml",
            &actions("lark", names),
        );
    }

    // --- The user ------------------------------------------------------------

    /// The environment of the desktop session of the user.
    #[must_use]
    pub const fn env(&self) -> &BTreeMap<String, String> {
        &self.env
    }

    /// The user runs `agents-army` in the home folder, as [`World::command`].
    #[track_caller]
    #[must_use]
    pub fn user(&self, args: &[&str]) -> Output {
        self.command(args).run()
    }

    #[track_caller]
    #[must_use]
    pub fn user_in(&self, dir: &Path, args: &[&str]) -> Output {
        self.command(args).dir(dir).run()
    }

    /// A command of the user with more than words, such as a stdin. The user reads
    /// its errors on a terminal, and its output goes into a pipe. A message and an
    /// answer count as the user's own only beside a terminal, so they have one.
    #[must_use]
    pub fn command(&self, args: &[&str]) -> UserCommand {
        let mut argv = self.boot_words();
        let own = argv.len();
        argv.push(self.program.to_string_lossy().into_owned());
        argv.extend(args.iter().map(|word| (*word).to_owned()));
        UserCommand {
            argv,
            own,
            dir: self.path("~/"),
            env: self.env.clone(),
            stdin: String::new(),
            beside_a_terminal: matches!(args.first(), Some(&"message" | &"answer")),
            shows_its_errors: true,
        }
    }

    /// The user runs a program in a terminal of its own, outside `lark`.
    #[track_caller]
    #[must_use]
    pub fn in_terminal(&self, argv: &[&str]) -> Pty {
        self.in_terminal_with(argv, &self.path("~/"), WIDE, &[])
    }

    /// As [`World::in_terminal`], with a folder, a size, and more variables.
    #[track_caller]
    #[must_use]
    pub fn in_terminal_with(
        &self,
        argv: &[&str],
        dir: &Path,
        size: Size,
        variables: &[(&str, &str)],
    ) -> Pty {
        let argv: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
        let mut env = self.terminal_env();
        for (name, value) in variables {
            env.insert((*name).to_owned(), (*value).to_owned());
        }
        Pty::start(&self.boot_words(), &argv, dir, &env, size)
            .unwrap_or_else(|error| panic!("`{}`: {error}", argv.join(" ")))
    }

    /// The service crashes while it opens the next soldier, and starts again.
    /// Before that, the agent of the soldier runs, or no tab opens at all.
    pub fn service_crashes_in_the_next_opening(&self, agent_runs: bool) {
        let service = self.service.clone();
        let registry = Arc::downgrade(&self.registry);
        let tab = if agent_runs {
            TabOfAnOpening::OpensBefore
        } else {
            TabOfAnOpening::Fails
        };
        self.terminal.interrupt_the_next_open(tab, move |env| {
            let scratch = env.get("AGENTS_ARMY_SCRATCH");
            let runs =
                |fake: &Fake| fake.runs() && fake.hello.env.get("AGENTS_ARMY_SCRATCH") == scratch;
            if agent_runs {
                let _ = look_until(SOON, || {
                    let agents = registry.upgrade()?.all(Role::Agent);
                    agents.iter().any(runs).then_some(())
                });
            }
            service.crash();
        });
    }

    /// The next opening gets its tab, and then the session of a soldier gives no
    /// answer, until [`World::each_session_answers`].
    pub fn a_session_falls_silent_in_the_next_opening(&self, soldier: &str) {
        let terminal = self.terminal.clone();
        let soldier = soldier.to_owned();
        self.terminal
            .interrupt_the_next_open(TabOfAnOpening::OpensBefore, move |_| {
                terminal.set_silent(Some(&soldier));
            });
    }

    /// The silent session answers again.
    pub fn each_session_answers(&self) {
        self.terminal.set_silent(None);
    }

    /// The next opening stops before its tab, until the test lets it go on. Then
    /// the tab opens, or `lark` fails with `no tab opened`.
    #[must_use]
    pub fn hold_the_next_opening(&self, tab_opens: bool) -> HeldOpening {
        let tab = if tab_opens {
            TabOfAnOpening::OpensAfter
        } else {
            TabOfAnOpening::Fails
        };
        let (here, is_here) = mpsc::channel();
        let (go_on, goes_on) = mpsc::channel::<()>();
        self.terminal.interrupt_the_next_open(tab, move |_| {
            let _ = here.send(());
            // A test that fails drops its end, which lets the opening go on too.
            let _ = goes_on.recv();
        });
        HeldOpening { is_here, go_on }
    }

    /// The user starts a program in a new session of `lark`, by hand.
    #[track_caller]
    #[must_use]
    pub fn in_lark(&self, dir: &Path, argv: &[&str]) -> Tab {
        let argv: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
        self.terminal
            .open_by_hand(dir, &argv, &self.terminal_env())
            .unwrap_or_else(|error| panic!("`{}`: {error}", argv.join(" ")))
    }

    /// The user starts a program in a new tab directly after the one of a soldier.
    #[track_caller]
    #[must_use]
    pub fn in_a_tab_after(&self, soldier: &str, argv: &[&str]) -> Tab {
        self.in_a_tab_behind(&self.terminal.tab_of(soldier), argv)
    }

    /// The user starts a program in a new tab directly after this one.
    #[track_caller]
    #[must_use]
    pub fn in_a_tab_behind(&self, tab: &Tab, argv: &[&str]) -> Tab {
        let argv: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
        self.terminal
            .open_after(tab, &argv, &self.terminal_env())
            .unwrap_or_else(|error| panic!("`{}`: {error}", argv.join(" ")))
    }

    /// The user opens the editor `quill` in the tab of a soldier, beside its agent,
    /// and types a text that no file holds.
    #[track_caller]
    #[must_use]
    pub fn unsaved_text_beside(&self, soldier: &str, text: &str) -> Pty {
        self.unsaved_text_in(&self.terminal.tab_of(soldier), text)
    }

    /// The same in this tab.
    #[track_caller]
    #[must_use]
    pub fn unsaved_text_in(&self, tab: &Tab, text: &str) -> Pty {
        let argv = ["quill", "notes.md"].map(str::to_owned);
        let pane = self
            .terminal
            .open_beside(tab, &argv, &self.terminal_env())
            .unwrap_or_else(|error| panic!("`quill`: {error}"));
        self.editor_on(&pane).draw(text);
        let _ = pane.shows(text);
        pane
    }

    /// Wait until the editor of a terminal runs.
    #[track_caller]
    fn editor_on(&self, terminal: &Pty) -> Editor {
        let fake = wait_for("editor on this terminal", || {
            let editors = self.registry.all(Role::Editor);
            editors
                .into_iter()
                .find(|fake| fake.hello.pid == terminal.pid)
        });
        Editor { fake }
    }

    fn terminal_env(&self) -> BTreeMap<String, String> {
        let mut env = self.env.clone();
        env.insert("TERM".to_owned(), "xterm-256color".to_owned());
        env.insert("EDITOR".to_owned(), "quill".to_owned());
        env
    }

    /// The login shell of the user sets no `EDITOR` from now on.
    pub fn login_shell_names_no_editor(&self) {
        for file in LOGIN_FILES {
            let text = self.read(file).replace("export EDITOR=quill\n", "");
            self.write(file, &text);
        }
    }

    /// The user opens a soldier in a tab with no brief. The command starts in
    /// `dir`, and the result is the idle agent of the soldier.
    #[track_caller]
    pub fn open(&self, name: &str, rank: &str, dir: &Path) -> Agent {
        let _ = self.user_in(dir, &opening(name, rank)).ok();
        self.idle_agent(name)
    }

    /// A soldier opens another one under itself, with the text of [`BRIEF`].
    #[track_caller]
    pub fn open_under(&self, superior: &Agent, name: &str, rank: &str, dir: &Path) -> Agent {
        let dir = dir.to_string_lossy();
        let mut words = opening(name, rank);
        words.extend(["--brief", "-"]);
        if !matches!(rank, "aide" | "colonel") {
            words.insert(2, &dir);
        }
        let _ = superior.run_with_stdin(&words, BRIEF).ok();
        self.idle_agent(name)
    }

    /// Wait until the agent of a new soldier ended its first turn, and the list
    /// shows it as idle. Each of the two has to come, so a program that shows a
    /// new soldier as idle too early fails only the tests of that rule.
    #[track_caller]
    fn idle_agent(&self, soldier: &str) -> Agent {
        let agent = self.agent(soldier);
        wait_for(&format!("end of the first turn of `{soldier}`"), || {
            (agent.turns() > 0).then_some(())
        });
        self.wait_for_soldier(soldier, "state", "idle");
        agent
    }

    // --- What runs -----------------------------------------------------------

    /// Every agent that runs now, from the oldest to the newest.
    #[must_use]
    pub fn agents(&self) -> Vec<Agent> {
        self.registry
            .all(Role::Agent)
            .into_iter()
            .filter(|fake| fake.runs() && is_running(fake.hello.pid))
            .filter(|fake| fake.hello.argv.get(1).is_none_or(|word| word != "queue"))
            .map(|fake| Agent { fake })
            .collect()
    }

    /// The texts of each `<agent> queue <conversation> <message>` until now, from
    /// the first to the last.
    #[must_use]
    pub fn queued(&self) -> Vec<String> {
        self.registry
            .all(Role::Agent)
            .into_iter()
            .filter(|fake| fake.hello.argv.get(1).is_some_and(|word| word == "queue"))
            .filter_map(|fake| fake.hello.argv.get(3).cloned())
            .collect()
    }

    /// The value of a variable in each command of [`World::queued`].
    #[must_use]
    pub fn queued_with(&self, variable: &str) -> Vec<Option<String>> {
        self.registry
            .all(Role::Agent)
            .into_iter()
            .filter(|fake| fake.hello.argv.get(1).is_some_and(|word| word == "queue"))
            .map(|fake| fake.hello.env.get(variable).cloned())
            .collect()
    }

    /// Wait for the agent of a soldier. After a restart, it is the new one.
    #[track_caller]
    #[must_use]
    pub fn agent(&self, soldier: &str) -> Agent {
        let look = || {
            self.agents()
                .into_iter()
                .rfind(|agent| agent.soldier() == Some(soldier))
        };
        look_until(SOON, look).unwrap_or_else(|| {
            let argv: Vec<String> = self
                .agents()
                .iter()
                .map(|agent| agent.argv().join(" "))
                .collect();
            panic!("no agent runs for `{soldier}`. These run: {argv:#?}")
        })
    }

    /// Wait for the agent that a terminal of the user runs.
    #[track_caller]
    #[must_use]
    pub fn agent_on(&self, terminal: &Pty) -> Agent {
        let look = || {
            let family = family(terminal.pid);
            self.agents()
                .into_iter()
                .find(|agent| family.iter().any(|process| process.pid == agent.pid()))
        };
        look_until(SOON, look)
            .unwrap_or_else(|| panic!("no agent in this terminal: {}", terminal.screen()))
    }

    fn newest(&self, role: Role, name: &str) -> Option<Fake> {
        self.newest_with(role, name, |_| true)
    }

    fn newest_with(&self, role: Role, name: &str, fits: fn(&Fake) -> bool) -> Option<Fake> {
        self.registry
            .all(role)
            .into_iter()
            .rfind(|fake| fake.hello.name == name && fake.runs() && fits(fake))
    }

    /// Wait until a command of [`World::install_command`] runs.
    #[track_caller]
    #[must_use]
    pub fn running_command(&self, name: &str) -> CommandRun {
        let fake = wait_for(&format!("run of `{name}`"), || {
            self.newest(Role::Command, name)
        });
        CommandRun { fake }
    }

    /// Every start of a command until now, with its words and its environment.
    #[must_use]
    pub fn command_starts(&self, name: &str) -> Vec<CommandRun> {
        self.registry
            .all(Role::Command)
            .into_iter()
            .filter(|fake| fake.hello.name == name)
            .map(|fake| CommandRun { fake })
            .collect()
    }

    /// Wait until the editor `quill` is open with a file. This is the newest one.
    #[track_caller]
    #[must_use]
    pub fn editor(&self) -> Editor {
        let fake = wait_for("editor with a file", || {
            self.newest_with(Role::Editor, "quill", |fake| fake.hello.argv.len() > 1)
        });
        Editor { fake }
    }

    /// Wait until the editor `quill` is open with no file, as in the first tab of
    /// a session. This is the newest one.
    #[track_caller]
    #[must_use]
    pub fn empty_editor(&self) -> Editor {
        let fake = wait_for("editor with no file", || {
            self.newest_with(Role::Editor, "quill", |fake| fake.hello.argv.len() == 1)
        });
        Editor { fake }
    }

    /// The words of each start of the sandbox `cage`, except a start that gives a
    /// message to an agent or asks for its version.
    #[must_use]
    pub fn cage_starts(&self) -> Vec<Vec<String>> {
        let is_no_soldier = |argv: &[String]| {
            let command = argv.iter().skip_while(|word| *word != "--");
            let first = command.map(String::as_str).nth(2);
            matches!(first, Some("queue" | "--version"))
        };
        self.registry
            .all(Role::Cage)
            .into_iter()
            .map(|fake| fake.hello.argv.clone())
            .filter(|argv| !is_no_soldier(argv))
            .collect()
    }

    /// The words after `systemctl` of each run until now, from the first to the
    /// last. A run that failed is in the list too.
    #[must_use]
    pub fn systemctl_calls(&self) -> Vec<Vec<String>> {
        self.registry
            .all(Role::Systemctl)
            .into_iter()
            .map(|fake| fake.hello.argv[1..].to_vec())
            .collect()
    }

    /// The words and the stdin of each action of `lark` or `roost` until now.
    #[must_use]
    pub fn actions_of(&self, name: &str) -> Vec<(String, Value)> {
        let calls = [Role::Terminal, Role::Desktop].map(|role| self.registry.all(role));
        calls
            .into_iter()
            .flatten()
            .filter(|fake| fake.hello.name == name)
            .map(|fake| {
                let stdin = fake.shared().stdin.clone().unwrap_or_default();
                (
                    fake.hello.argv.get(1).cloned().unwrap_or_default(),
                    serde_json::from_str(&stdin).unwrap_or_default(),
                )
            })
            .collect()
    }

    // --- What the program says -----------------------------------------------

    /// The list of the soldiers, by `agents-army list --json`.
    #[track_caller]
    #[must_use]
    pub fn soldiers(&self) -> Vec<Value> {
        let list = self.user(&["list", "--json"]).ok().json();
        list["soldiers"]
            .as_array()
            .unwrap_or_else(|| panic!("no list `soldiers` in {list}"))
            .clone()
    }

    /// Wait until the list holds the agent that the user started in this folder
    /// by hand, and give the name that the program shows for it.
    #[track_caller]
    #[must_use]
    pub fn unknown_soldier(&self, dir: &Path) -> String {
        wait_for("soldier with no rank in this folder", || {
            let soldiers = self.soldiers();
            let found = soldiers.iter().find(|soldier| {
                soldier["rank"].is_null() && soldier["dir"] == *dir.to_string_lossy()
            })?;
            found["name"].as_str().map(str::to_owned)
        })
    }

    /// The names of the soldiers, in the order of the list.
    #[track_caller]
    #[must_use]
    pub fn soldier_names(&self) -> Vec<String> {
        self.soldiers()
            .iter()
            .filter_map(|soldier| soldier["name"].as_str().map(str::to_owned))
            .collect()
    }

    /// One soldier of the list.
    #[track_caller]
    #[must_use]
    pub fn soldier(&self, name: &str) -> Value {
        let soldiers = self.soldiers();
        let found = soldiers.iter().find(|soldier| soldier["name"] == name);
        found
            .cloned()
            .unwrap_or_else(|| panic!("no soldier `{name}` in the list: {soldiers:#?}"))
    }

    /// Wait until a field of a soldier has a value, such as `state` and `idle`.
    #[track_caller]
    pub fn wait_for_soldier(&self, name: &str, field: &str, value: &str) {
        let mut last = Value::Null;
        let seen = look_until(SOON, || {
            last = self.soldier(name);
            (last[field] == value).then_some(())
        });
        assert!(seen.is_some(), "`{field}` is not `{value}` in {last}");
    }

    /// The items that wait, by `agents-army pending --json`.
    #[track_caller]
    #[must_use]
    pub fn pending(&self) -> Vec<Value> {
        let pending = self.user(&["pending", "--json"]).ok().json();
        pending["items"]
            .as_array()
            .unwrap_or_else(|| panic!("no list `items` in {pending}"))
            .clone()
    }

    /// Wait for an item of a kind, and of a soldier where one is given.
    #[track_caller]
    #[must_use]
    pub fn wait_for_item(&self, kind: &str, soldier: Option<&str>) -> Value {
        self.wait_up_to_for_item(SOON, kind, soldier)
    }

    /// As [`World::wait_for_item`], where no event tells the end of a turn. The turn
    /// is over when the file of the conversation did not change for 20 seconds,
    /// and the program needs some seconds more to show it, on a busy computer some more.
    /// The wait can start late after the last text, so it does not prove the 20 seconds.
    /// `a_first_turn_with_no_event_is_an_item_after_20_quiet_seconds` in
    /// `tests/cmd_pending.rs` proves that 40 are too many.
    #[track_caller]
    #[must_use]
    pub fn wait_for_item_without_events(&self, kind: &str, soldier: Option<&str>) -> Value {
        self.wait_up_to_for_item(Duration::from_secs(38), kind, soldier)
    }

    #[track_caller]
    fn wait_up_to_for_item(&self, limit: Duration, kind: &str, soldier: Option<&str>) -> Value {
        wait_up_to(
            limit,
            &format!("item of the kind `{kind}` for {soldier:?}"),
            || {
                self.pending().into_iter().find(|item| {
                    item["kind"] == kind && soldier.is_none_or(|name| item["soldier"] == name)
                })
            },
        )
    }

    // --- The host ------------------------------------------------------------

    /// A new world whose unit starts the service through `env` with these words,
    /// such as `TZ=UTC`.
    #[track_caller]
    #[must_use]
    pub fn with_service_under_env(words: &str) -> Self {
        let world = Self::without_service();
        let unit = "~/.config/systemd/user/agents-army.service";
        let start = format!("ExecStart={}/env {words} ", world.env()["PATH"]);
        world.write(unit, &world.read(unit).replace("ExecStart=", &start));
        world.start_service();
        world
    }

    /// Start the service, and wait until it answers.
    #[track_caller]
    pub fn start_service(&self) {
        if let Err(error) = self.service.start() {
            panic!("{error}");
        }
        self.service.wait_until_ready();
    }

    fn boot_words(&self) -> Vec<String> {
        if self.boots == 0 {
            return Vec::new();
        }
        vec![
            fake_program().to_string_lossy().into_owned(),
            "after-boot".to_owned(),
            self.root.path().join("boot_id").display().to_string(),
            self.root.path().join("stat").display().to_string(),
        ]
    }

    /// The host loses its power and starts again. Every process is gone, the
    /// runtime folder is empty, each later process sees another boot id and a
    /// new time of the start, and the service starts with the session of the user.
    #[track_caller]
    pub fn restart_the_host(&mut self) {
        self.service.cut_off();
        assert!(process::end_every_process(), "a process does not end");
        wait_for("end of each fake", || {
            self.registry.none_runs().then_some(())
        });
        let run = self.root.path().join("run");
        let _ = fs::remove_dir_all(&run);
        make_folder(&run);
        private(&run);
        self.boots += 1;
        let id = format!("{:08x}-0000-4000-8000-000000000000\n", self.boots);
        self.replace_for_the_boot("boot_id", &id);
        let start = self.next_second();
        let statistics = fs::read_to_string("/proc/stat").unwrap_or_default();
        let statistics: String = statistics
            .lines()
            .map(|line| {
                if line.starts_with("btime ") {
                    format!("btime {start}\n")
                } else {
                    format!("{line}\n")
                }
            })
            .collect();
        self.replace_for_the_boot("stat", &statistics);
        self.terminal.after_boot(self.boot_words());
        self.desktop.focus_the_browser();
        self.service.set_start(self.boot_words());
        if self.service.is_enabled() {
            self.start_service();
        }
    }

    /// A new file, because an ended namespace can still hold the old one.
    #[track_caller]
    fn replace_for_the_boot(&self, name: &str, text: &str) {
        let file = self.root.path().join(format!("{name}_{}", self.boots));
        fs::write(&file, text)
            .and_then(|()| fs::rename(&file, self.root.path().join(name)))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
    }

    /// Wait for the start of the next second, and give it. The kernel tells its
    /// start in whole seconds. So each file from before is older than this start,
    /// and each later one is not. The clock is the one that dates the files.
    #[track_caller]
    fn next_second(&self) -> u64 {
        let file = self.root.path().join("clock");
        let now = || {
            fs::write(&file, "")
                .and_then(|()| fs::metadata(&file)?.modified())
                .unwrap_or_else(|error| panic!("clock: {error}"))
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        };
        let before = now();
        wait_for("next second", || Some(now()).filter(|now| *now > before))
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // A process that still writes keeps the folder from going away.
        self.service.cut_off();
        process::end_every_process();
        // A fake that failed says why, also where nobody saw its stderr.
        if std::thread::panicking()
            && let Ok(causes) = fs::read_to_string(self.root.path().join("causes"))
        {
            let mut output = std::io::stderr();
            let _ = writeln!(output, "The fakes that ended with an error:\n{causes}");
        }
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

/// An opening that waits for the test.
pub struct HeldOpening {
    is_here: mpsc::Receiver<()>,
    go_on: mpsc::Sender<()>,
}

impl HeldOpening {
    /// Wait until the program asks for the tab.
    #[track_caller]
    pub fn wait_until_it_starts(&self) {
        self.is_here
            .recv_timeout(SOON)
            .unwrap_or_else(|_| panic!("no soldier opens"));
    }

    pub fn go_on(self) {
        let _ = self.go_on.send(());
    }
}

/// A command of the user before its start.
pub struct UserCommand {
    argv: Vec<String>,
    own: usize,
    dir: PathBuf,
    env: BTreeMap<String, String>,
    stdin: String,
    beside_a_terminal: bool,
    shows_its_errors: bool,
}

impl UserCommand {
    /// The command runs far from each terminal, as from a timer or a menu of the
    /// desktop. So nobody reads its errors.
    #[must_use]
    pub const fn with_no_terminal(mut self) -> Self {
        self.beside_a_terminal = false;
        self.shows_its_errors = false;
        self
    }

    /// The user types the command in a terminal, which is a sign of the user.
    /// `message` and `answer` run there without this.
    #[must_use]
    pub const fn in_a_terminal(mut self) -> Self {
        self.beside_a_terminal = true;
        self
    }

    #[must_use]
    pub fn dir(mut self, dir: &Path) -> Self {
        dir.clone_into(&mut self.dir);
        self
    }

    #[must_use]
    pub fn env(mut self, name: &str, value: &str) -> Self {
        self.env.insert(name.to_owned(), value.to_owned());
        self
    }

    #[must_use]
    pub fn without_env(mut self, name: &str) -> Self {
        self.env.remove(name);
        self
    }

    #[must_use]
    pub fn stdin(mut self, text: &str) -> Self {
        text.clone_into(&mut self.stdin);
        self
    }

    #[track_caller]
    #[must_use]
    pub fn run(self) -> Output {
        self.start().wait()
    }

    /// Start the command, and go on.
    #[track_caller]
    #[must_use]
    pub fn start(self) -> UserRun {
        let argv = self.argv[self.own..].to_vec();
        let mut words = self.argv;
        let terminal = self.beside_a_terminal.then(|| {
            let (terminal, place) = super::pty::new_terminal().unwrap();
            let before = [fake_program(), "beside-terminal".into(), place];
            let before = before.map(|word| word.to_string_lossy().into_owned());
            words.splice(self.own..self.own, before);
            terminal
        });
        let (errors, stderr) = if self.shows_its_errors {
            let (errors, stderr) = super::pty::Errors::new().unwrap();
            (Some(errors), Stdio::from(stderr))
        } else {
            (None, Stdio::piped())
        };
        let mut child = Command::new(&words[0])
            .args(&words[1..])
            .current_dir(&self.dir)
            .env_clear()
            .envs(&self.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .unwrap_or_else(|error| panic!("`{}`: {error}", argv.join(" ")));
        if let Some(mut pipe) = child.stdin.take() {
            // A command that reads no stdin closes it early.
            let _ = pipe.write_all(self.stdin.as_bytes());
        }
        UserRun {
            argv,
            child,
            terminal,
            errors,
        }
    }
}

/// A command of the user that runs while the test goes on.
pub struct UserRun {
    argv: Vec<String>,
    child: Child,
    terminal: Option<OwnedFd>,
    errors: Option<super::pty::Errors>,
}

impl UserRun {
    #[must_use]
    pub fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// The terminal of the user closes, and the command with it.
    pub fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    #[track_caller]
    #[must_use]
    pub fn wait(self) -> Output {
        let (argv, pid) = (self.argv, self.child.id());
        let child = self.child;
        let (sender, result) = std::sync::mpsc::channel();
        // The thread reads both streams, so a long output blocks nothing.
        std::thread::spawn(move || sender.send(child.wait_with_output()));
        let output = result.recv_timeout(COMMAND_LIMIT).unwrap_or_else(|_| {
            process::signal(i32::try_from(pid).unwrap_or_default(), Signal::KILL);
            panic!(
                "`{}` did not end within {} seconds",
                argv.join(" "),
                COMMAND_LIMIT.as_secs()
            )
        });
        drop(self.terminal);
        let output = output.unwrap_or_else(|error| panic!("`{}`: {error}", argv.join(" ")));
        let errors = self.errors.map(super::pty::Errors::text);
        let piped = || String::from_utf8_lossy(&output.stderr).into_owned();
        Output::new(
            &argv,
            Answer {
                code: output.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: errors.unwrap_or_else(piped),
            },
        )
    }
}

/// The words that open a soldier with this name, also beside a fitting one.
fn opening<'a>(name: &'a str, rank: &'a str) -> Vec<&'a str> {
    match rank {
        "general" => vec!["open", rank],
        "aide" | "colonel" => vec!["open", rank, "--name", name, "--new", "--scope", name],
        _ => vec!["open", rank, "--name", name, "--new"],
    }
}

fn actions(program: &str, names: &[&str]) -> String {
    let lines: Vec<String> = names
        .iter()
        .map(|name| format!("{name} = [\"{program}\", \"{name}\"]\n"))
        .collect();
    format!("[actions]\n{}", lines.concat())
}

fn make_folder(path: &Path) {
    fs::create_dir_all(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
}

fn private(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
}
