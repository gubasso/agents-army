//! The program with folders of the test, and the sessions of the test. Each session is a
//! kitty of its own, and it ends with the test.
//!
//! Each step has a limit of its own, also each program that a test runs. All limits of one
//! test together stay below the one of nextest, which ends a test without its cleanup.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::Write as _;
use std::os::fd::OwnedFd;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use rustix::net::sockopt::socket_peercred;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::real_places::Created;

const SOON: Duration = Duration::from_secs(15);

/// One short program, such as a look at the sessions.
pub const LOOK: Duration = Duration::from_secs(5);

/// The start of a login shell, of kitty, and of the program in it.
pub const TO_OPEN: Duration = Duration::from_secs(40);

/// One look at a state follows the other after this pause.
const PAUSE: Duration = Duration::from_millis(50);

/// The start of the name of each socket that the program or the test gives to a kitty.
const OWN: &str = "agents-army-";

/// The name of the program in the folder of the test.
const NAME: &str = "agents-army";

pub struct Stage {
    /// The project and the folders of the program. It stands below the build and not
    /// in `/tmp`, because an agent can run in a sandbox with a `/tmp` of its own.
    pub folder: TempDir,
    /// The sockets of kitty and of the program, which only have to live as long as this
    /// value. The path of a socket has a limit of 108 bytes, which a folder below the
    /// build can pass.
    short: TempDir,
    /// The parents of the folders of the program, by the variable that names them.
    homes: Vec<(&'static str, PathBuf)>,
    /// `None` until the test opens its first session.
    kitty: Option<Child>,
    /// The sockets that were there before the test, which belong to the person.
    before: BTreeSet<String>,
    service: Option<Child>,
    /// The places of the person that this test created. They go away after the
    /// service and each window are gone.
    pub created: Created,
}

/// The recipe `host-test` alone sets this variable, for its own run.
const STARTED_BY_A_PERSON: &str = "AGENTS_ARMY_HOST_TESTS";

/// End a test that nobody started on purpose, such as with a bare `cargo nextest run`.
/// Each test that opens a window, or starts a unit or an agent, calls it before it
/// touches anything.
#[track_caller]
pub fn only_for_a_person() {
    assert!(
        env::var_os(STARTED_BY_A_PERSON).is_some_and(|value| value == "1"),
        "this test opens windows, starts units, or uses a paid agent. A person starts it \
         with `just host-test`."
    );
}

/// Look until there is a value, or fail with what the test waited for.
#[track_caller]
pub fn wait_for<T>(what: &str, limit: Duration, mut look: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = look() {
            return value;
        }
        assert!(start.elapsed() < limit, "after {limit:?}: {what}");
        thread::sleep(PAUSE);
    }
}

/// A program that hangs ends at this limit, so that the cleanup always runs.
pub fn within(limit: Duration, program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new("timeout");
    let seconds = limit.as_secs().to_string();
    command.args(["--signal=KILL", &seconds]).arg(program);
    command
}

/// The runtime folder of the person.
pub fn real_runtime() -> PathBuf {
    let folder = env::var_os("XDG_RUNTIME_DIR").expect("`XDG_RUNTIME_DIR` is set");
    folder.into()
}

/// `systemd-run` looks for the systemd of the user in the folder of the sockets.
pub fn link_the_systemd(run: &Path) {
    let real = real_runtime();
    fs::create_dir(run.join("systemd")).unwrap();
    for socket in ["bus", "systemd/private"] {
        symlink(real.join(socket), run.join(socket)).unwrap();
    }
}

fn is_there(pid: &Value) -> bool {
    // A process that ended can stay in the table without a command line.
    fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| !line.is_empty())
}

impl Stage {
    /// The folders of the test, with no window.
    pub fn new() -> Self {
        only_for_a_person();
        let folder = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let short = tempfile::Builder::new().prefix("aa-").tempdir_in("/tmp");
        let short = short.unwrap();
        let homes = [
            ("XDG_CONFIG_HOME", folder.path().join("config")),
            ("XDG_STATE_HOME", folder.path().join("state")),
            ("XDG_DATA_HOME", folder.path().join("data")),
            ("XDG_RUNTIME_DIR", short.path().join("run")),
        ];
        tell_what_can_stay(folder.path(), short.path());
        for (_, own) in &homes {
            fs::create_dir(own).unwrap();
        }
        link_the_systemd(&short.path().join("run"));
        // The command line of the service names the folder of the test this way.
        symlink(
            fs::canonicalize(program()).unwrap(),
            short.path().join(NAME),
        )
        .unwrap();
        Self {
            folder,
            short,
            homes: homes.to_vec(),
            kitty: None,
            before: BTreeSet::new(),
            service: None,
            created: Created::default(),
        }
    }

