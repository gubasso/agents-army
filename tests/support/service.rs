//! The supervisor of the service, and the program `systemctl` that controls it.
//!
//! It starts the service again after each end that nobody asked for, as the
//! unit does under systemd. While its program is gone, it gives up after some
//! starts. The two units of the update work as the lines of their files say.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use rustix::process::{Pid, Resource, Rlimit, Signal, getrlimit, prlimit};

use super::process::{family, is_running, processes, signal};
use super::protocol::{Answer, Unit};
use super::terminal::failure;
use super::wait::{SOON, look_until, wait_for};

const UNIT: &str = "agents-army.service";
/// The unit that watches the program file.
const WATCH: &str = "agents-army-update.path";
/// The unit that the watch starts after a change.
const UPDATE: &str = "agents-army-update.service";
/// The starts of a program that is gone, before systemd gives up.
const STARTS: usize = 5;
/// The time between two looks at the program file. It stands for a notice of the
/// kernel.
const LOOK_AGAIN: Duration = Duration::from_millis(20);
const RESTART_AFTER: Duration = Duration::from_millis(100);

#[derive(Default)]
struct State {
    wanted: bool,
    /// The units that start with the session of the user.
    enabled: BTreeSet<&'static str>,
    pid: Option<i32>,
    /// The process that holds the control group of the service.
    group: Option<i32>,
    /// The names of the units that `systemd-run` started, and that still run.
    units: BTreeSet<String>,
    /// The supervisor thread of the last start. An older one ends itself.
    turn: u32,
    ends: Vec<i32>,
    start: Vec<String>,
    /// Systemd gave up on the service, and starts it only after a reset.
    failed: bool,
    watching: bool,
    /// The thread of the last watch. An older one ends itself.
    watch_turn: u32,
    /// The codes with which the update ended.
    updates: Vec<i32>,
    /// The units that do not stop, each with the error of `systemctl`.
    stays: BTreeMap<String, String>,
    /// The error of each reset, while systemd refuses it.
    no_reset: Option<String>,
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

    /// The file of a unit, by its name.
    fn file_of(&self, unit: &str) -> PathBuf {
        self.unit.with_file_name(unit)
    }

    /// The value of the first line `<key>=` of a unit.
    fn setting(&self, unit: &str, key: &str) -> Option<String> {
        let unit = fs::read_to_string(self.file_of(unit)).ok()?;
        let mut lines = unit.lines();
        let value = lines.find_map(|line| line.strip_prefix(key)?.strip_prefix('='))?;
        Some(value.trim().to_owned())
    }

    fn names_the_service(&self, unit: &str, key: &str) -> bool {
        let units = self.setting(unit, key).unwrap_or_default();
        units.split_whitespace().any(|one| one == UNIT)
    }

    /// The command of a unit.
    fn command(&self, unit: &str) -> Option<Vec<String>> {
        let line = self.setting(unit, "ExecStart")?;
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
        self.setting(UNIT, "KillMode")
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
        let Some(command) = self.command(UNIT) else {
            return Err(format!("Unit {UNIT} not found."));
        };
        let mut state = self.state();
        if state.wanted {
            return Ok(());
        }
        if state.failed {
            return Err(format!(
                "Job for {UNIT} failed. Start request repeated too quickly."
            ));
        }
        state.wanted = true;
        state.turn += 1;
        state.ends.clear();
        let turn = state.turn;
        let mut words = state.start.clone();
        let watch = state.enabled.contains(WATCH) && !state.watching;
        drop(state);
        let program = PathBuf::from(&command[0]);
        words.extend(command);
        let words = self.in_a_control_group(&words, self.kill_mode().as_deref());
        let service = self.clone();
        thread::spawn(move || service.supervise(turn, &words, &program));
        if watch && self.names_the_service(WATCH, "WantedBy") {
            self.watch()?;
        }
        Ok(())
    }

    /// Start the unit that watches the program file. A new target of a link on its
    /// path is no change.
    fn watch(&self) -> Result<(), String> {
        let Some(path) = self.setting(WATCH, "PathChanged") else {
            return Err(format!("Unit {WATCH} not found."));
        };
        let mut state = self.state();
        state.watching = true;
        state.watch_turn += 1;
        let turn = state.watch_turn;
        drop(state);
        let mut file = fs::canonicalize(&path).ok();
        let mut before = file.as_deref().and_then(version_of);
        let service = self.clone();
        thread::spawn(move || {
            loop {
                thread::sleep(LOOK_AGAIN);
                let state = service.state();
                if !state.watching || state.watch_turn != turn {
                    return;
                }
                drop(state);
                file = file.take().or_else(|| fs::canonicalize(&path).ok());
                let now = file.as_deref().and_then(version_of);
                if now != before {
                    before = now;
                    let code = service.update();
                    service.state().updates.push(code);
                }
            }
        });
        Ok(())
    }

