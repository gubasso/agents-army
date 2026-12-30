//! Runs a program to its end, with a limit for its time and its output.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::time::timeout;

use super::environment::Variables;
use super::files;

/// The most bytes that a program can print.
const LARGEST: u64 = 16 * 1024 * 1024;

/// How long the output can stay open after the end. A program that goes on in
/// the background can hold it for ever.
const AFTER_THE_END: Duration = Duration::from_millis(200);

/// The variables that belong to a terminal.
const OF_THE_TERMINAL: [&str; 2] = ["TERM", "COLORTERM"];

/// What a program left.
#[derive(Debug)]
pub struct Finished {
    pub is_ok: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Why a program was stopped, with what it printed before.
#[derive(Debug, thiserror::Error)]
#[error("it did not end within {seconds} seconds")]
pub struct TooSlow {
    seconds: u64,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// What ends with a program after its limit, or where its caller stops waiting.
#[derive(Clone, Copy, Debug)]
pub enum Ends {
    /// Each program that it started, too.
    TheGroup,
    /// Nothing else. What it started goes on.
    TheProgram,
}

/// The programs that end with this value.
struct Group(Option<Pid>);

impl Group {
    /// The first program ended. What it left behind goes on, and the number of the group
    /// can go to another program.
    const fn leave(&mut self) {
        self.0 = None;
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        if let Some(group) = self.0 {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }
}

/// Run a program with this text on its stdin. After the limit, it ends, and the result is an
/// error of the kind `TimedOut`, which holds a `TooSlow`. It also ends where the caller stops
/// waiting. Each time, `ends` tells what ends with it.
pub async fn run(
    mut command: Command,
    stdin: &[u8],
    limit: Duration,
    ends: Ends,
) -> io::Result<Finished> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()?;
    // It ends before `child`, which holds the number of the group until then.
    let mut group = Group(match ends {
        Ends::TheGroup => child.id().and_then(|id| Pid::from_raw(id.try_into().ok()?)),
        Ends::TheProgram => None,
    });
    let (input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let work = async {
        let talk = async {
            let write = async {
                if let Some(mut input) = input {
                    // A program can end, or go on, without its input.
                    let _ = input.write_all(stdin).await;
                }
            };
            tokio::join!(write, read(output, &mut stdout), read(errors, &mut stderr));
        };
        tokio::pin!(talk);
        let mut talks = true;
        loop {
            tokio::select! {
                status = child.wait() => {
                    group.leave();
                    if talks {
                        let _ = timeout(AFTER_THE_END, &mut talk).await;
                    }
                    break status;
                }
                () = &mut talk, if talks => talks = false,
            }
        }
    };
    let Ok(status) = timeout(limit, work).await else {
        let why = TooSlow {
            seconds: limit.as_secs(),
            stdout,
            stderr,
        };
        return Err(io::Error::new(io::ErrorKind::TimedOut, why));
    };
    let is_ok = status?.success();
    if u64::try_from(stdout.len()).unwrap_or(u64::MAX) > LARGEST {
        let why = format!("it printed more than {LARGEST} bytes");
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, why));
    }
    Ok(Finished {
        is_ok,
        stdout,
        stderr,
    })
}

async fn read(source: Option<impl AsyncRead + Unpin>, into: &mut Vec<u8>) {
    if let Some(source) = source {
        // What arrived before an error counts.
        let _ = source.take(LARGEST + 1).read_to_end(into).await;
    }
}

/// Become another program, with this environment and the terminal of this
/// process. It returns only after an error.
pub fn become_program(command: &[String], env: &Variables, dir: &Path) -> io::Error {
    let Some((program, arguments)) = command.split_first() else {
        return io::ErrorKind::InvalidInput.into();
    };
    let mut start = std::process::Command::new(program);
    start.args(arguments).current_dir(dir).env_clear().envs(env);
    // They describe this terminal, which no login shell knows.
    for name in OF_THE_TERMINAL {
        if let Some(value) = std::env::var_os(name) {
            start.env(name, value);
        }
    }
    start.exec()
}

/// Become another program, with all that this process has. It returns only after an
/// error, with the name of the program.
pub fn become_in_place(command: &[OsString]) -> (String, io::Error) {
    let Some((program, arguments)) = command.split_first() else {
        return (String::new(), io::ErrorKind::InvalidInput.into());
    };
    let error = std::process::Command::new(program).args(arguments).exec();
    (program.to_string_lossy().into_owned(), error)
}

/// The file of a program that a name or a full path names, as a shell with this
/// `PATH` finds it.
pub fn find_program(name: &str, path: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let file = PathBuf::from(name);
        return (file.is_absolute() && files::is_program(&file)).then_some(file);
    }
    path.split(':')
        .map(Path::new)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|file| files::is_program(file))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn shell(text: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", text]);
        command
    }

    const LONG: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn the_output_and_the_end_arrive() {
        let text = vec![b'x'; 300_000];
        let done = run(
            shell("cat; echo no >&2; exit 3"),
            &text,
            LONG,
            Ends::TheGroup,
        )
        .await;
        let done = done.unwrap();
        assert!(!done.is_ok);
        assert_eq!(done.stdout, text);
        assert_eq!(done.stderr, b"no\n");
        // A program that reads nothing is no error.
        let done = run(shell("exit 0"), &text, LONG, Ends::TheGroup)
            .await
            .unwrap();
        assert!(done.is_ok);
    }

    #[tokio::test]
    async fn a_program_that_hangs_ends_with_its_children() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("child");
        let text = format!("echo here; sleep 600 & echo $! > {}; wait", file.display());
        let error = run(shell(&text), b"", Duration::from_secs(1), Ends::TheGroup).await;
        let error = error.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let why = error
            .get_ref()
            .and_then(|why| why.downcast_ref::<TooSlow>());
        assert_eq!(why.unwrap().stdout, b"here\n");
        wait_for_the_end(&std::fs::read_to_string(file).unwrap());
    }

    /// The end of a child takes a moment, and then a zombie with no command line can stay.
    fn wait_for_the_end(child: &str) {
        let start = Instant::now();
        let command = || std::fs::read(format!("/proc/{}/cmdline", child.trim()));
        while !command().unwrap_or_default().is_empty() {
            assert!(start.elapsed() < LONG, "the child goes on");
            std::thread::yield_now();
        }
    }

    #[tokio::test]
    async fn a_caller_that_stops_waiting_ends_the_children_too() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("child");
        // The child also ends with the folder, so it outlives no failed test.
        let text = format!(
            "while [ -d {} ]; do sleep 0.05; done & echo $! > {}; wait",
            home.path().display(),
            file.display()
        );
        let child = || std::fs::read_to_string(&file).unwrap_or_default();
        let starts = async {
            while !child().ends_with('\n') {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::select! {
            done = run(shell(&text), b"", LONG, Ends::TheGroup) => panic!("{done:?}"),
            () = starts => {}
        }
        wait_for_the_end(&child());
    }

    #[tokio::test]
    async fn what_a_program_left_behind_goes_on_after_its_end() {
        let home = tempfile::tempdir().unwrap();
        let beats = home.path().join("beats");
        std::fs::write(&beats, "").unwrap();
        // It ends with the file, also after a failed test.
        let text = format!(
            "(while [ -e {0} ]; do echo; sleep 0.02; done) >> {0} 2>&1 &",
            beats.display()
        );
        let done = run(shell(&text), b"", LONG, Ends::TheGroup).await.unwrap();
        assert!(done.is_ok);
        let count = || std::fs::read(&beats).unwrap().len();
        let (start, before) = (Instant::now(), count());
        while count() < before + 3 {
            assert!(start.elapsed() < LONG, "the child ended");
            std::thread::yield_now();
        }
    }

    #[tokio::test]
    async fn a_child_in_the_background_holds_nothing_up() {
        let start = Instant::now();
        let done = run(shell("echo here; sleep 8 &"), b"", LONG, Ends::TheGroup)
            .await
            .unwrap();
        assert_eq!(done.stdout, b"here\n");
        assert!(start.elapsed() < Duration::from_secs(6));
    }

    #[test]
    fn a_name_is_found_on_the_path_and_a_full_path_is_itself() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().display().to_string();
        std::fs::write(home.path().join("robin"), "").unwrap();
        assert_eq!(find_program("robin", &folder), None);
        let file = home.path().join("heron");
        std::fs::copy("/proc/self/exe", &file).unwrap();
        let path = format!("::relative:/nowhere:{folder}");
        assert_eq!(find_program("heron", &path), Some(file.clone()));
        let full = file.display().to_string();
        assert_eq!(find_program(&full, ""), Some(file));
        assert_eq!(find_program("./heron", &folder), None);
    }
}
