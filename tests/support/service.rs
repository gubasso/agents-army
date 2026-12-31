//! The supervisor of the service, and the program `systemctl` that controls it.
//!
//! It starts the service again after each end that nobody asked for, as the
//! unit does under systemd.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Resource, Rlimit, Signal, getrlimit, prlimit};

use super::process::{family, is_running, processes, signal};
use super::protocol::{Answer, Unit};
use super::terminal::failure;
use super::wait::{SOON, look_until, wait_for};

const UNIT: &str = "agents-army.service";
const RESTART_AFTER: Duration = Duration::from_millis(100);

#[derive(Default)]
struct State {
    wanted: bool,
    enabled: bool,
    pid: Option<i32>,
    /// The process that holds the control group of the service.
    group: Option<i32>,
    /// The names of the units that `systemd-run` started, and that still run.
    units: BTreeSet<String>,
    /// The supervisor thread of the last start. An older one ends itself.
    turn: u32,
    ends: Vec<i32>,
    start: Vec<String>,
}

/// The background service of the program.
#[derive(Clone)]
pub struct Service {
    state: Arc<Mutex<State>>,
    pub(super) unit: PathBuf,
    socket: PathBuf,
    log: PathBuf,
    /// It holds a file for each scope that `systemd-run` started.
    scopes: PathBuf,
    home: PathBuf,
    env: BTreeMap<String, String>,
}

