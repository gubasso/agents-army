//! The processes of the test. Each test sees only its own ones.

use std::fs;
use std::time::Duration;

use rustix::process::{Pid, Signal};

use super::wait::{SOON, look_until};

/// One process that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: i32,
    pub parent: i32,
    pub session: i32,
    pub argv: Vec<String>,
}

/// Every process of the test that still runs.
#[must_use]
pub fn processes() -> Vec<Process> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter_map(process)
        .collect()
}

fn process(pid: i32) -> Option<Process> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name of the program can hold a space, and it ends with the last `)`.
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    if fields.next()? == "Z" {
        return None;
    }
    let parent = fields.next()?.parse().ok()?;
    let session = fields.nth(1)?.parse().ok()?;
    let argv = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let argv = argv
        .split(|byte| *byte == 0)
        .map(|word| String::from_utf8_lossy(word).into_owned())
        .collect::<Vec<_>>();
    let words = argv.len().saturating_sub(1);
    Some(Process {
        pid,
        parent,
        session,
        argv: argv[..words].to_vec(),
    })
}

/// Stop the test outside the namespace of `.config/nextest.toml`. There, the
/// processes that it ends are the ones of the person who runs it.
#[track_caller]
pub(super) fn must_be_isolated() {
    let first = process(1).map_or_default(|process| process.argv);
    assert!(
        first.get(1).is_some_and(|word| word == "first-process"),
        "this test needs processes of its own, so run it with `cargo nextest run`"
    );
}

/// Kill every process of the test but the test itself, and look until each one
/// is gone.
pub(super) fn end_every_process() -> bool {
    must_be_isolated();
    let own = i32::try_from(std::process::id()).unwrap_or_default();
    let end = || {
        let left: Vec<i32> = processes()
            .iter()
            .map(|process| process.pid)
            .filter(|pid| *pid != 1 && *pid != own)
            .collect();
        for pid in &left {
            signal(*pid, Signal::KILL);
        }
        left.is_empty().then_some(())
    };
    look_until(SOON, end).is_some()
}

/// Whether a process that this test started runs its program now, or ended.
/// `before` is the program that becomes it. A process shows the words of its
/// parent until its own ones are there, also when the spawn of it returned, and
/// it can show none for a moment.
pub(super) fn runs_its_program(pid: i32, before: &str) -> bool {
    let test = std::env::args().next();
    process(pid).is_none_or(|process| {
        let first = process.argv.first();
        first.is_some_and(|word| word != before && Some(word) != test.as_ref())
    })
}

/// The signals that a process ignores, one bit for each, from the text of its
/// file `status` below `/proc`.
#[track_caller]
#[must_use]
pub fn ignored_signals(status: &str) -> u64 {
    let mut lines = status.lines();
    let field = lines.find_map(|line| line.strip_prefix("SigIgn:"));
    field
        .and_then(|bits| u64::from_str_radix(bits.trim(), 16).ok())
        .unwrap_or_else(|| panic!("no `SigIgn` in {status}"))
}

#[must_use]
pub fn is_running(pid: i32) -> bool {
    process(pid).is_some()
}

/// A process and every process below it, from the oldest to the newest.
#[must_use]
pub fn family(pid: i32) -> Vec<Process> {
    let mut all = processes();
    all.sort_by_key(|process| process.pid);
    let mut family: Vec<Process> = all.iter().filter(|one| one.pid == pid).cloned().collect();
    let mut next = 0;
    while next < family.len() {
        let parent = family[next].pid;
        family.extend(all.iter().filter(|one| one.parent == parent).cloned());
        next += 1;
    }
    family
}

pub fn signal(pid: i32, signal: Signal) {
    if let Some(pid) = Pid::from_raw(pid) {
        // A process that ended already needs no signal.
        let _ = rustix::process::kill_process(pid, signal);
    }
}

/// What each process of a family does now, one line each, for the text of a
/// failure. A slow program worked, or waited for a processor, for much of the
/// time. A program that hangs did neither.
pub(super) fn state_of_the_family(pid: i32) -> String {
    let line = |process: &Process| {
        let read = |name: &str| {
            fs::read_to_string(format!("/proc/{}/{name}", process.pid)).unwrap_or_default()
        };
        let stat = read("stat");
        let state = stat
            .rsplit_once(')')
            .and_then(|(_, fields)| fields.split_whitespace().next())
            .unwrap_or("gone");
        // Two times in nanoseconds, then a number of turns.
        let times = read("schedstat");
        let mut times = times
            .split_whitespace()
            .map(|time| Duration::from_nanos(time.parse().unwrap_or_default()));
        format!(
            "{} `{}`: state {state}, worked {:?}, waited for a processor {:?}, sleeps in `{}`\n",
            process.pid,
            process.argv.join(" "),
            times.next().unwrap_or_default(),
            times.next().unwrap_or_default(),
            read("wchan"),
        )
    };
    let load = fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let lines: String = family(pid).iter().map(line).collect();
    format!("{lines}load of the computer: {load}")
}
