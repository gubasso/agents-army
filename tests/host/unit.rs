//! The unit of the service, with the systemd of the user. The unit of the test has a
//! name of its own, so no test touches the service of a person.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;
use std::{env, fs};

use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use tempfile::TempDir;

use crate::stage::{program, wait_for};

/// A rule gives a new start this long.
const RESTART: Duration = Duration::from_secs(5);

const SOON: Duration = Duration::from_secs(10);

/// A unit that goes away with the test.
struct Unit {
    name: String,
    file: PathBuf,
    /// The home and the sockets of the program, and the list of its children.
    folder: TempDir,
}

fn systemctl(words: &[&str]) -> Output {
    let mut command = Command::new("systemctl");
    command.arg("--user").args(words).output().unwrap()
}

#[track_caller]
fn must(words: &[&str]) {
    let output = systemctl(words);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{words:?}: {error}");
}

impl Unit {
    /// The unit of the program, with the folders of the test.
    fn install() -> Self {
        let folder = tempfile::Builder::new().prefix("aa-").tempdir_in("/tmp");
        let folder = folder.unwrap();
        let text = include_str!("../../assets/systemd/agents-army.service");
        let program = fs::canonicalize(program()).unwrap();
        let mut variables = String::from("[Service]\n");
        for (name, path) in [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_RUNTIME_DIR", "run"),
        ] {
            let path = folder.path().join(path);
            fs::create_dir(&path).unwrap();
            let _ = writeln!(variables, "Environment=\"{name}={}\"", path.display());
        }
        let word = ["{", "program", "}"].concat();
        // Each start of the service gets a child first, as an agent that it started.
        let start = ["ExecStart=\"", &word, "\" service run"].concat();
        assert!(text.contains(&start), "{text}");
        let children = folder.path().join("children");
        let with_a_child = format!(
            "ExecStart=/bin/sh -c 'sleep 600 & echo $$! >> \"{}\"; exec \"{}\" service run'",
            children.display(),
            program.display()
        );
        let text = text
            .replace(&start, &with_a_child)
            .replace("[Service]\n", &variables);
        let name = format!("agents-army-test-{}.service", std::process::id());
        // systemd forgets what is there at the end of the login.
        let runtime = env::var("XDG_RUNTIME_DIR").unwrap();
        let units = Path::new(&runtime).join("systemd/user");
        fs::create_dir_all(&units).unwrap();
        let file = units.join(&name);
        fs::write(&file, text).unwrap();
        let unit = Self { name, file, folder };
        must(&["daemon-reload"]);
        must(&["start", &unit.name]);
        unit
    }

    /// The main process, where one runs.
    fn pid(&self) -> Option<u32> {
        let shown = systemctl(&["show", "--property=MainPID", "--value", &self.name]);
        let pid = String::from_utf8_lossy(&shown.stdout).trim().parse();
        pid.ok().filter(|pid| *pid != 0)
    }

    /// The children of each start until now.
    fn children(&self) -> Vec<Pid> {
        let list = fs::read_to_string(self.folder.path().join("children"));
        let list = list.unwrap_or_default();
        let pids = list.lines().map(|pid| pid.parse().unwrap());
        pids.map(|pid| Pid::from_raw(pid).unwrap()).collect()
    }

    /// No end of the service ends a child of it.
    #[track_caller]
    fn keeps_its_children(&self, count: usize) {
        let children = self.children();
        assert_eq!(children.len(), count);
        for child in children {
            assert!(test_kill_process(child).is_ok(), "{child:?} ended");
        }
    }

    fn answers(&self) -> bool {
        let run = self.folder.path().join("run");
        let mut command = Command::new(program());
        command.args(["list"]).env("XDG_RUNTIME_DIR", run);
        command.env_remove("AGENTS_ARMY_SOCKET");
        command.output().unwrap().status.success()
    }

    #[track_caller]
    fn wait_for_another(&self, last: Option<u32>, limit: Duration) -> u32 {
        wait_for("a service that answers", limit, || {
            let pid = self.pid().filter(|pid| Some(*pid) != last)?;
            self.answers().then_some(pid)
        })
    }
}

impl Drop for Unit {
    fn drop(&mut self) {
        let _ = systemctl(&["stop", &self.name]);
        for child in self.children() {
            let _ = kill_process(child, Signal::KILL);
        }
        let _ = systemctl(&["reset-failed", &self.name]);
        let _ = fs::remove_file(&self.file);
        let _ = systemctl(&["daemon-reload"]);
    }
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_killed_service_starts_again() {
    let unit = Unit::install();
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
