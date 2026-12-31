//! The namespaces of a test: its own processes, another boot id, and a sandbox.

use std::ffi::{CString, OsString};
use std::fs;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use rustix::fs::{Mode, OFlags};
use rustix::mount::{MountFlags, MountPropagationFlags};
use rustix::process::{Pid, Signal, WaitOptions};
use rustix::thread::{CapabilitySet, UnshareFlags};

const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";
/// Its line `btime` is the time of the last start.
const STATISTICS: &str = "/proc/stat";
const STORE: &str = "/nix/store";

/// Enter new namespaces as the same user.
// The safe form of rustix is marked as deprecated because a thread can lose
// its file descriptors with it. These flags touch none.
#[expect(
    deprecated,
    reason = "the other form is unsafe, and the crate forbids that"
)]
fn enter(flags: UnshareFlags) -> io::Result<()> {
    let user = rustix::process::getuid().as_raw();
    let group = rustix::process::getgid().as_raw();
    rustix::thread::unshare(UnshareFlags::NEWUSER | flags)?;
    fs::write("/proc/self/setgroups", "deny")?;
    fs::write("/proc/self/uid_map", format!("{user} {user} 1"))?;
    fs::write("/proc/self/gid_map", format!("{group} {group} 1"))?;
    if flags.contains(UnshareFlags::NEWNS) {
        let private = MountPropagationFlags::PRIVATE | MountPropagationFlags::REC;
        rustix::mount::mount_change("/", private)?;
    }
    Ok(())
}

