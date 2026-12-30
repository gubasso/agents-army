//! One action of a terminal or of a desktop: a program that gets one JSON object
//! on its stdin and prints one.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::json;
use super::process::{self, Ends};

/// The version of the object that an action gets.
const SCHEMA_VERSION: u32 = 1;

/// How long an action can take.
pub const LIMIT: Duration = Duration::from_secs(20);

/// The name of this program in a command of a shipped profile.
const OWN_NAME: &str = "agents-army";

/// What each action gets.
#[derive(Debug, Serialize, Deserialize)]
pub struct Input<T> {
    pub schema_version: u32,
    #[serde(flatten)]
    pub content: T,
}

/// An action that gets nothing more.
#[derive(Debug, Serialize, Deserialize)]
pub struct NothingMore {}

#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("the program `{0}` is missing")]
    Missing(String),
    #[error("the action `{0}` failed: {1}")]
    Failed(&'static str, String),
    /// The action ended with these words of its own.
    #[error("the action `{0}` failed: {1}")]
    Told(&'static str, String),
}

impl ActionError {
    /// The same error for an action whose words can hold a secret of the user.
    pub fn without_the_words(self) -> Self {
        match self {
            Self::Told(action, _) => {
                let why = "its own words can hold a text of the screen, so they stand nowhere";
                Self::Failed(action, why.to_owned())
            }
            other => other,
        }
    }
}

/// Start the command of an action, and take what it prints.
pub async fn act(
    action: &'static str,
    command: &[String],
    input: &(impl Serialize + Sync),
    limit: Duration,
) -> Result<Vec<u8>, ActionError> {
    act_here(action, command, input, limit, Ends::TheGroup).await
}

async fn act_here(
    action: &'static str,
    command: &[String],
    input: &(impl Serialize + Sync),
    limit: Duration,
    ends: Ends,
) -> Result<Vec<u8>, ActionError> {
    let (program, _) = command.split_first().ok_or_else(|| no_program(action))?;
    let mut start = if program == OWN_NAME {
        // The running program is the one that the profile comes from. It needs
        // no `PATH`, and an update does not change it.
        let mut start = Command::new("/proc/self/exe");
        start.arg0(OWN_NAME);
        start
    } else {
        Command::new(program)
    };
    start.args(&command[1..]);
    run(action, program, start, input, limit, ends).await
}

/// The action `open` of a terminal. Its command can start a new terminal, and each window goes
/// on after a slow action and after the end of the service. So only the command itself ends
/// early. It has a scope of its own in the systemd of the user. Where no `systemd-run` is,
/// the unit of the service keeps what it started.
pub async fn open(
    command: &[String],
    input: &(impl Serialize + Sync),
    limit: Duration,
) -> Result<Vec<u8>, ActionError> {
    let path = std::env::var("PATH").unwrap_or_default();
    let systemd_run = process::find_program("systemd-run", &path);
    open_with(systemd_run, command, input, limit).await
}

async fn open_with(
    systemd_run: Option<PathBuf>,
    command: &[String],
    input: &(impl Serialize + Sync),
    limit: Duration,
) -> Result<Vec<u8>, ActionError> {
    let (action, ends) = ("open", Ends::TheProgram);
    let (program, _) = command.split_first().ok_or_else(|| no_program(action))?;
    let Some(systemd_run) = systemd_run else {
        return act_here(action, command, input, limit, ends).await;
    };
    let path = std::env::var("PATH").unwrap_or_default();
    // `systemd-run` becomes the program, so it cannot name itself.
    let own = format!("/proc/{}/exe", std::process::id());
    let file = if program == OWN_NAME {
        Path::new(&own)
    } else {
        let file = Path::new(program);
        if process::find_program(program, &path).is_none() && !file.exists() {
            return Err(ActionError::Missing(program.clone()));
        }
        file
    };
    let mut start = Command::new(systemd_run);
    start.args(["--user", "--scope", "--quiet", "--collect", "--"]);
    start.arg(file).args(&command[1..]);
    run(action, program, start, input, limit, ends).await
}

fn no_program(action: &'static str) -> ActionError {
    ActionError::Failed(action, "it names no program".to_owned())
}

async fn run(
    action: &'static str,
    program: &str,
    start: Command,
    input: &(impl Serialize + Sync),
    limit: Duration,
    ends: Ends,
) -> Result<Vec<u8>, ActionError> {
    let failed = |why: String| ActionError::Failed(action, why);
    let input = Input {
        schema_version: SCHEMA_VERSION,
        content: input,
    };
    let input = serde_json::to_vec(&input).map_err(|error| failed(error.to_string()))?;
    let done = process::run(start, &input, limit, ends).await;
    let done = done.map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => ActionError::Missing(program.to_owned()),
        _ => failed(error.to_string()),
    })?;
    if done.is_ok {
        return Ok(done.stdout);
    }
    let cause = String::from_utf8_lossy(&done.stderr);
    let cause = cause.trim();
    Err(if cause.is_empty() {
        failed(format!("`{program}` gave no cause"))
    } else {
        ActionError::Told(action, cause.to_owned())
    })
}

pub fn parse<T: DeserializeOwned>(action: &'static str, printed: &[u8]) -> Result<T, ActionError> {
    serde_json::from_slice(printed).map_err(|error| {
        let why = json::mistake(printed, &error);
        let why = format!("its answer cannot be read: {why}");
        ActionError::Failed(action, why)
    })
}

/// The file of this program, for a command that another program starts.
pub fn own_file() -> io::Result<PathBuf> {
    let file = std::env::current_exe()?;
    // The kernel adds this end after an update replaced the file.
    let text = file
        .to_str()
        .and_then(|text| text.strip_suffix(" (deleted)"));
    Ok(text.map(PathBuf::from).unwrap_or(file))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Instant;

    use super::*;

    /// The command has no scope of its own here, as on a host with no `systemd-run`.
    // VERIFIES service:failure-loses-nothing
    #[tokio::test]
    async fn a_slow_opening_ends_nothing_that_it_started() {
        let home = tempfile::tempdir().unwrap();
        let (beats, first) = (home.path().join("beats"), home.path().join("first"));
        fs::write(&beats, "").unwrap();
        // Both end with the file, also after a failed test.
        let text = format!(
            "echo $$ > {1}\n(while [ -e {0} ]; do echo; sleep 0.02; done) >> {0} &\n\
             while [ -e {0} ]; do sleep 0.02; done",
            beats.display(),
            first.display()
        );
        let command = ["sh", "-c", &text].map(str::to_owned);
        let limit = Duration::from_secs(1);
        let error = open_with(None, &command, &NothingMore {}, limit).await;
        assert_eq!(
            error.unwrap_err().to_string(),
            "the action `open` failed: it did not end within 1 seconds"
        );
        let first = fs::read_to_string(first).unwrap();
        let first = || fs::read(format!("/proc/{}/cmdline", first.trim()));
        let start = Instant::now();
        let wait_until = |what: &str, is_so: &dyn Fn() -> bool| {
            while !is_so() {
                assert!(start.elapsed() < LIMIT, "{what}");
                std::thread::yield_now();
            }
        };
        wait_until("the command goes on", &|| {
            first().unwrap_or_default().is_empty()
        });
        let count = || fs::read(&beats).unwrap().len();
        let before = count();
        wait_until("what it started ended", &|| count() >= before + 3);
    }
}
