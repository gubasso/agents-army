//! The running processes of this user, as `/proc` shows them.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::Errno;
use rustix::param::clock_ticks_per_second;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use rustix::time::{ClockId, clock_gettime};
use tokio::sync::oneshot;
use tokio::time::sleep;

use crate::domain::process::ProcessId;

/// The folder with an entry for each process.
const PROC: &str = "/proc";

/// The time of a new file and the one of a process come from clocks with steps of up to
/// ten milliseconds.
const UNSURE: Duration = Duration::from_millis(20);

/// One process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// When it started, in ticks after the start of the computer.
    pub started: u64,
    /// It is empty where nobody can read it, and for a moment while the process becomes
    /// another program.
    pub command: Vec<String>,
}

impl Process {
    pub const fn id(&self) -> ProcessId {
        ProcessId {
            pid: self.pid,
            started: self.started,
        }
    }
}

/// The id that the kernel gives to this start of the computer.
pub fn id_of_the_boot() -> Option<String> {
    let id = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(id.trim().to_owned())
}

/// What a look at one process gives.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Look {
    Runs(Process),
    /// The system does not know it any more, or only its entry is left.
    Ended,
    /// The look failed for this cause, so the process counts as alive.
    Unclear(String),
}

/// The running processes of this user, by their ids.
#[derive(Clone, Debug, Default)]
pub struct Processes {
    all: BTreeMap<u32, Process>,
    /// Each one whose look failed, with the cause. It is missing above.
    unclear: BTreeMap<u32, String>,
    /// Whether the list itself has a part that nobody could read.
    is_cut: bool,
}

impl Processes {
    pub fn look() -> Self {
        Self::look_in(Path::new(PROC))
    }

    fn look_in(proc: &Path) -> Self {
        let mut found = Self::default();
        let entries = fs::read_dir(proc);
        found.is_cut = entries.is_err();
        for entry in entries.into_iter().flatten() {
            let Ok(entry) = entry else {
                found.is_cut = true;
                continue;
            };
            let name = entry.file_name();
            let Some(pid) = name.to_str().and_then(|name| name.parse().ok()) else {
                continue;
            };
            // A process can end during the look.
            if is_of_another_user(&entry.path()) {
                continue;
            }
            match look_at(proc, pid) {
                Look::Runs(process) => {
                    found.all.insert(pid, process);
                }
                Look::Ended => {}
                Look::Unclear(cause) => {
                    found.unclear.insert(pid, cause);
                }
            }
        }
        found
    }

    #[cfg(test)]
    pub fn of(all: impl IntoIterator<Item = Process>) -> Self {
        Self {
            all: all.into_iter().map(|one| (one.pid, one)).collect(),
            ..Self::default()
        }
    }

    /// The same look, where the one at this process failed.
    #[cfg(test)]
    pub fn with_a_gap(mut self, pid: u32) -> Self {
        self.all.remove(&pid);
        self.unclear.insert(pid, "too many open files".to_owned());
        self
    }

    /// Whether the look at a process failed, so that it is missing here.
    pub fn has_a_gap(&self) -> bool {
        self.is_cut || !self.unclear.is_empty()
    }

    /// Whether a process still runs. One that this look did not find gets a look of its
    /// own.
    pub fn has(&self, id: ProcessId) -> bool {
        self.unclear.contains_key(&id.pid)
            || self
                .get(id.pid)
                .map_or_else(|| runs(id), |process| process.id() == id)
    }

    pub fn all(&self) -> impl Iterator<Item = &Process> {
        self.all.values()
    }

    pub fn get(&self, pid: u32) -> Option<&Process> {
        self.all.get(&pid)
    }

    /// The processes above one, from its parent to the outermost one.
    pub fn above(&self, pid: u32) -> Line {
        line_above(pid, |pid| {
            if let Some(cause) = self.unclear.get(&pid) {
                return Look::Unclear(cause.clone());
            }
            self.get(pid)
                .map_or_else(|| look_above(pid), |one| Look::Runs(one.clone()))
        })
    }

    /// A process and each one below it, the outer ones first.
    pub fn below(&self, pid: u32) -> Vec<&Process> {
        let mut found: Vec<&Process> = self.get(pid).into_iter().collect();
        let mut next = 0;
        while let Some(parent) = found.get(next).map(|process| process.pid) {
            let children = self.all().filter(|one| one.parent == parent);
            // An id can come back during the look, and must make no circle.
            let new: Vec<&Process> = children
                .filter(|child| found.iter().all(|one| one.pid != child.pid))
                .collect();
            found.extend(new);
            next += 1;
        }
        found
    }
}

