//! The unit of the service, with the systemd of the user. The unit of the test has a
//! name of its own, so no test touches the service of a person.
//!
//! Each step has a limit of its own, and all limits of one test together stay below
//! the one of nextest, which ends a test without its cleanup. Where somebody kills a
//! test, a unit `agents-army-test-*` and a kitty of its folder can stay. The output of
//! the test then names them, and how to remove them.

use std::cell::Cell;
use std::ffi::OsStr;
use std::io::Write as _;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use rustix::process::{Pid, Signal, pidfd_send_signal};
use serde_json::Value;
use tempfile::TempDir;

use crate::stage::{kill, only_for_a_person, own_process, program, terminals_in, wait_for};

/// A rule gives a new start this long.
const RESTART: Duration = Duration::from_secs(5);

const SOON: Duration = Duration::from_secs(10);

/// The start of a login shell, of kitty, and of the agent in it.
const TO_OPEN: Duration = Duration::from_secs(40);

/// The folders of the program below the folder of the test.
const FOLDERS: [(&str, &str); 5] = [
    ("HOME", "home"),
    ("XDG_CONFIG_HOME", "config"),
    ("XDG_STATE_HOME", "state"),
    ("XDG_DATA_HOME", "data"),
    ("XDG_RUNTIME_DIR", "run"),
];

/// What the service needs to open a window. The systemd of the user can lack them.
const OF_THE_DESKTOP: [&str; 4] = ["PATH", "DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS"];

/// An agent that costs nothing and reports nothing.
const PROFILE: &str = r#"
start = ["{rules}", "{message}"]
process = ["agent"]

[message]
way = "event"

[message.answers]
prompt = "{message}"
"#;

/// The tab of the session is the only one in its window.
const CONFIGURATION: &str = r#"
[[agents.list]]
id = "silent"
command = ["AGENT"]

[places]
terminal = "kitty"
first_tab = []
"#;

/// A child of the service. Its command line has the path of this script, and so the
/// folder of the test. Without the test, it ends after ten minutes.
const CHILD: &str = "count=0\nwhile [ $count -lt 600 ]; do\n    sleep 1\n    \
                     count=$((count + 1))\ndone\n";

/// It holds a text that is in no file, as an editor does, and writes it after a signal.
/// Without the test, it ends after ten minutes.
const AGENT: &str = r#"#!/bin/sh
text="not saved by $$"
trap 'echo "$text" >> "FOLDER/saved"' USR1
echo $$ > "FOLDER/agent.new"
mv "FOLDER/agent.new" "FOLDER/agent"
count=0
while [ $count -lt 600 ]; do
    sleep 1
    count=$((count + 1))
done
"#;

/// A unit that goes away with the test.
struct Unit {
    name: String,
    file: PathBuf,
    /// The home and the sockets of the program, and the list of its children.
    folder: TempDir,
    /// Whether the test asked for a window, which can come late.
    opens: Cell<bool>,
}

/// How the service ends.
#[derive(Clone, Copy, Debug)]
enum End {
    Stop,
    Restart,
    Kill,
}

/// The window of the program, and the agent in it.
struct Window {
    ids: [Value; 2],
    agent: OwnedFd,
    pid: Pid,
}

/// A line of a unit that sets a variable to exactly this value.
fn variable(name: &str, value: &str) -> String {
    let value = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("Environment=\"{name}={}\"\n", value.replace('%', "%%"))
}

/// A program that hangs ends at this limit, so that the cleanup always runs.
fn within(limit: Duration, program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new("timeout");
    let seconds = limit.as_secs().to_string();
    command.args(["--signal=KILL", &seconds]).arg(program);
    command
}

fn systemctl(words: &[&str]) -> Output {
    let mut command = within(SOON, "systemctl");
    command.arg("--user").args(words).output().unwrap()
}

#[track_caller]
fn must(words: &[&str]) {
    let output = systemctl(words);
    let (status, error) = (output.status, String::from_utf8_lossy(&output.stderr));
    assert!(status.success(), "{words:?} ends with {status}: {error}");
}

