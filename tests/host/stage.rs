//! A kitty of the test, and the program with folders of the test. Each window
//! that a test opens belongs to this kitty and closes with it.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::real_places::Created;

const SOON: Duration = Duration::from_secs(20);

/// One look at a state follows the other after this pause.
const PAUSE: Duration = Duration::from_millis(50);

pub struct Stage {
    /// The project and the folders of the program. It stands below the build and not
    /// in `/tmp`, because an agent can run in a sandbox with a `/tmp` of its own.
    pub folder: TempDir,
    /// The sockets of kitty and of the program. The path of a socket has a limit of
    /// 108 bytes, which a folder below the build can pass.
    short: TempDir,
    /// The parents of the folders of the program, by the variable that names them.
    homes: Vec<(&'static str, PathBuf)>,
    /// `None` until the test opens its first window.
    kitty: Option<Child>,
    service: Option<Child>,
    /// The places of the person that this test created. They go away after the
    /// service and each window are gone.
    pub created: Created,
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

fn is_there(pid: &Value) -> bool {
    // A process that ended can stay in the table without a command line.
    fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| !line.is_empty())
}

impl Stage {
    /// The folders of the test, with no window.
    pub fn new() -> Self {
        let folder = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let short = TempDir::new_in("/tmp").unwrap();
        let homes = [
            ("XDG_CONFIG_HOME", folder.path().join("config")),
            ("XDG_STATE_HOME", folder.path().join("state")),
            ("XDG_DATA_HOME", folder.path().join("data")),
            ("XDG_RUNTIME_DIR", short.path().join("run")),
        ];
        for (_, own) in &homes {
            fs::create_dir(own).unwrap();
        }
        Self {
            folder,
            short,
            homes: homes.to_vec(),
            kitty: None,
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
        let run = env::var_os("XDG_RUNTIME_DIR").expect("`XDG_RUNTIME_DIR` is set");
        for (name, real) in [("XDG_STATE_HOME", state), ("XDG_RUNTIME_DIR", run.into())] {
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

    pub fn open_the_first_window(&mut self) {
        let mut command = Command::new("kitty");
        command
            .args(["--config=NONE", "--title=agents-army host test"])
            .args(["-o", "allow_remote_control=socket-only"])
            .args(["-o", "confirm_os_window_close=0"])
            .arg(format!(
                "--listen-on=unix:{}",
                kitty_socket(self.short.path())
            ))
            .args(["sleep", "600"])
            .stdin(Stdio::null());
        for (name, _) in env::vars().filter(|(name, _)| name.starts_with("KITTY_")) {
            command.env_remove(name);
        }
        self.kitty = Some(command.spawn().expect("kitty starts"));
        wait_for("the kitty of the test opens no window", SOON, || {
            let own = self.windows();
            own.iter()
                .any(|one| one["desktop_window"].is_string())
                .then_some(())
        });
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// The program with its own folders. `KITTY_PID` leads each new window to the
    /// kitty of the test.
    pub fn program(&self) -> Command {
        let mut command = Command::new(program());
        command
            .env_remove("KITTY_PID")
            .env_remove("AGENTS_ARMY_SOCKET");
        if let Some(kitty) = &self.kitty {
            command.env("KITTY_PID", kitty.id().to_string());
        }
        command.envs(self.homes.iter().map(|(name, folder)| (name, folder)));
        command
    }

    /// Run one action of a shipped profile.
    #[track_caller]
    pub fn act(&self, profile: &str, action: &str, input: Value) -> Value {
        let output = self.try_to_act(profile, action, input);
        let cause = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{profile} {action}: {cause}");
        serde_json::from_slice(&output.stdout).unwrap_or(Value::Null)
    }

    /// As [`Stage::act`], where the action can fail.
    pub fn try_to_act(&self, profile: &str, action: &str, mut input: Value) -> Output {
        input["schema_version"] = json!(1);
        let mut command = self.program();
        command.args(["adapter", profile, action]);
        let command = command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.stderr(Stdio::piped()).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.to_string().as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }

    /// The windows of the kitty of the test, and of no other one.
    pub fn windows(&self) -> Vec<Value> {
        let Some(kitty) = &self.kitty else {
            return Vec::new();
        };
        let output = self.try_to_act("kitty", "list", json!({}));
        let all: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
        let own = format!("{}:", kitty.id());
        let is_own = |one: &&Value| one["window"].as_str().unwrap().starts_with(&own);
        let all = all["windows"].as_array().into_iter().flatten();
        all.filter(is_own).cloned().collect()
    }

    /// Press keys in a part of a tab, as `kitty @ send-text` writes them. The tab can
    /// be gone, and the next look at it tells that.
    pub fn press(&self, pid: &Value, keys: &str) {
        let _ = Command::new("kitty")
            .arg("@")
            .arg(format!("--to=unix:{}", kitty_socket(self.short.path())))
            .args(["send-text", &format!("--match=pid:{pid}"), "--", keys])
            .status()
            .unwrap();
    }

    pub fn start_the_service(&mut self) {
        let mut command = self.program();
        command.args(["service", "run"]).stdin(Stdio::null());
        self.service = Some(command.spawn().unwrap());
        wait_for("the service does not answer", SOON, || {
            let list = self.program().args(["list", "--json"]).output().unwrap();
            list.status.success().then_some(())
        });
    }

    pub fn stop_the_service(&mut self) {
        if let Some(mut service) = self.service.take() {
            stop(&mut service);
        }
    }
}

fn stop(child: &mut Child) {
    let pid = rustix::process::Pid::from_child(child);
    let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    let _ = child.wait();
}

pub fn home() -> PathBuf {
    env::var_os("HOME").expect("`HOME` is set").into()
}

fn kitty_socket(folder: &Path) -> String {
    folder.join("kitty").display().to_string()
}

pub fn program() -> PathBuf {
    let named = env::var_os("AGENTS_ARMY_BIN").map(PathBuf::from);
    named.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/agents-army"))
}

impl Drop for Stage {
    fn drop(&mut self) {
        let windows = self.windows();
        let tabs = windows
            .iter()
            .flat_map(|one| one["tabs"].as_array().unwrap());
        let running = tabs.flat_map(|tab| tab["processes"].as_array().unwrap());
        let running: Vec<Value> = running.map(|one| one["pid"].clone()).collect();
        for child in self.service.iter_mut().chain(&mut self.kitty) {
            stop(child);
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