/// Ask a process to end. An error tells that it possibly still runs.
pub fn end(id: ProcessId) -> io::Result<()> {
    send(id, Signal::TERM)
}

/// End a process at once. An error tells that it possibly still runs.
pub fn kill(id: ProcessId) -> io::Result<()> {
    send(id, Signal::KILL)
}

fn send(id: ProcessId, signal: Signal) -> io::Result<()> {
    let process = match open(id) {
        Err(Errno::SRCH) => return Ok(()),
        process => process?,
    };
    // The signal goes to the opened process, also where another one gets the number now.
    match look_at(Path::new(PROC), id.pid) {
        Look::Runs(now) if now.id() == id => {}
        Look::Runs(_) | Look::Ended => return Ok(()),
        Look::Unclear(cause) => return Err(io::Error::other(cause)),
    }
    match pidfd_send_signal(&process, signal) {
        // It can end before the signal arrives.
        Err(Errno::SRCH) => Ok(()),
        sent => Ok(sent?),
    }
}

fn open(id: ProcessId) -> Result<OwnedFd, Errno> {
    let pid = i32::try_from(id.pid).ok().and_then(Pid::from_raw);
    pidfd_open(pid.ok_or(Errno::SRCH)?, PidfdFlags::empty())
}

/// Whether a process still runs. After a failed look, it does.
pub fn runs(id: ProcessId) -> bool {
    runs_in(Path::new(PROC), id)
}

fn runs_in(proc: &Path, id: ProcessId) -> bool {
    match look_at(proc, id.pid) {
        Look::Runs(process) => process.id() == id,
        Look::Ended => false,
        Look::Unclear(_) => true,
    }
}

/// A process that runs, and each one above it. The list is empty after its end, and where
/// nobody can tell the whole line.
pub fn line_of(id: ProcessId) -> Vec<ProcessId> {
    let above = above(id.pid);
    if above.cut.is_some() || !runs(id) {
        return Vec::new();
    }
    std::iter::once(id).chain(above.ids()).collect()
}

/// The processes above one, from the inner ones to the outer ones.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub all: Vec<Process>,
    /// Why the look at the next one failed. Nobody can tell then what stands above.
    pub cut: Option<String>,
}

impl Line {
    pub fn ids(&self) -> Vec<ProcessId> {
        self.all.iter().map(Process::id).collect()
    }
}

/// The processes above one, from its parent to the outermost one, with no look at
/// each other process.
pub fn above(pid: u32) -> Line {
    line_above(pid, look_above)
}

fn line_above(pid: u32, look: impl Fn(u32) -> Look) -> Line {
    let mut line = Line::default();
    let mut next = look(pid);
    loop {
        let parent = match next {
            Look::Runs(process) => look(process.parent),
            other => other,
        };
        match &parent {
            // An id can come back during the look, and must make no circle.
            Look::Runs(own) if line.all.iter().all(|one| one.pid != own.pid) => {
                line.all.push(own.clone());
            }
            Look::Runs(_) | Look::Ended => return line,
            Look::Unclear(cause) => {
                line.cut = Some(cause.clone());
                return line;
            }
        }
        next = parent;
    }
}

/// A look at a process above another one. The system can hide a process of another user,
/// and no agent of this user is one.
fn look_above(pid: u32) -> Look {
    let proc = Path::new(PROC);
    match look_at(proc, pid) {
        Look::Unclear(_) if is_of_another_user(&proc.join(pid.to_string())) => Look::Ended,
        found => found,
    }
}

fn is_of_another_user(entry: &Path) -> bool {
    let user = rustix::process::getuid().as_raw();
    fs::metadata(entry).is_ok_and(|data| data.uid() != user)
}

/// Whether no process has this number now.
pub fn has_ended(pid: u32) -> bool {
    look_at(Path::new(PROC), pid) == Look::Ended
}

/// One process that runs, where the look at it does not fail.
pub fn read(pid: u32) -> Option<Process> {
    match look_at(Path::new(PROC), pid) {
        Look::Runs(process) => Some(process),
        Look::Ended | Look::Unclear(_) => None,
    }
}

