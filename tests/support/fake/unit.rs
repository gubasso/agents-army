//! The control group of a unit of systemd, and the program `systemd-run`.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::thread;
use std::time::Duration;

use rustix::process::{Pid, Signal, WaitOptions};

use crate::isolate::end_code;
use crate::link;
use crate::protocol::{Role, ToFake, ToWorld, Unit};

/// The folder with a file for each scope, named after the process that holds it.
const SCOPES: &str = "scopes";
/// The word that makes `systemd-run` the holder of a scope.
const HOLD: &str = "hold-the-scope";

/// `unit <scopes> <kill mode> <program>...`: run the main program of a unit. When
/// it ends, each process that it left ends too, as under systemd. With another
/// kill mode than `control-group`, they run on. A process with a file in the
/// folder of the scopes is in a unit of its own, with everything below it.
pub fn unit(argv: &[OsString]) -> io::Result<i32> {
    let own = rustix::process::getpid();
    // Each process that loses its parent comes here, so the unit keeps it.
    rustix::process::set_child_subreaper(Some(own))?;
    let main = Command::new(&argv[2]).args(&argv[3..]).spawn()?;
    let main = Pid::from_child(&main);
    let code = loop {
        match rustix::process::wait(WaitOptions::empty()) {
            Ok(Some((pid, status))) if pid == main => {
                break end_code(ExitStatus::from_raw(status.as_raw()));
            }
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    };
    if argv[1] != "control-group" {
        return Ok(code);
    }
    loop {
        while let Ok(Some(_)) = rustix::process::wait(WaitOptions::NOHANG) {}
        let left = members(own.as_raw_nonzero().get(), Path::new(&argv[0]));
        if left.is_empty() {
            return Ok(code);
        }
        for pid in left.into_iter().filter_map(Pid::from_raw) {
            let _ = rustix::process::kill_process(pid, Signal::KILL);
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// Every process below one, without each scope.
fn members(top: i32, scopes: &Path) -> Vec<i32> {
    let parents: Vec<(i32, i32)> = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter_map(|pid: i32| {
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
            let state = fields.next()?;
            let parent = fields.next()?.parse().ok()?;
            (state != "Z").then_some((pid, parent))
        })
        .collect();
    let mut all = vec![top];
    let mut next = 0;
    while next < all.len() {
        let below = parents.iter().filter(|(_, parent)| *parent == all[next]);
        let below = below.map(|(pid, _)| *pid);
        let own: Vec<i32> = below
            .filter(|pid| !scopes.join(pid.to_string()).exists())
            .collect();
        all.extend(own);
        next += 1;
    }
    all.remove(0);
    all
}

/// `systemd-run --user`: start a program in a scope or in a service of its own.
/// The options are the ones of its manual that start a program at once.
pub fn systemd_run(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    if argv.get(1).is_some_and(|word| word == HOLD) {
        return hold_a_scope(root, &argv[2..]);
    }
    let (sender, mut receiver, _) = link::connect(root, Role::SystemdRun, name, argv)?;
    let wrong = |text: &str| io::Error::other(format!("systemd-run: {text}"));
    let mut unit = Unit::default();
    let (mut of_the_user, mut scope) = (false, false);
    let mut words = argv[1..].iter().cloned().peekable();
    while let Some(word) = words.next_if(|word| word.starts_with('-')) {
        if word == "--" {
            break;
        }
        let (option, value) = split(&word);
        let mut value = || {
            let next = value.clone().or_else(|| words.next());
            next.ok_or_else(|| wrong(&format!("{option} needs a value")))
        };
        match option.as_str() {
            "--user" => of_the_user = true,
            "--scope" => scope = true,
            "--quiet" | "-q" | "--collect" | "-G" | "--no-block" | "--no-ask-password"
            | "--send-sighup" => {}
            "--unit" | "-u" => unit.name = Some(value()?),
            "--description" | "--slice" | "--service-type" | "--expand-environment" => {
                value()?;
            }
            "--same-dir" | "-d" => unit.dir = Some(std::env::current_dir()?),
            "--working-directory" => unit.dir = Some(PathBuf::from(value()?)),
            "--wait" => unit.wait = true,
            "--pipe" | "-P" => {
                unit.wait = true;
                unit.streams_of = i32::try_from(std::process::id()).ok();
            }
            "--setenv" | "-E" => {
                let word = value()?;
                let (name, text) = match word.split_once('=') {
                    Some((name, text)) => (name.to_owned(), text.to_owned()),
                    None => (word.clone(), std::env::var(&word).unwrap_or_default()),
                };
                unit.env.insert(name, text);
            }
            "--property" | "-p" => {
                if let Some(mode) = value()?.strip_prefix("KillMode=") {
                    unit.kill_mode = Some(mode.to_owned());
                }
            }
            _ => return Err(wrong(&format!("the tests know no option {word}"))),
        }
    }
    unit.argv = words.collect();
    if !of_the_user {
        return Err(wrong("only `--user` works with no rights"));
    }
    let program = unit.argv.first().ok_or_else(|| wrong("no program"))?;
    if find(program).is_none() {
        return Err(wrong(&format!("Failed to find executable {program}")));
    }
    if scope {
        // It leaves the unit of its caller before the program starts.
        let folder = root.join(SCOPES);
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(std::process::id().to_string()), "")?;
        let mut holder = Command::new(std::env::current_exe()?);
        holder.args([HOLD, &std::process::id().to_string()]);
        if let Some(dir) = &unit.dir {
            holder.current_dir(dir);
        }
        holder.args(&unit.argv).envs(&unit.env).spawn()?;
        let code = root
            .join(SCOPES)
            .join(format!("{}.code", std::process::id()));
        loop {
            if let Ok(code) = fs::read_to_string(&code) {
                return code.parse().map_err(io::Error::other);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
    let stdin = serde_json::to_string(&unit)?;
    sender.send(&ToWorld::Call { stdin })?;
    match receiver.next()? {
        Some(ToFake::Answer(answer)) => {
            eprint!("{}", answer.stderr);
            Ok(answer.code)
        }
        other => Err(wrong(&format!("no answer, but {other:?}"))),
    }
}

/// Hold a scope: run its first program, tell its exit code, and keep each process
/// that it leaves, until the last one ended.
fn hold_a_scope(root: &Path, argv: &[String]) -> io::Result<i32> {
    let folder = root.join(SCOPES);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(std::process::id().to_string()), "")?;
    let own = rustix::process::getpid();
    rustix::process::set_child_subreaper(Some(own))?;
    let main = Command::new(&argv[1]).args(&argv[2..]).spawn()?;
    let main = Pid::from_child(&main);
    ends_with_its_caller(main, &argv[0], folder.join(format!("{}.code", argv[0])));
    // The streams belong to the program, and somebody waits for their end.
    let nothing = fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/null")?;
    rustix::stdio::dup2_stdin(&nothing)?;
    rustix::stdio::dup2_stdout(&nothing)?;
    rustix::stdio::dup2_stderr(&nothing)?;
    loop {
        match rustix::process::wait(WaitOptions::empty()) {
            Ok(Some((pid, status))) if pid == main => {
                let code = end_code(ExitStatus::from_raw(status.as_raw()));
                let file = folder.join(format!("{}.new", argv[0]));
                fs::write(&file, code.to_string())?;
                fs::rename(&file, file.with_extension("code"))?;
            }
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(_) => return Ok(0),
        }
    }
}

/// The real `systemd-run --scope` becomes the first program, so a signal that ends
/// the one ends the other. Here they are two processes.
fn ends_with_its_caller(main: Pid, caller: &str, code: PathBuf) {
    let caller = PathBuf::from(format!("/proc/{caller}"));
    thread::spawn(move || {
        while caller.exists() {
            thread::sleep(Duration::from_millis(5));
        }
        if !code.exists() {
            let _ = rustix::process::kill_process(main, rustix::process::Signal::KILL);
        }
    });
}

/// An option and its value, from `--name=value`, `--name`, or `-xvalue`.
fn split(word: &str) -> (String, Option<String>) {
    if word.starts_with("--") {
        let parts = word.split_once('=');
        return parts.map_or_else(
            || (word.to_owned(), None),
            |(name, value)| (name.to_owned(), Some(value.to_owned())),
        );
    }
    let (name, value) = word.split_at(2.min(word.len()));
    (
        name.to_owned(),
        Some(value.to_owned()).filter(|value| !value.is_empty()),
    )
}

fn find(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        return Some(PathBuf::from(program)).filter(|path| path.exists());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|folder| folder.join(program))
        .find(|file| file.exists())
}
