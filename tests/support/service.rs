//! The supervisor of the service, and the program `systemctl` that controls it.
//!
//! It starts the service again after each end that nobody asked for, as the
//! unit does under systemd.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use rustix::process::Signal;

use super::process::signal;
use super::protocol::Answer;
use super::wait::{SOON, look_until, wait_for};

const UNIT: &str = "agents-army.service";
const RESTART_AFTER: Duration = Duration::from_millis(100);

#[derive(Default)]
struct State {
    wanted: bool,
    enabled: bool,
    pid: Option<i32>,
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
    home: PathBuf,
    env: BTreeMap<String, String>,
}

impl Service {
    pub(super) fn new(
        unit: PathBuf,
        socket: PathBuf,
        log: PathBuf,
        home: PathBuf,
        env: BTreeMap<String, String>,
    ) -> Self {
        Self {
            state: Arc::default(),
            unit,
            socket,
            log,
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
                state.pid = child
                    .as_ref()
                    .ok()
                    .and_then(|child| i32::try_from(child.id()).ok());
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
        if let Some(pid) = self.pid() {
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
        let verb = words.iter().find(|word| !word.starts_with('-'));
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

fn say(yes: bool, one: &str, other: &str, code: i32) -> Answer {
    Answer {
        code: if yes { 0 } else { code },
        stdout: format!("{}\n", if yes { one } else { other }),
        ..Answer::default()
    }
}