fn look_at(proc: &Path, pid: u32) -> Look {
    let own = proc.join(pid.to_string());
    let stat = match fs::read(own.join("stat")) {
        Ok(stat) => stat,
        Err(error) => {
            // Without `/proc` itself, no process has an entry.
            return if is_unknown(&error) && proc.join("self").exists() {
                Look::Ended
            } else {
                Look::Unclear(error.to_string())
            };
        }
    };
    let Some(stat) = Stat::of(&stat) else {
        return Look::Unclear("its entry in `/proc` has another form".to_owned());
    };
    if stat.has_ended {
        return Look::Ended;
    }
    let command = fs::read(own.join("cmdline")).unwrap_or_default();
    let command = command.strip_suffix(b"\0").unwrap_or(&command);
    let words = command.split(|byte| *byte == 0);
    let words = words.map(|word| String::from_utf8_lossy(word).into_owned());
    Look::Runs(Process {
        pid,
        parent: stat.parent,
        started: stat.started,
        command: if command.is_empty() {
            Vec::new()
        } else {
            words.collect()
        },
    })
}

/// What the file `stat` of a process tells.
#[derive(Debug, PartialEq, Eq)]
struct Stat {
    parent: u32,
    started: u64,
    /// Whether only its entry is left, which its parent did not take yet.
    has_ended: bool,
}

impl Stat {
    /// The fields 3, 4, 20, and 22. The second field is a name in parentheses, which can
    /// hold each character.
    fn of(stat: &[u8]) -> Option<Self> {
        let end = stat.iter().rposition(|byte| *byte == b')')?;
        let fields = std::str::from_utf8(&stat[end + 1..]).ok()?;
        let mut fields = fields.split_ascii_whitespace();
        let state = fields.next()?;
        let parent = fields.next()?.parse().ok()?;
        let threads: u32 = fields.nth(15)?.parse().ok()?;
        let started = fields.nth(1)?.parse().ok()?;
        // The first thread can end before the other ones, and the process then runs on.
        let has_ended = matches!(state, "Z" | "X" | "x") && threads <= 1;
        Some(Self {
            parent,
            started,
            has_ended,
        })
    }
}

/// The folder where a process works.
pub fn folder(pid: u32) -> Option<PathBuf> {
    let folder = fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
    // The kernel adds this end to a folder that is gone.
    let gone = folder
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"));
    let gone = gone.filter(|_| !folder.exists()).map(PathBuf::from);
    Some(gone.unwrap_or(folder))
}

/// One variable of the environment that a process started with. The caller asks only
/// about a process that can be the wanted one, by its command or its place, because the
/// environment of each other one can hold a secret. A process that ended has none.
pub fn variable(pid: u32, name: &str) -> io::Result<Option<String>> {
    let all = match fs::read(format!("/proc/{pid}/environ")) {
        Err(error) if is_unknown(&error) => return Ok(None),
        all => all?,
    };
    let mut all = all.split(|byte| *byte == 0);
    let value = all.find_map(|one| one.strip_prefix(name.as_bytes())?.strip_prefix(b"="));
    Ok(value.map(|value| String::from_utf8_lossy(value).into_owned()))
}

/// Whether the system does not know this process.
fn is_unknown(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
        || error.raw_os_error() == Some(Errno::SRCH.raw_os_error())
}

/// When a process started. A file that the process made has no earlier time, so the result
/// lies up to [`UNSURE`] before the real start.
pub fn start_of(id: ProcessId) -> SystemTime {
    let running = clock_gettime(ClockId::Boottime);
    let seconds = u64::try_from(running.tv_sec).unwrap_or(0);
    let nanoseconds = u32::try_from(running.tv_nsec).unwrap_or(0);
    let boot = SystemTime::now() - Duration::new(seconds, nanoseconds);
    let ticks = clock_ticks_per_second().max(1);
    let after = Duration::from_millis(id.started.saturating_mul(1000) / ticks);
    boot + after.saturating_sub(UNSURE)
}

/// Whether a process runs another program than this one. After a failed look, nobody can
/// tell, and the result is false.
pub fn runs_another_program(id: ProcessId) -> bool {
    let program = |of: &str| fs::metadata(format!("/proc/{of}/exe"));
    let Ok(own) = program("self") else {
        return false;
    };
    let is_another = match program(&id.pid.to_string()) {
        Ok(other) => (own.dev(), own.ino()) != (other.dev(), other.ino()),
        // The system hides the file of some programs, and never the one of this program.
        Err(error) => error.kind() == io::ErrorKind::PermissionDenied,
    };
    is_another && runs(id)
}

/// Whether a process is the service of this program. An update can replace the file of a
/// service that runs, so the name of the file counts.
pub fn is_the_service(process: &Process) -> bool {
    let words = process.command.iter().skip(1);
    let words = words.filter(|word| !word.starts_with('-')).take(2);
    let own = program_name("self");
    words.eq(["service", "run"]) && own.is_some() && own == program_name(&process.pid.to_string())
}

fn program_name(of: &str) -> Option<OsString> {
    let file = fs::read_link(format!("/proc/{of}/exe")).ok()?;
    without_the_end(&file).file_name().map(OsString::from)
}