pub fn end_code(status: ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

/// `isolate <program>...`: run a program with processes of its own. No process
/// of it outlives it, and it sees no process of the host.
pub fn isolate(argv: &[OsString]) -> io::Result<i32> {
    enter(UnshareFlags::NEWPID | UnshareFlags::NEWNS)?;
    // The next program mounts /proc, so it keeps the right to do it.
    let mut sets = rustix::thread::capabilities(None)?;
    sets.inheritable |= CapabilitySet::SYS_ADMIN;
    rustix::thread::set_capabilities(None, sets)?;
    rustix::thread::configure_capability_in_ambient_set(CapabilitySet::SYS_ADMIN, true)?;
    let status = Command::new("/proc/self/exe")
        .arg("first-process")
        .args(argv)
        .env("FAKE_PROGRAM", std::env::current_exe()?)
        .status()?;
    Ok(end_code(status))
}

/// `first-process <program>...`: the process 1 of the namespace. When it ends,
/// the kernel ends every other process there.
pub fn first_process(argv: &[OsString]) -> io::Result<i32> {
    rustix::process::set_parent_process_death_signal(Some(Signal::KILL))?;
    rustix::mount::mount("proc", "/proc", "proc", MountFlags::empty(), None)?;
    rustix::thread::clear_ambient_capability_set()?;
    let child = Command::new(&argv[0]).args(&argv[1..]).spawn()?;
    let child = Pid::from_child(&child);
    loop {
        // It also takes each orphan of the test.
        match rustix::process::wait(WaitOptions::empty()) {
            Ok(Some((pid, status))) if pid == child => {
                return Ok(end_code(ExitStatus::from_raw(status.as_raw())));
            }
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// `after-boot <boot id> <statistics> <program>...`: run a program on a host
/// that started again. The two files stand in the place of the ones of the kernel.
pub fn after_boot(argv: &[OsString]) -> io::Result<i32> {
    enter(UnshareFlags::NEWNS)?;
    rustix::mount::mount_bind(&argv[0], BOOT_ID)?;
    rustix::mount::mount_bind(&argv[1], STATISTICS)?;
    Err(Command::new(&argv[2]).args(&argv[3..]).exec())
}

/// `with-nix <store> <run> <program>...`: run a program on a host where the
/// folder `/nix/store` also holds the packages of the first folder, and where the
/// second folder is `/run`. Nothing can change a package there.
pub fn with_nix(argv: &[OsString]) -> io::Result<i32> {
    enter(UnshareFlags::NEWNS)?;
    let folders = format!("lowerdir={}:{STORE},userxattr", argv[0].display());
    let folders = CString::new(folders)?;
    rustix::mount::mount(
        "overlay",
        STORE,
        "overlay",
        MountFlags::empty(),
        Some(folders.as_c_str()),
    )
    .map_err(|error| io::Error::other(format!("{STORE}: {error}")))?;
    rustix::mount::mount_bind(&argv[1], "/run")?;
    Err(Command::new(&argv[2]).args(&argv[3..]).exec())
}

/// `on-terminal <program>...`: make the pseudo-terminal on stdin the terminal of
/// a program, and become this program. The test opened it, because after its
/// close a path such as `/dev/pts/7` can be the terminal of another test.
pub fn on_terminal(argv: &[OsString]) -> io::Result<i32> {
    rustix::process::setsid()?;
    let terminal = rustix::stdio::stdin();
    rustix::process::ioctl_tiocsctty(terminal)?;
    rustix::stdio::dup2_stdout(terminal)?;
    rustix::stdio::dup2_stderr(terminal)?;
    Err(Command::new(&argv[0]).args(&argv[1..]).exec())
}

/// `own-session <program>...`: become a program that has no terminal, also where
/// its caller has one.
pub fn own_session(argv: &[OsString]) -> io::Result<i32> {
    rustix::process::setsid()?;
    Err(Command::new(&argv[0]).args(&argv[1..]).exec())
}

/// `beside-terminal <path> <program>...`: as [`on_terminal`], but the program
/// keeps its three streams, as in a pipe of a shell. The test holds the terminal
/// open until the program ended.
pub fn beside_terminal(argv: &[OsString]) -> io::Result<i32> {
    rustix::process::setsid()?;
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
    let terminal = rustix::fs::open(&argv[0], flags, Mode::empty())?;
    rustix::process::ioctl_tiocsctty(&terminal)?;
    Err(Command::new(&argv[1]).args(&argv[2..]).exec())
}

/// The sandbox `cage`. It closes each folder of `--close`, except the parts
/// that `--open` and `--write` name, and it closes the network with
/// `--no-network`. With `--own-processes`, the command sees no process from
/// outside.
///
/// It refuses to start when a folder to open does not exist, except the one of
/// `--open-if-there`.
pub fn cage(argv: &[String]) -> io::Result<i32> {
    let split = argv.iter().position(|word| word == "--");
    let Some(split) = split else {
        return Err(io::Error::other("cage: no `--` before the command"));
    };
    let (options, command) = (&argv[1..split], &argv[split + 1..]);
    let mut closed = Vec::new();
    let mut opened = Vec::new();
    let mut flags = UnshareFlags::NEWNS;
    let mut own_processes = false;
    for option in options {
        if let Some(path) = option.strip_prefix("--close=") {
            closed.push(PathBuf::from(path));
        } else if let Some(path) = option.strip_prefix("--open=") {
            opened.push((PathBuf::from(path), false));
        } else if let Some(path) = option.strip_prefix("--open-if-there=") {
            let path = PathBuf::from(path);
            if path.exists() {
                opened.push((path, false));
            }
        } else if let Some(path) = option.strip_prefix("--write=") {
            opened.push((PathBuf::from(path), true));
        } else if option == "--no-network" {
            flags |= UnshareFlags::NEWNET;
        } else if option == "--own-processes" {
            own_processes = true;
        } else {
            return Err(io::Error::other(format!("cage: unknown option {option}")));
        }
    }
    let dir = std::env::current_dir()?;
    enter(flags)?;
    let mut holes = Vec::new();
    for (path, write) in &opened {
        let hole = rustix::fs::open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty())
            .map_err(|error| io::Error::other(format!("cage: {}: {error}", path.display())))?;
        holes.push((path, *write, hole));
    }
    for path in closed.iter().filter(|path| path.is_dir()) {
        rustix::mount::mount(
            "cage",
            path,
            "tmpfs",
            MountFlags::empty(),
            Some(c"mode=0700"),
        )?;
    }
    for (path, write, hole) in &holes {
        if !closed.iter().any(|closed| path.starts_with(closed)) {
            continue;
        }
        let source = PathBuf::from(format!("/proc/self/fd/{}", hole.as_raw_fd()));
        make_target(path, &source)?;
        rustix::mount::mount_bind_recursive(&source, *path)?;
        if !write {
            let read_only = MountFlags::BIND | MountFlags::RDONLY;
            let locked = MountFlags::NOSUID | MountFlags::NODEV;
            rustix::mount::mount_remount(*path, read_only | locked, c"")?;
        }
    }
    // The folder can lie below a mount of this function, so enter it again.
    std::env::set_current_dir(&dir)?;
    if own_processes {
        let command: Vec<OsString> = command.iter().map(OsString::from).collect();
        return isolate(&command);
    }
    Err(io::Error::other(format!(
        "cage: {}: {}",
        command[0],
        Command::new(&command[0]).args(&command[1..]).exec()
    )))
}

fn make_target(path: &Path, source: &Path) -> io::Result<()> {
    let kind = fs::metadata(source)?.file_type();
    if kind.is_dir() {
        return fs::create_dir_all(path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if kind.is_file() || kind.is_socket() {
        fs::write(path, "")?;
    }
    Ok(())
}