    /// Put the state and the sockets where the program has them for this person. An
    /// agent in a sandbox can reach them only there. The test ends here if one of
    /// the two folders exists.
    #[track_caller]
    pub fn use_the_real_places(&mut self) {
        let state = env::var_os("XDG_STATE_HOME").map(PathBuf::from);
        let state = state.filter(|path| path.is_absolute());
        let state = state.unwrap_or_else(|| home().join(".local/state"));
        let run = real_runtime();
        let sockets = run.join("kitty");
        self.before = sockets_in(&sockets)
            .filter(|name| name.starts_with(OWN))
            .collect();
        tell_which_windows_can_stay(&sockets, &self.before);
        for (name, real) in [("XDG_STATE_HOME", state), ("XDG_RUNTIME_DIR", run)] {
            let created = self.created.folder(&real.join("agents-army"));
            created.unwrap_or_else(|why| panic!("{why}"));
            let mut homes = self.homes.iter_mut();
            homes.find(|(one, _)| *one == name).unwrap().1 = real;
        }
    }

    /// The folder that this variable names for the program.
    pub fn home_of(&self, variable: &str) -> &Path {
        let mut homes = self.homes.iter();
        &homes.find(|(name, _)| *name == variable).unwrap().1
    }

    /// The folder where the program finds each kitty.
    fn sockets(&self) -> PathBuf {
        self.home_of("XDG_RUNTIME_DIR").join("kitty")
    }

    /// Whether the test or its program made the socket with this name.
    fn is_own(&self, name: &str) -> bool {
        name.starts_with(OWN) && !self.before.contains(name)
    }

