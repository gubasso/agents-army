//! The running processes of this user, as `/proc` shows them.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::param::clock_ticks_per_second;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use rustix::time::{ClockId, clock_gettime};

use crate::domain::process::ProcessId;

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

/// Each process of this user that has a command line, by its id.
#[derive(Clone, Debug, Default)]
pub struct Processes(BTreeMap<u32, Process>);

impl Processes {
    pub fn look() -> Self {
        let user = rustix::process::getuid().as_raw();
        let mut all = BTreeMap::new();
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let pid = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok());
            let is_own = || entry.metadata().is_ok_and(|data| data.uid() == user);
            // A process can end during the look.
            if let Some(process) = pid.filter(|_| is_own()).and_then(read) {
                all.insert(process.pid, process);
            }
        }
        Self(all)
    }

    #[cfg(test)]
    pub fn of(all: impl IntoIterator<Item = Process>) -> Self {
        Self(all.into_iter().map(|one| (one.pid, one)).collect())
    }

    pub fn all(&self) -> impl Iterator<Item = &Process> {
        self.0.values()
    }

    pub fn get(&self, pid: u32) -> Option<&Process> {
        self.0.get(&pid)
    }

    /// The processes above one, from its parent to the outermost one.
    pub fn above(&self, pid: u32) -> Vec<&Process> {
        let mut found: Vec<&Process> = Vec::new();
        let mut next = self.get(pid);
        while let Some(process) = next.and_then(|process| self.get(process.parent)) {
            // An id can come back during the look, and must make no circle.
            if found.iter().any(|one| one.pid == process.pid) {
                break;
            }
            found.push(process);
            next = Some(process);
        }
        found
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

/// Ask a process to end.
pub fn end(id: ProcessId) {
    send(id, Signal::TERM);
}

/// End a process at once.
pub fn kill(id: ProcessId) {
    send(id, Signal::KILL);
}

fn send(id: ProcessId, signal: Signal) {
    if let Some(process) = EndOf::process(id) {
        // It can end before the signal arrives.
        let _ = pidfd_send_signal(&process.0, signal);
    }
}

/// Whether a process still runs.
pub fn runs(id: ProcessId) -> bool {
    read(id.pid).is_some_and(|process| process.id() == id)
}

/// A process that runs, and each one above it. The list is empty after its end.
pub fn line_of(id: ProcessId) -> Vec<ProcessId> {
    if !runs(id) {
        return Vec::new();
    }
    let above = above(id.pid).into_iter().map(|process| process.id());
    std::iter::once(id).chain(above).collect()
}

/// The processes above one, from its parent to the outermost one, with no look at
/// each other process.
pub fn above(pid: u32) -> Vec<Process> {
    let mut found: Vec<Process> = Vec::new();
    let mut next = read(pid);
    while let Some(process) = next.and_then(|process| read(process.parent)) {
        // An id can come back during the look, and must make no circle.
        if found.iter().any(|one| one.pid == process.pid) {
            break;
        }
        found.push(process.clone());
        next = Some(process);
    }
    found
}

/// One process that runs.
pub fn read(pid: u32) -> Option<Process> {
    let command = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let command = command.strip_suffix(b"\0").unwrap_or(&command);
    if command.is_empty() {
        return None;
    }
    let words = command.split(|byte| *byte == 0);
    let command = words.map(|word| String::from_utf8_lossy(word).into_owned());
    let (parent, started) = parent_and_start(&fs::read(format!("/proc/{pid}/stat")).ok()?)?;
    Some(Process {
        pid,
        parent,
        started,
        command: command.collect(),
    })
}

/// The fields 4 and 22. The second field is a name in parentheses, which can
/// hold each character.
fn parent_and_start(stat: &[u8]) -> Option<(u32, u64)> {
    let end = stat.iter().rposition(|byte| *byte == b')')?;
    let fields = std::str::from_utf8(&stat[end + 1..]).ok()?;
    let mut fields = fields.split_ascii_whitespace();
    let parent = fields.nth(1)?.parse().ok()?;
    Some((parent, fields.nth(17)?.parse().ok()?))
}

/// Whether a process still runs. One that ended has no command line.
pub fn is_running(pid: u32) -> bool {
    read(pid).is_some()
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
/// environment of each other one can hold a secret.
pub fn variable(pid: u32, name: &str) -> Option<String> {
    let all = fs::read(format!("/proc/{pid}/environ")).ok()?;
    let mut all = all.split(|byte| *byte == 0);
    let value = all.find_map(|one| one.strip_prefix(name.as_bytes())?.strip_prefix(b"="));
    value.map(|value| String::from_utf8_lossy(value).into_owned())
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

/// Whether a process runs the program of this one.
pub fn runs_this_program(id: ProcessId) -> bool {
    let program = |of: &str| fs::metadata(format!("/proc/{of}/exe")).ok();
    let own = program("self").map(|file| (file.dev(), file.ino()));
    let other = program(&id.pid.to_string()).map(|file| (file.dev(), file.ino()));
    other.is_some() && own == other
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

/// The outermost process above this one whose variable names this path. After the end
/// of its agent, a command can have none.
pub fn outermost_with(name: &str, path: &Path) -> Option<ProcessId> {
    let above = above(std::process::id());
    let own = above.iter().rfind(|process| {
        variable(process.pid, name).is_some_and(|value| Path::new(&value) == path)
    });
    own.map(Process::id)
}

/// The end of a process, which a program can wait for with no processor time.
pub struct EndOf(OwnedFd);

impl EndOf {
    /// `None` where the process ended before.
    pub fn process(id: ProcessId) -> Option<Self> {
        let pid = Pid::from_raw(i32::try_from(id.pid).ok()?)?;
        let end = pidfd_open(pid, PidfdFlags::empty()).ok()?;
        // Another process can have the number of one that ended.
        runs(id).then_some(Self(end))
    }

    pub fn comes_within(&self, time: Duration) -> bool {
        let time = Timespec {
            tv_sec: i64::try_from(time.as_secs()).unwrap_or(i64::MAX),
            tv_nsec: time.subsec_nanos().into(),
        };
        self.is_first(None, Some(&time))
    }

    /// Wait until the process ends or the other side can be read.
    pub fn comes_before(&self, other: &impl AsFd) -> bool {
        self.is_first(Some(other.as_fd()), None)
    }

    fn is_first(&self, other: Option<BorrowedFd<'_>>, time: Option<&Timespec>) -> bool {
        let own = PollFd::new(&self.0, PollFlags::IN);
        let other = other.map(|other| PollFd::from_borrowed_fd(other, PollFlags::IN));
        let mut all: Vec<PollFd<'_>> = std::iter::once(own).chain(other).collect();
        while poll(&mut all, time) == Err(Errno::INTR) {}
        !all[0].revents().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_process_can_hold_each_character() {
        let stat = b"12 (a) 1 (b) S 7 12 12 0 -1 4194304 1 2 3 4 5 6 7 8 20 0 1 0 987 1 1";
        assert_eq!(parent_and_start(stat), Some((7, 987)));
        assert_eq!(parent_and_start(b"12 (a) S"), None);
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
            let value = variable(child.id(), "OF_THE_TEST");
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
        assert_eq!(processes.above(child.id())[0].pid, own);
        assert_eq!(folder(own), std::env::current_dir().ok());
        assert_eq!(value.as_deref(), Some("a value"));
    }
}