/// The kernel adds this end to the path of a file that is gone.
fn without_the_end(path: &Path) -> &Path {
    let text = path
        .to_str()
        .and_then(|text| text.strip_suffix(" (deleted)"));
    text.map_or(path, Path::new)
}

/// The end of a process, which a program can wait for with no processor time.
pub struct EndOf {
    id: ProcessId,
    /// It is `None` where the system opens no file for the process. Each wait then looks
    /// again after a pause.
    file: Option<OwnedFd>,
}

/// The pause between two looks at a process with no file.
const AGAIN: Duration = Duration::from_secs(1);

impl EndOf {
    /// `None` where the process ended before.
    pub fn process(id: ProcessId) -> Option<Self> {
        let file = open(id);
        if matches!(file, Err(Errno::SRCH)) {
            return None;
        }
        // Another process can have the number of one that ended.
        runs(id).then(|| Self {
            id,
            file: file.ok(),
        })
    }

    pub fn is_here(&self) -> bool {
        !runs(self.id)
    }

    /// Wait until the process ends. A thread waits for the file, and it can stay until the
    /// end of this program.
    pub async fn comes(&self) {
        let file = self.file.as_ref().and_then(|file| file.try_clone().ok());
        if let Some(file) = file {
            let (ended, end) = oneshot::channel();
            let wait = move || {
                let mut all = [PollFd::new(&file, PollFlags::IN)];
                while poll(&mut all, None) == Err(Errno::INTR) {}
                // Nobody waits any more, or the look below goes on.
                let _ = ended.send(());
            };
            if thread::Builder::new().spawn(wait).is_ok() {
                let _ = end.await;
            }
        }
        while runs(self.id) {
            sleep(AGAIN).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::timeout;

    use super::*;

    #[test]
    fn the_name_of_a_process_can_hold_each_character() {
        let stat = b"12 (a) 1 (b) S 7 12 12 0 -1 4194304 1 2 3 4 5 6 7 8 20 0 1 0 987 1 1";
        let expected = Stat {
            parent: 7,
            started: 987,
            has_ended: false,
        };
        assert_eq!(Stat::of(stat), Some(expected));
        assert_eq!(Stat::of(b"12 (a) S"), None);
    }

    /// The text of `stat` for the process 12 below the process 7.
    fn stat(state: &str, threads: u32, started: u64) -> String {
        format!("12 (a) {state} 7 12 12 0 -1 0 1 2 3 4 5 6 7 8 20 0 {threads} 0 {started} 1 1")
    }

    /// A folder with an entry for the process 12.
    fn proc_with(stat: &str) -> tempfile::TempDir {
        let proc = tempfile::tempdir().unwrap();
        fs::create_dir(proc.path().join("self")).unwrap();
        let own = proc.path().join("12");
        fs::create_dir(&own).unwrap();
        fs::write(own.join("stat"), stat).unwrap();
        fs::write(own.join("cmdline"), b"robin\0--new\0").unwrap();
        proc
    }

    const OWN: ProcessId = ProcessId {
        pid: 12,
        started: 987,
    };

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn only_a_process_that_the_system_lost_or_replaced_ended() {
        for (state, threads, started, runs) in [
            ("S", 1, 987, true),
            ("R", 1, 987, true),
            ("D", 1, 987, true),
            ("T", 1, 987, true),
            // Only the entry is left.
            ("Z", 1, 987, false),
            ("X", 1, 987, false),
            // Only the first thread ended.
            ("Z", 3, 987, true),
            // Another process has the number.
            ("S", 1, 988, false),
        ] {
            let proc = proc_with(&stat(state, threads, started));
            let what = format!("{state} {threads} {started}");
            assert_eq!(runs_in(proc.path(), OWN), runs, "{what}");
        }
        let proc = proc_with("");
        fs::remove_dir_all(proc.path().join("12")).unwrap();
        assert!(!runs_in(proc.path(), OWN));
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn a_process_runs_where_the_look_at_it_fails() {
        // A text of another form.
        assert!(runs_in(proc_with("12 (a) S").path(), OWN));
        // A file that nobody can read.
        let proc = proc_with("");
        let file = proc.path().join("12/stat");
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(runs_in(proc.path(), OWN));
        let found = Processes::look_in(proc.path());
        assert!(found.has_a_gap() && found.get(12).is_none());
        // No entry at all, also not the one of this program.
        let none = tempfile::tempdir().unwrap();
        assert!(runs_in(none.path(), OWN));
        assert!(runs_in(&none.path().join("none"), OWN));
        assert!(Processes::look_in(&none.path().join("none")).has_a_gap());
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn a_line_says_where_a_failed_look_cut_it() {
        let process = |pid, parent| Process {
            pid,
            parent,
            started: 7,
            command: Vec::new(),
        };
        let all = || Processes::of([process(5, 4), process(4, 3), process(3, 0)]);
        let pids = |line: &Line| line.all.iter().map(|one| one.pid).collect::<Vec<_>>();
        let whole = all().above(5);
        assert_eq!((pids(&whole), whole.cut.is_some()), (vec![4, 3], false));
        let cut = all().with_a_gap(3).above(5);
        assert_eq!((pids(&cut), cut.cut.is_some()), (vec![4], true));
        assert!(all().with_a_gap(5).above(5).cut.is_some());
        // Nobody can tell that this process ended.
        let own = ProcessId { pid: 3, started: 7 };
        assert!(all().with_a_gap(3).has(own));
        // The gap is somewhere else.
        assert!(all().with_a_gap(9).above(5).cut.is_none());
        // Two processes with old ids make no circle.
        let circle = Processes::of([process(5, 4), process(4, 5)]).above(5);
        assert!(circle.cut.is_none());
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn a_process_with_no_readable_command_runs() {
        let proc = proc_with(&stat("S", 1, 987));
        let command = proc.path().join("12/cmdline");
        let has_no_command = || {
            let found = Processes::look_in(proc.path());
            let process = found.get(12).unwrap();
            assert_eq!((process.id(), process.command.len()), (OWN, 0));
            assert!(!found.has_a_gap() && runs_in(proc.path(), OWN));
        };
        // It becomes another program now.
        fs::write(&command, "").unwrap();
        has_no_command();
        // Nobody can read this file.
        fs::remove_file(&command).unwrap();
        fs::create_dir(&command).unwrap();
        has_no_command();
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[tokio::test]
    async fn an_ended_child_runs_no_more_before_its_parent_takes_it() {
        let mut child = std::process::Command::new("sleep")
            .arg("600")
            .spawn()
            .unwrap();
        let id = read(child.id()).unwrap().id();
        let end = EndOf::process(id).unwrap();
        let without_a_file = EndOf { id, file: None };
        for end in [&end, &without_a_file] {
            assert!(!end.is_here());
            assert!(timeout(Duration::ZERO, end.comes()).await.is_err());
        }
        kill(id).unwrap();
        for end in [&end, &without_a_file] {
            timeout(Duration::from_secs(10), end.comes()).await.unwrap();
            assert!(end.is_here());
        }
        // Nobody took the entry of the child yet.
        assert!(!runs(id) && !Processes::look().has(id));
        assert!(kill(id).is_ok());
        child.wait().unwrap();
        assert!(end_is_quiet(id));
    }

    /// Whether a signal to a process that is gone is no failure.
    fn end_is_quiet(id: ProcessId) -> bool {
        super::end(id).is_ok() && EndOf::process(id).is_none()
    }

    #[test]
    fn a_folder_that_is_gone_keeps_its_name() {
        let root = tempfile::tempdir().unwrap();
        for (name, stays) in [("shop", false), ("shop (deleted)", true)] {
            let work = root.path().canonicalize().unwrap().join(name);
            fs::create_dir(&work).unwrap();
            let mut child = std::process::Command::new("sleep")
                .arg("600")
                .current_dir(&work)
                .spawn()
                .unwrap();
            if !stays {
                fs::remove_dir(&work).unwrap();
            }
            let found = folder(child.id());
            child.kill().unwrap();
            child.wait().unwrap();
            assert_eq!(found, Some(work));
        }
    }

    #[test]
    fn a_child_stands_below_its_parent() {
        let own = std::process::id();
        let mut child = std::process::Command::new("sleep")
            .arg("600")
            .env("OF_THE_TEST", "a value")
            .spawn()
            .unwrap();
        // The child shows the variable once it is the program.
        let limit = std::time::Instant::now() + Duration::from_secs(10);
        let value = loop {
            let value = variable(child.id(), "OF_THE_TEST").unwrap();
            if value.is_some() || std::time::Instant::now() > limit {
                break value;
            }
            std::thread::yield_now();
        };
        let processes = Processes::look();
        let below: Vec<u32> = processes.below(own).iter().map(|one| one.pid).collect();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(below[0], own);
        assert!(below.contains(&child.id()));
        assert_eq!(processes.above(child.id()).all[0].pid, own);
        assert_eq!(folder(own), std::env::current_dir().ok());
        assert_eq!(value.as_deref(), Some("a value"));
    }
}