    /// Open a session that is there before the ones of the program.
    pub fn open_the_first_session(&mut self) {
        let sockets = self.sockets();
        fs::create_dir_all(&sockets).unwrap();
        let socket = sockets.join(format!("{OWN}host-test-{}", std::process::id()));
        let mut command = Command::new("kitty");
        command
            .args(["--config=NONE", "--title=agents-army host test"])
            .args(["-o", "allow_remote_control=socket-only"])
            .args(["-o", "confirm_os_window_close=0"])
            .arg(format!("--listen-on=unix:{}", socket.display()))
            .args(["sleep", "600"])
            .stdin(Stdio::null());
        for (name, _) in env::vars().filter(|(name, _)| name.starts_with("KITTY_")) {
            command.env_remove(name);
        }
        self.kitty = Some(command.spawn().expect("kitty starts"));
        wait_for("the kitty of the test opens no window", SOON, || {
            let own = self.sessions();
            own.iter()
                .any(|one| one["desktop_window"].is_string())
                .then_some(())
        });
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// The program with its own folders.
    pub fn program(&self, limit: Duration) -> Command {
        self.with_the_folders(within(limit, program()))
    }

    fn with_the_folders(&self, mut command: Command) -> Command {
        command.env_remove("AGENTS_ARMY_SOCKET");
        command.envs(self.homes.iter().map(|(name, folder)| (name, folder)));
        command
    }

    /// Run one action of a shipped profile.
    #[track_caller]
    pub fn act(&self, profile: &str, action: &str, input: Value) -> Value {
        self.act_within(LOOK, profile, action, input)
    }

    /// As [`Stage::act`], with another limit.
    #[track_caller]
    pub fn act_within(&self, limit: Duration, profile: &str, action: &str, input: Value) -> Value {
        let output = self.try_to_act(limit, profile, action, input);
        let cause = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{profile} {action}: {cause}");
        serde_json::from_slice(&output.stdout).unwrap_or(Value::Null)
    }

    /// As [`Stage::act`], where the action can fail.
    pub fn try_to_act(
        &self,
        limit: Duration,
        profile: &str,
        action: &str,
        mut input: Value,
    ) -> Output {
        input["schema_version"] = json!(1);
        let mut command = self.program(limit);
        command.args(["adapter", profile, action]);
        let command = command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.stderr(Stdio::piped()).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.to_string().as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }

    /// The sessions of the test, and no other ones.
    pub fn sessions(&self) -> Vec<Value> {
        let output = self.try_to_act(LOOK, "kitty", "list", json!({}));
        let all: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
        let is_own = |one: &&Value| self.is_own(socket_of(&one["session"]));
        let all = all["sessions"].as_array().into_iter().flatten();
        all.filter(is_own).cloned().collect()
    }

    /// The id of the tab that a session shows. Only kitty itself tells it.
    #[track_caller]
    pub fn active_tab(&self, session: &Value) -> Value {
        let name = socket_of(session);
        let socket = self.sockets().join(name);
        let to = format!("--to=unix:{}", socket.display());
        let output = within(LOOK, "kitty").args(["@", &to, "ls"]).output();
        // The list has the environment of each program, so no failure shows it.
        let all: Option<Value> = serde_json::from_slice(&output.unwrap().stdout).ok();
        let all = all.expect("kitty gives its list");
        let mut own = all.as_array().into_iter().flatten();
        let own = own.find(|one| *session == format!("{name}:{}", one["id"]));
        let tabs = own.and_then(|own| own["tabs"].as_array());
        let mut tabs = tabs.into_iter().flatten();
        let active = tabs.find(|tab| tab["is_active"] == true);
        json!(format!("{name}:{}", active.expect("an active tab")["id"]))
    }

    /// Press keys in a part of a tab, as `kitty @ send-text` writes them. The tab can
    /// be gone, and the next look at it tells that.
    pub fn press(&self, session: &Value, pid: &Value, keys: &str) {
        let socket = self.sockets().join(socket_of(session));
        let _ = within(LOOK, "kitty")
            .arg("@")
            .arg(format!("--to=unix:{}", socket.display()))
            .args(["send-text", &format!("--match=pid:{pid}"), "--", keys])
            .status()
            .unwrap();
    }

    pub fn start_the_service(&mut self) {
        let mut command = self.with_the_folders(Command::new(self.short.path().join(NAME)));
        command.args(["service", "run"]).stdin(Stdio::null());
        self.service = Some(command.spawn().unwrap());
        wait_for("the service does not answer", SOON, || {
            let list = self.program(LOOK).args(["list", "--json"]).output();
            let list = list.unwrap();
            list.status.success().then_some(())
        });
    }
}

/// nextest shows this text when the test fails or gets killed.
fn tell_what_can_stay(folder: &Path, short: &Path) {
    let (folder, short) = (folder.display(), short.display());
    eprintln!(
        "If this test gets killed, its service, its windows, and its folders stay. These \
         commands end them:\n  pkill -KILL -f {short}/\n  rm -r {short} '{folder}'"
    );
}

/// The windows of a test that uses the runtime folder of the person. A window that was
/// there before belongs to the person, so no command here ends it.
fn tell_which_windows_can_stay(sockets: &Path, before: &BTreeSet<String>) {
    let own = sockets.join(OWN).display().to_string();
    if before.is_empty() {
        eprintln!("This command ends its windows:\n  pkill -KILL -f {own}");
        return;
    }
    let before: Vec<&str> = before.iter().map(String::as_str).collect();
    eprintln!(
        "This command shows its windows, and `kill <pid>` ends one:\n  pgrep -af {own}\n\
         These ones are yours, and no part of the test: {}",
        before.join(", ")
    );
}

/// Ask a program to end, and end it after a limit.
fn stop(child: &mut Child) {
    let _ = rustix::process::kill_process(Pid::from_child(child), Signal::TERM);
    let start = Instant::now();
    while start.elapsed() < LOOK {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        thread::sleep(PAUSE);
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn home() -> PathBuf {
    env::var_os("HOME").expect("`HOME` is set").into()
}

/// The id of a session is the name of the socket of its kitty and a number.
fn socket_of(session: &Value) -> &str {
    let (socket, _) = session.as_str().unwrap().rsplit_once(':').unwrap();
    socket
}

fn sockets_in(folder: &Path) -> impl Iterator<Item = String> + use<> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter_map(|entry| entry.file_name().into_string().ok())
}

/// The process of each kitty that listens in this folder.
pub fn terminals_in(folder: &Path, is_own: impl Fn(&str) -> bool) -> Vec<Pid> {
    let sockets = sockets_in(folder).filter(|name| is_own(name));
    let processes = sockets.filter_map(|name| {
        let stream = UnixStream::connect(folder.join(name)).ok()?;
        Some(socket_peercred(&stream).ok()?.pid)
    });
    processes.collect()
}

/// A process whose command line holds this text. The id of one that ended can belong
/// to a process of the person now, and the descriptor never does.
pub fn own_process(pid: Pid, text: &str) -> Option<OwnedFd> {
    let process = pidfd_open(pid, PidfdFlags::empty()).ok()?;
    let line = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let line = String::from_utf8_lossy(&line).into_owned();
    line.contains(text).then_some(process)
}

pub fn kill(pid: Pid, text: &str) {
    if let Some(process) = own_process(pid, text) {
        let _ = pidfd_send_signal(process, Signal::KILL);
    }
}

pub fn program() -> PathBuf {
    let named = env::var_os("AGENTS_ARMY_BIN").map(PathBuf::from);
    named.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/agents-army"))
}

impl Drop for Stage {
    fn drop(&mut self) {
        let sessions = self.sessions();
        let tabs = sessions
            .iter()
            .flat_map(|one| one["tabs"].as_array().unwrap());
        let running = tabs.flat_map(|tab| tab["processes"].as_array().unwrap());
        let running: Vec<Value> = running.map(|one| one["pid"].clone()).collect();
        for child in self.service.iter_mut().chain(&mut self.kitty) {
            stop(child);
        }
        // The service does not end its sessions. The path of a socket is in the command
        // line of its kitty.
        let sockets = self.sockets();
        for terminal in terminals_in(&sockets, |name| self.is_own(name)) {
            kill(terminal, &sockets.join(OWN).display().to_string());
        }
        for name in sockets_in(&sockets).filter(|name| self.is_own(name)) {
            let _ = fs::remove_file(sockets.join(name));
        }
        // The end of a terminal ends each program in it.
        let start = Instant::now();
        while running.iter().any(is_there) && start.elapsed() < SOON {
            thread::sleep(PAUSE);
        }
        let left: Vec<&Value> = running.iter().filter(|pid| is_there(pid)).collect();
        assert!(
            left.is_empty() || thread::panicking(),
            "these processes go on: {left:?}"
        );
    }
}