impl Unit {
    /// The unit of the program, with the folders of the test and one change.
    fn install(change: impl FnOnce(&Path, String) -> String) -> Self {
        only_for_a_person();
        let folder = tempfile::Builder::new().prefix("aa-").tempdir_in("/tmp");
        let folder = folder.unwrap();
        let text = include_str!("../../assets/systemd/agents-army.service");
        let program = fs::canonicalize(program()).unwrap();
        // A service that ignores a stop ends before the limit of `systemctl`.
        let mut variables = String::from("[Service]\nTimeoutStopSec=5\n");
        for (name, path) in FOLDERS {
            let path = folder.path().join(path);
            fs::create_dir(&path).unwrap();
            variables += &variable(name, path.to_str().unwrap());
        }
        for name in OF_THE_DESKTOP {
            if let Ok(value) = env::var(name) {
                variables += &variable(name, &value);
            }
        }
        // systemd forgets what is there at the end of the login.
        let runtime = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap());
        if let Ok(display) = env::var("WAYLAND_DISPLAY") {
            let display = runtime.join(display);
            variables += &variable("WAYLAND_DISPLAY", display.to_str().unwrap());
        }
        // `systemd-run` looks for the systemd of the user in the folder of the sockets.
        let run = folder.path().join("run");
        fs::create_dir(run.join("systemd")).unwrap();
        for socket in ["bus", "systemd/private"] {
            symlink(runtime.join(socket), run.join(socket)).unwrap();
        }
        let text = change(folder.path(), text.replace("[Service]\n", &variables));
        let word = ["{", "program", "}"].concat();
        assert!(text.contains(&word), "{text}");
        let text = text.replace(&word, program.to_str().unwrap());
        let units = runtime.join("systemd/user");
        fs::create_dir_all(&units).unwrap();
        // The name of the folder is new for each unit.
        let own = folder.path().file_name().unwrap().to_str().unwrap();
        let name = format!("agents-army-test-{own}.service");
        let unit = Self {
            file: units.join(&name),
            name,
            folder,
            opens: Cell::new(false),
        };
        unit.tell_what_can_stay();
        fs::write(&unit.file, text).unwrap();
        must(&["daemon-reload"]);
        must(&["start", &unit.name]);
        unit
    }

    /// Each start of the service gets a child first, as an agent that it started.
    fn with_a_child() -> Self {
        Self::install(|folder, text| {
            let word = ["{", "program", "}"].concat();
            let start = format!("ExecStart=\"{word}\" service run");
            assert!(text.contains(&start), "{text}");
            let (child, children) = (folder.join("child"), folder.join("children"));
            fs::write(&child, CHILD).unwrap();
            let with_a_child = format!(
                "ExecStart=/bin/sh -c '/bin/sh \"{}\" & echo $$! >> \"{}\"; exec \"{word}\" service run'",
                child.display(),
                children.display(),
            );
            text.replace(&start, &with_a_child)
        })
    }

    /// nextest shows this text when the test fails or gets killed.
    fn tell_what_can_stay(&self) {
        let (name, file, folder) = (&self.name, &self.file, self.folder.path());
        let (file, folder) = (file.display(), folder.display());
        eprintln!(
            "If this test gets killed, its service and its window stay. These commands \
             end them:\n  systemctl --user stop {name}\n  pkill -KILL -f {folder}/\n  \
             rm {file}\n  systemctl --user daemon-reload\n  rm -r {folder}"
        );
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// The program with the folders of the test.
    fn program(&self, limit: Duration) -> Command {
        let mut command = within(limit, program());
        command.envs(FOLDERS.map(|(name, folder)| (name, self.at(folder))));
        command.env_remove("AGENTS_ARMY_SOCKET");
        command
    }

    /// The main process, where one runs.
    fn pid(&self) -> Option<u32> {
        let shown = systemctl(&["show", "--property=MainPID", "--value", &self.name]);
        let pid = String::from_utf8_lossy(&shown.stdout).trim().parse();
        pid.ok().filter(|pid| *pid != 0)
    }

    /// The children of each start until now.
    fn children(&self) -> Vec<Pid> {
        let list = fs::read_to_string(self.at("children"));
        let list = list.unwrap_or_default();
        // The cleanup uses it too, so a line that is no id stops nothing.
        let pids = list.lines().filter_map(|pid| pid.parse().ok());
        pids.filter_map(Pid::from_raw).collect()
    }

    /// No end of the service ends a child of it.
    #[track_caller]
    fn keeps_its_children(&self, count: usize) {
        let children = self.children();
        assert_eq!(children.len(), count);
        for child in children {
            let process = own_process(child, self.folder.path().to_str().unwrap());
            assert!(process.is_some(), "{child:?} ended");
        }
    }

    fn answers(&self) -> bool {
        let output = self.program(RESTART).arg("list").output().unwrap();
        output.status.success()
    }

    #[track_caller]
    fn wait_for_another(&self, last: Option<u32>, limit: Duration) -> u32 {
        wait_for("a service that answers", limit, || {
            let pid = self.pid().filter(|pid| Some(*pid) != last)?;
            self.answers().then_some(pid)
        })
    }

    fn terminals(&self) -> Vec<Pid> {
        terminals_in(&self.at("run/kitty"), |_| true)
    }

    /// The ids of the window and the tab, for each tab of the terminals of the test.
    #[track_caller]
    fn tabs(&self) -> Vec<[Value; 2]> {
        let mut command = self.program(SOON);
        command.args(["adapter", "kitty", "list"]);
        let command = command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(br#"{ "schema_version": 1 }"#).unwrap();
        drop(stdin);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let all: Value = serde_json::from_slice(&output.stdout).unwrap();
        let windows = all["windows"].as_array().unwrap().iter();
        let tabs = windows.flat_map(|window| {
            let tabs = window["tabs"].as_array().unwrap().iter();
            tabs.map(|tab| [window["window"].clone(), tab["tab"].clone()])
        });
        tabs.collect()
    }

    /// Let the service open a session in the first window of a terminal.
    #[track_caller]
    fn open_the_first_window(&self) -> Window {
        let agent = self.at("home/agent");
        let folder = self.folder.path().to_str().unwrap();
        fs::write(&agent, AGENT.replace("FOLDER", folder)).unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
        let own = self.at("config/agents-army");
        fs::create_dir_all(own.join("agents")).unwrap();
        fs::write(own.join("agents/silent.toml"), PROFILE).unwrap();
        let configuration = CONFIGURATION.replace("AGENT", agent.to_str().unwrap());
        fs::write(own.join("config.toml"), configuration).unwrap();
        let project = self.at("home/shop");
        let mut git = within(SOON, "git");
        let git = git.args(["init", "--quiet"]).arg(&project).status();
        assert!(git.unwrap().success());

        assert_eq!(self.terminals(), []);
        self.opens.set(true);
        let mut open = self.program(TO_OPEN);
        let output = open.args(["open", "captain"]).arg(&project).output();
        let output = output.unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{}: {error}", output.status);
        let pid = wait_for("the agent did not start", SOON, || {
            let pid = fs::read_to_string(self.at("agent")).ok()?;
            Pid::from_raw(pid.trim().parse().ok()?)
        });
        let agent = own_process(pid, folder).expect("the agent runs");
        let [terminal] = self.terminals()[..] else {
            panic!("not one terminal");
        };
        // The end of the unit reaches only what is in its own group.
        let group = fs::read_to_string(format!("/proc/{terminal}/cgroup")).unwrap();
        assert!(!group.contains(&self.name), "{group}");
        let mut tabs = self.tabs();
        assert_eq!(tabs.len(), 1);
        let ids = tabs.remove(0);
        Window { ids, agent, pid }
    }

    /// The same window is there, and the agent in it still holds its text.
    #[track_caller]
    fn still_shows(&self, window: &Window) {
        assert_eq!(self.tabs(), std::slice::from_ref(&window.ids));
        let sent = pidfd_send_signal(&window.agent, Signal::USR1);
        assert!(sent.is_ok(), "the agent ended");
        let text = wait_for("the agent lost its text", SOON, || {
            let text = fs::read_to_string(self.at("saved")).ok()?;
            text.ends_with('\n').then_some(text)
        });
        assert_eq!(text, format!("not saved by {}\n", window.pid));
    }
}

impl Drop for Unit {
    fn drop(&mut self) {
        let _ = systemctl(&["stop", &self.name]);
        let folder = self.folder.path().display().to_string();
        for child in self.children() {
            kill(child, &folder);
        }
        // An opening goes on after the end of the service, so its window can come late.
        let start = Instant::now();
        while self.opens.get() && self.terminals().is_empty() && start.elapsed() < SOON {
            thread::sleep(Duration::from_millis(50));
        }
        for terminal in self.terminals() {
            kill(terminal, &folder);
        }
        let agent = fs::read_to_string(self.at("agent")).unwrap_or_default();
        if let Some(agent) = agent.trim().parse().ok().and_then(Pid::from_raw) {
            kill(agent, &folder);
        }
        let _ = systemctl(&["reset-failed", &self.name]);
        let _ = fs::remove_file(&self.file);
        let _ = systemctl(&["daemon-reload"]);
    }
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_killed_service_starts_again() {
    let unit = Unit::with_a_child();
    let mut pid = unit.wait_for_another(None, SOON);
    // Many ends in a short time stop no later start.
    for count in 2..=7 {
        must(&["kill", "--kill-whom=main", "--signal=KILL", &unit.name]);
        pid = unit.wait_for_another(Some(pid), RESTART);
        unit.keeps_its_children(count);
    }
    must(&["restart", &unit.name]);
    let _ = unit.wait_for_another(Some(pid), RESTART);
    unit.keeps_its_children(8);
    must(&["stop", &unit.name]);
    assert_eq!(unit.pid(), None);
    unit.keeps_its_children(8);
    assert!(!unit.answers());
}

/// The window is the first one of its terminal, so the service starts the terminal too.
#[track_caller]
fn the_first_window_stays(end: End, change: impl FnOnce(&str) -> String) {
    let unit = Unit::install(|_, text| change(&text));
    let pid = unit.wait_for_another(None, SOON);
    let window = unit.open_the_first_window();
    match end {
        End::Stop => {
            must(&["stop", &unit.name]);
            assert_eq!(unit.pid(), None);
        }
        End::Restart => must(&["restart", &unit.name]),
        End::Kill => must(&["kill", "--kill-whom=main", "--signal=KILL", &unit.name]),
    }
    if !matches!(end, End::Stop) {
        let _ = unit.wait_for_another(Some(pid), RESTART);
    }
    unit.still_shows(&window);
}

/// The scope of the window alone keeps it, without the help of the unit.
fn without_the_kill_mode(text: &str) -> String {
    let line = "KillMode=process\n";
    assert!(text.contains(line), "{text}");
    text.replace(line, "")
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_stop_keeps_the_first_window() {
    the_first_window_stays(End::Stop, str::to_owned);
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_stop_keeps_the_first_window_without_the_kill_mode() {
    the_first_window_stays(End::Stop, without_the_kill_mode);
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_restart_keeps_the_first_window() {
    the_first_window_stays(End::Restart, str::to_owned);
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_restart_keeps_the_first_window_without_the_kill_mode() {
    the_first_window_stays(End::Restart, without_the_kill_mode);
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_kill_keeps_the_first_window() {
    the_first_window_stays(End::Kill, str::to_owned);
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_kill_keeps_the_first_window_without_the_kill_mode() {
    the_first_window_stays(End::Kill, without_the_kill_mode);
}