impl Service {
    pub(super) fn new(
        unit: PathBuf,
        socket: PathBuf,
        log: PathBuf,
        scopes: PathBuf,
        home: PathBuf,
        env: BTreeMap<String, String>,
    ) -> Self {
        Self {
            state: Arc::default(),
            unit,
            socket,
            log,
            scopes,
            home,
            env,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The command of the unit.
    fn command(&self) -> Option<Vec<String>> {
        let unit = fs::read_to_string(&self.unit).ok()?;
        let line = unit
            .lines()
            .find_map(|line| line.strip_prefix("ExecStart="))?;
        let words: Vec<String> = line
            .trim_start_matches(['-', '@', ':', '+', '!'])
            .replace("%h", &self.home.to_string_lossy())
            .split_whitespace()
            .map(|word| word.trim_matches('"').to_owned())
            .collect();
        (!words.is_empty()).then_some(words)
    }

    /// The `KillMode` of the unit of the service, where it has one.
    fn kill_mode(&self) -> Option<String> {
        let unit = fs::read_to_string(&self.unit).ok()?;
        let mut lines = unit.lines();
        let mode = lines.find_map(|line| line.strip_prefix("KillMode="))?;
        Some(mode.trim().to_owned())
    }

    /// The words that run a program as the main one of a unit.
    fn in_a_control_group(&self, words: &[String], kill_mode: Option<&str>) -> Vec<String> {
        let before = [
            super::world::fake_program().to_string_lossy().into_owned(),
            "unit".to_owned(),
            self.scopes.to_string_lossy().into_owned(),
            kill_mode.unwrap_or("control-group").to_owned(),
        ];
        [&before, words].concat()
    }

    /// The processes below the one that holds a control group, without each scope.
    fn members(&self, group: i32) -> Vec<i32> {
        let all = family(group);
        let mut spared: Vec<i32> = vec![];
        let mut members = vec![];
        for process in all.iter().filter(|process| process.pid != group) {
            if spared.contains(&process.parent)
                || self.scopes.join(process.pid.to_string()).exists()
            {
                spared.push(process.pid);
            } else {
                members.push(process.pid);
            }
        }
        members
    }

    /// `systemd-run --user <program>`: a service of its own, as a child of
    /// systemd and not of the caller.
    pub(super) fn run_a_unit(&self, unit: &Unit) -> Answer {
        let mut state = self.state();
        if let Some(name) = &unit.name
            && !state.units.insert(name.clone())
        {
            return failure(&format!("Unit {name} was already loaded."));
        }
        let mut words = state.start.clone();
        drop(state);
        words.extend_from_slice(&unit.argv);
        let words = self.in_a_control_group(&words, unit.kill_mode.as_deref());
        let mut command = Command::new(&words[0]);
        command
            .args(&words[1..])
            .current_dir(unit.dir.as_ref().unwrap_or(&self.home))
            .env_clear()
            .envs(&self.env)
            .envs(&unit.env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(caller) = unit.streams_of {
            let open = |number: u8, write: bool| {
                let path = format!("/proc/{caller}/fd/{number}");
                let file = fs::OpenOptions::new().read(!write).write(write).open(path);
                file.map_or_else(|_| Stdio::null(), Stdio::from)
            };
            command
                .stdin(open(0, false))
                .stdout(open(1, true))
                .stderr(open(2, true));
        }
        let child = command.spawn();
        // It holds copies of the streams, and the caller waits for their end.
        drop(command);
        let service = self.clone();
        let name = unit.name.clone();
        let wait = move |mut child: Child| {
            let status = child.wait();
            if let Some(name) = name {
                service.state().units.remove(&name);
            }
            status.ok().and_then(|status| status.code()).unwrap_or(1)
        };
        match child {
            Err(error) => failure(&error.to_string()),
            Ok(child) if unit.wait => Answer {
                code: wait(child),
                ..Answer::default()
            },
            Ok(child) => {
                thread::spawn(move || wait(child));
                Answer::default()
            }
        }
    }

    /// Start the unit, and go on when its process runs.
    pub(super) fn start(&self) -> Result<(), String> {
        let Some(command) = self.command() else {
            return Err(format!("Unit {UNIT} not found."));
        };
        let mut state = self.state();
        if state.wanted {
            return Ok(());
        }
        state.wanted = true;
        state.turn += 1;
        state.ends.clear();
        let turn = state.turn;
        let mut words = state.start.clone();
        drop(state);
        words.extend(command);
        let words = self.in_a_control_group(&words, self.kill_mode().as_deref());
        let service = self.clone();
        thread::spawn(move || service.supervise(turn, &words));
        Ok(())
    }

    fn supervise(&self, turn: u32, words: &[String]) {
        loop {
            let child = {
                let mut state = self.state();
                if !state.wanted || state.turn != turn {
                    return;
                }
                // Only a wanted service writes, because the folder can go away.
                let log = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.log);
                let (out, err) = log.and_then(|log| Ok((log.try_clone()?, log))).map_or_else(
                    |_| (Stdio::null(), Stdio::null()),
                    |(out, err)| (out.into(), err.into()),
                );
                let child = Command::new(&words[0])
                    .args(&words[1..])
                    .current_dir(&self.home)
                    .env_clear()
                    .envs(&self.env)
                    .stdin(Stdio::null())
                    .stdout(out)
                    .stderr(err)
                    .spawn();
                state.group = child
                    .as_ref()
                    .ok()
                    .and_then(|child| i32::try_from(child.id()).ok());
                state.pid = state.group.and_then(main_process);
                child
            };
            let code = child
                .and_then(|mut child| child.wait())
                .map_or(127, |status| {
                    status
                        .code()
                        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
                });
            // A child that the service was about to start holds a copy of the
            // socket until its own program runs. That copy still takes
            // connections, and nobody answers them. The end of the service comes
            // after it, so that no caller meets the old socket.
            let _ = look_until(SOON, || (!self.takes_connections()).then_some(()));
            let mut state = self.state();
            state.pid = None;
            state.group = None;
            state.ends.push(code);
            drop(state);
            thread::sleep(RESTART_AFTER);
        }
    }

    fn takes_connections(&self) -> bool {
        UnixStream::connect(&self.socket).is_ok()
    }

    /// Wait until the service answers on the socket of the user.
    #[track_caller]
    pub fn wait_until_ready(&self) {
        let ready = look_until(SOON, || {
            if self.takes_connections() {
                return Some(true);
            }
            (self.state().ends.len() >= 3).then_some(false)
        });
        assert!(
            ready == Some(true),
            "`agents-army service run` opened no socket {}. It ended with these codes: {:?}. \
             Its output:\n{}",
            self.socket.display(),
            self.state().ends,
            fs::read_to_string(&self.log).unwrap_or_default()
        );
    }

    /// The process of the service.
    #[must_use]
    pub fn pid(&self) -> Option<i32> {
        self.state().pid
    }

    /// The service can open only one more file at a time. A call takes it, so the
    /// service has none left to look at a process. This gives the process of the
    /// service.
    #[must_use]
    pub fn opens_one_more_file(&self) -> i32 {
        let pid = wait_for("process of the service", || self.pid());
        // A file that is open for a moment hides a free number, so the lowest number
        // of many looks counts.
        let start = Instant::now();
        let mut free = u64::MAX;
        while start.elapsed() < Duration::from_millis(300) {
            let open: BTreeSet<u64> = fs::read_dir(format!("/proc/{pid}/fd"))
                .unwrap()
                .filter_map(|file| file.unwrap().file_name().to_str()?.parse().ok())
                .collect();
            let mut numbers = 0..=u64::try_from(open.len()).unwrap();
            free = free.min(numbers.find(|number| !open.contains(number)).unwrap());
        }
        set_limit(pid, Resource::Nofile, Some(free + 1));
        pid
    }

    /// The service `pid` still runs, and can open its usual number of files again.
    #[track_caller]
    pub fn opens_each_file(&self, pid: i32) {
        assert_eq!(self.pid(), Some(pid), "another service runs");
        set_limit(pid, Resource::Nofile, None);
    }

    /// From now on, each write of the service into a file fails, as on a full disk.
    /// The unit has to ignore the signal of this limit. Gives the process.
    #[track_caller]
    #[must_use]
    pub fn fills_the_disk(&self) -> i32 {
        let pid = wait_for("process of the service", || self.pid());
        set_limit(pid, Resource::Fsize, Some(0));
        pid
    }

    /// The service `pid` still runs, and can write into its files again.
    #[track_caller]
    pub fn frees_the_disk(&self, pid: i32) {
        assert_eq!(self.pid(), Some(pid), "another service runs");
        set_limit(pid, Resource::Fsize, None);
    }

    /// Kill the service, as a crash does. The supervisor starts it again.
    pub fn crash(&self) {
        let pid = wait_for("process of the service", || self.pid());
        signal(pid, Signal::KILL);
        wait_for(
            "end of the killed service and of each copy of its socket",
            || (self.pid() != Some(pid)).then_some(()),
        );
    }

    /// Stop the unit.
    pub fn stop(&self) {
        self.state().wanted = false;
        let group = self.state().group;
        if let Some(pid) = self.pid() {
            if self.kill_mode().is_none_or(|mode| mode == "control-group") {
                for pid in group.into_iter().flat_map(|group| self.members(group)) {
                    signal(pid, Signal::TERM);
                }
            }
            signal(pid, Signal::TERM);
            if look_until(SOON, || self.pid().is_none().then_some(())).is_none() {
                signal(pid, Signal::KILL);
            }
        }
        wait_for("end of the service and of each copy of its socket", || {
            self.pid().is_none().then_some(())
        });
    }

    /// The host goes down: no start again, and no time to end.
    pub(super) fn cut_off(&self) {
        self.state().wanted = false;
    }

    pub(super) fn set_start(&self, start: Vec<String>) {
        self.state().start = start;
    }

    pub(super) fn set_enabled(&self, enabled: bool) {
        self.state().enabled = enabled;
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.state().enabled
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        self.pid().is_some()
    }

    /// `systemctl --user <verb> [agents-army.service]`.
    pub(super) fn systemctl(&self, argv: &[String]) -> Answer {
        let words: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        let now = words.contains(&"--now");
        let mut plain = words.iter().filter(|word| !word.starts_with('-'));
        let verb = plain.next();
        // Only the unit of the service is known, so no verb hits it by mistake.
        let acts = matches!(verb, Some(&("start" | "stop" | "restart" | "is-active")));
        if let Some(other) = plain.next().filter(|_| acts)
            && other.trim_end_matches(".service") != UNIT.trim_end_matches(".service")
        {
            return Answer {
                code: 5,
                stderr: format!("Unit {other} not loaded.\n"),
                ..Answer::default()
            };
        }
        let result = match verb.copied() {
            Some("start") => self.start(),
            Some("stop") => {
                self.stop();
                Ok(())
            }
            Some("restart" | "try-restart" | "reload-or-restart") => {
                self.stop();
                self.start()
            }
            Some("enable") => {
                if self.unit.exists() {
                    self.set_enabled(true);
                    if now { self.start() } else { Ok(()) }
                } else {
                    Err(format!("Unit {UNIT} does not exist."))
                }
            }
            Some("disable") => {
                self.set_enabled(false);
                if now {
                    self.stop();
                }
                Ok(())
            }
            Some("daemon-reload" | "reset-failed" | "import-environment") => Ok(()),
            Some("show-environment") => {
                let lines = self
                    .env
                    .iter()
                    .map(|(name, value)| format!("{name}={value}\n"));
                return Answer {
                    stdout: lines.collect(),
                    ..Answer::default()
                };
            }
            Some("is-active") => return say(self.is_active(), "active", "inactive", 3),
            Some("is-enabled") => return say(self.is_enabled(), "enabled", "disabled", 1),
            Some("status") => {
                return say(
                    self.is_active(),
                    "Active: active (running)",
                    "Active: inactive (dead)",
                    3,
                );
            }
            Some("show") => return self.show(&words),
            Some("cat") if self.unit.exists() => {
                return Answer {
                    stdout: fs::read_to_string(&self.unit).unwrap_or_default(),
                    ..Answer::default()
                };
            }
            verb => Err(format!("Unknown command verb {verb:?}.")),
        };
        match result {
            Ok(()) => Answer::default(),
            Err(error) => Answer {
                code: 5,
                stderr: format!("{error}\n"),
                ..Answer::default()
            },
        }
    }

    fn show(&self, words: &[&str]) -> Answer {
        let known = self.unit.exists();
        let active = self.is_active();
        let all = [
            ("Id", UNIT.to_owned()),
            (
                "LoadState",
                if known { "loaded" } else { "not-found" }.to_owned(),
            ),
            (
                "ActiveState",
                if active { "active" } else { "inactive" }.to_owned(),
            ),
            (
                "SubState",
                if active { "running" } else { "dead" }.to_owned(),
            ),
            (
                "UnitFileState",
                if self.is_enabled() {
                    "enabled"
                } else {
                    "disabled"
                }
                .to_owned(),
            ),
            ("MainPID", self.pid().unwrap_or(0).to_string()),
            ("FragmentPath", self.unit.display().to_string()),
        ];
        let mut wanted: Vec<&str> = Vec::new();
        for (place, word) in words.iter().enumerate() {
            let names = match *word {
                "-p" | "--property" => words.get(place + 1).copied(),
                word => word
                    .strip_prefix("--property=")
                    .or_else(|| word.strip_prefix("-p")),
            };
            wanted.extend(names.into_iter().flat_map(|names| names.split(',')));
        }
        let only_the_value = words.contains(&"--value");
        let lines: Vec<String> = all
            .iter()
            .filter(|(name, _)| wanted.is_empty() || wanted.contains(name))
            .map(|(name, value)| {
                if only_the_value {
                    value.clone()
                } else {
                    format!("{name}={value}")
                }
            })
            .collect();
        Answer {
            stdout: lines.join("\n") + "\n",
            ..Answer::default()
        }
    }
}

/// The first child of the process that holds a control group. It is the main
/// process of the unit.
fn main_process(group: i32) -> Option<i32> {
    look_until(SOON, || {
        if !is_running(group) {
            return Some(None);
        }
        let mut all = processes().into_iter();
        let main = all.find(|process| process.parent == group)?;
        Some(Some(main.pid))
    })
    .flatten()
}

fn say(yes: bool, one: &str, other: &str, code: i32) -> Answer {
    Answer {
        code: if yes { 0 } else { code },
        stdout: format!("{}\n", if yes { one } else { other }),
        ..Answer::default()
    }
}

/// Set a limit of a process of the test. With no number, it is the highest one.
#[track_caller]
fn set_limit(pid: i32, resource: Resource, number: Option<u64>) {
    let pid = Pid::from_raw(pid).unwrap();
    let maximum = getrlimit(resource).maximum;
    let current = number.or(maximum);
    prlimit(Some(pid), resource, Rlimit { current, maximum }).unwrap();
}
