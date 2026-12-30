//! One action of a terminal or of a desktop: a program that gets one JSON object
//! on its stdin and prints one.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::{json, process};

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
    run(action, program, start, input, limit).await
}

/// The same in a scope of its own in the systemd of the user, so that each program that
/// the action starts goes on after the end of the service. Where no `systemd-run` is,
/// the unit of the service keeps them.
pub async fn act_apart(
    action: &'static str,
    command: &[String],
    input: &(impl Serialize + Sync),
    limit: Duration,
) -> Result<Vec<u8>, ActionError> {
    let (program, _) = command.split_first().ok_or_else(|| no_program(action))?;
    let path = std::env::var("PATH").unwrap_or_default();
    let Some(systemd_run) = process::find_program("systemd-run", &path) else {
        return act(action, command, input, limit).await;
    };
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
    run(action, program, start, input, limit).await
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
) -> Result<Vec<u8>, ActionError> {
    let failed = |why: String| ActionError::Failed(action, why);
    let input = Input {
        schema_version: SCHEMA_VERSION,
        content: input,
    };
    let input = serde_json::to_vec(&input).map_err(|error| failed(error.to_string()))?;
    let done = process::run(start, &input, limit).await;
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