    /// Run the unit of the update, and give the code of its end.
    fn update(&self) -> i32 {
        let argv = self.command(UPDATE).unwrap_or_default();
        if !argv
            .first()
            .is_some_and(|program| Path::new(program).exists())
        {
            return 203;
        }
        let unit = Unit {
            name: Some(UPDATE.to_owned()),
            argv,
            wait: true,
            ..Unit::default()
        };
        self.run_a_unit(&unit).code
    }

    fn supervise(&self, turn: u32, words: &[String], program: &Path) {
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
            if state.turn == turn && !program.exists() && state.ends.len() >= STARTS {
                state.wanted = false;
                state.failed = true;
                drop(state);
                if self.setting(WATCH, "StartLimitIntervalSec").as_deref() != Some("0") {
                    self.state().watching = false;
                }
                return;
            }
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

    /// From now on, `systemctl` cannot stop this unit, and gives this error.
    pub fn does_not_stop(&self, unit: &str, error: &str) {
        let mut state = self.state();
        state.stays.insert(unit.to_owned(), error.to_owned());
    }

    /// From now on, `systemctl reset-failed` fails with this error.
    pub fn refuses_a_reset(&self, error: &str) {
        self.state().no_reset = Some(error.to_owned());
    }

    /// Whether systemd gave up on the service.
    #[must_use]
    pub fn gave_up(&self) -> bool {
        self.state().failed
    }

    /// Whether a unit watches the program file.
    #[must_use]
    pub fn watches_the_program(&self) -> bool {
        self.state().watching
    }

    /// The codes with which each update until now ended.
    #[must_use]
    pub fn updates(&self) -> Vec<i32> {
        self.state().updates.clone()
    }

    /// Stop the unit, and each one that is a part of it.
    pub fn stop(&self) {
        self.state().wanted = false;
        if self.names_the_service(WATCH, "PartOf") {
            self.state().watching = false;
        }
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
        let mut state = self.state();
        state.wanted = false;
        state.watching = false;
    }

    pub(super) fn set_start(&self, start: Vec<String>) {
        self.state().start = start;
    }

    pub(super) fn set_enabled(&self, enabled: bool) {
        self.enable_a(UNIT, enabled);
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.is_enabled_a(UNIT)
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        self.pid().is_some()
    }

    /// `systemctl --user <verb> [<unit>...]`.
    pub(super) fn systemctl(&self, argv: &[String]) -> Answer {
        let words: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        let now = words.contains(&"--now");
        let mut plain = words.iter().filter(|word| !word.starts_with('-'));
        let verb = plain.next();
        let units = match units_of(verb.copied(), plain.copied()) {
            Ok(units) => units,
            Err(error) => return failed(&error),
        };
        let each = |act: &dyn Fn(&'static str) -> Result<(), String>| {
            let results: Vec<_> = units.iter().map(|unit| act(unit)).collect();
            results.into_iter().collect::<Result<(), String>>()
        };
        let result = match verb.copied() {
            Some("start") => each(&|unit| self.start_a(unit)),
            Some("stop") => each(&|unit| self.stop_a(unit)),
            Some("restart" | "try-restart" | "reload-or-restart") => each(&|unit| {
                self.stop_a(unit)?;
                self.start_a(unit)
            }),
            Some("enable") => each(&|unit| {
                if !self.file_of(unit).exists() {
                    return Err(format!("Unit {unit} does not exist."));
                }
                self.enable_a(unit, true);
                if now { self.start_a(unit) } else { Ok(()) }
            }),
            Some("disable") => each(&|unit| {
                self.enable_a(unit, false);
                // Of a unit that is a link, systemd removes the link.
                let file = self.file_of(unit);
                if file.is_symlink() {
                    let _ = fs::remove_file(file);
                }
                if now { self.stop_a(unit) } else { Ok(()) }
            }),
            Some("reset-failed") => {
                let mut state = self.state();
                let error = state.no_reset.clone();
                state.failed &= error.is_some();
                error.map_or(Ok(()), Err)
            }
            Some("daemon-reload" | "import-environment") => Ok(()),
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
            Some("is-active") => {
                let active = units.iter().any(|unit| self.is_active_a(unit));
                return say(active, "active", "inactive", 3);
            }
            Some("is-enabled") => {
                let enabled = units.iter().any(|unit| self.is_enabled_a(unit));
                return say(enabled, "enabled", "disabled", 1);
            }
            Some("is-failed") => {
                let has_failed = units.iter().any(|unit| self.has_failed(unit));
                return say(has_failed, "failed", "inactive", 1);
            }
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
            Err(error) => failed(&error),
        }
    }

    fn start_a(&self, unit: &str) -> Result<(), String> {
        match unit {
            UNIT => self.start(),
            WATCH if self.state().watching => Ok(()),
            WATCH => self.watch(),
            _ => match self.update() {
                0 => Ok(()),
                _ => Err(format!("Job for {unit} failed.")),
            },
        }
    }

    fn stop_a(&self, unit: &str) -> Result<(), String> {
        if let Some(error) = self.state().stays.get(unit) {
            return Err(error.clone());
        }
        match unit {
            UNIT => self.stop(),
            WATCH => self.state().watching = false,
            _ => {}
        }
        Ok(())
    }

    fn enable_a(&self, unit: &'static str, enabled: bool) {
        let mut state = self.state();
        if enabled {
            state.enabled.insert(unit);
        } else {
            state.enabled.remove(unit);
        }
    }

    fn is_active_a(&self, unit: &str) -> bool {
        match unit {
            UNIT => self.is_active(),
            WATCH => self.state().watching,
            _ => self.state().units.contains(unit),
        }
    }

    fn is_enabled_a(&self, unit: &str) -> bool {
        self.state().enabled.contains(unit)
    }

    fn has_failed(&self, unit: &str) -> bool {
        match unit {
            UNIT => self.gave_up(),
            UPDATE => self.state().updates.last().is_some_and(|code| *code != 0),
            _ => false,
        }
    }

    fn show(&self, words: &[&str]) -> Answer {
        let named = |unit: &&str| words.contains(unit);
        let unit = [WATCH, UPDATE].into_iter().find(named).unwrap_or(UNIT);
        let known = self.file_of(unit).exists();
        let active = self.is_active_a(unit);
        let state = match (active, self.has_failed(unit)) {
            (true, _) => ("active", "running"),
            (false, true) => ("failed", "failed"),
            (false, false) => ("inactive", "dead"),
        };
        let pid = self.pid().filter(|_| unit == UNIT).unwrap_or(0);
        let all = [
            ("Id", unit.to_owned()),
            (
                "LoadState",
                if known { "loaded" } else { "not-found" }.to_owned(),
            ),
            ("ActiveState", state.0.to_owned()),
            ("SubState", state.1.to_owned()),
            (
                "UnitFileState",
                if self.is_enabled_a(unit) {
                    "enabled"
                } else {
                    "disabled"
                }
                .to_owned(),
            ),
            ("MainPID", pid.to_string()),
            ("FragmentPath", self.file_of(unit).display().to_string()),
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

/// What tells one version of a file from the next one.
fn version_of(file: &Path) -> Option<(u64, SystemTime, u64)> {
    let data = fs::metadata(file).ok()?;
    Some((data.ino(), data.modified().ok()?, data.len()))
}

/// The units that a call names, and the service where it names none. Only the
/// units of the program are known, so no verb hits another one by mistake.
fn units_of<'a>(
    verb: Option<&str>,
    names: impl Iterator<Item = &'a str>,
) -> Result<Vec<&'static str>, String> {
    let acts = [
        "start",
        "stop",
        "restart",
        "try-restart",
        "reload-or-restart",
        "enable",
        "disable",
        "is-active",
        "is-enabled",
        "is-failed",
    ];
    if !verb.is_some_and(|verb| acts.contains(&verb)) {
        return Ok(vec![UNIT]);
    }
    let mut units = vec![];
    for unit in names {
        let name = unit.rsplit('/').next().unwrap();
        let known = [UNIT, WATCH, UPDATE]
            .into_iter()
            .find(|known| *known == name || known.strip_suffix(".service") == Some(name));
        units.push(known.ok_or_else(|| format!("Unit {unit} not loaded."))?);
    }
    if units.is_empty() {
        units.push(UNIT);
    }
    Ok(units)
}

fn failed(error: &str) -> Answer {
    Answer {
        code: 5,
        stderr: format!("{error}\n"),
        ..Answer::default()
    }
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
