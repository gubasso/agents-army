//! The actions of a terminal profile. Each one is a program that gets one JSON
//! object on its stdin and prints one.

use std::io;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::environment::Variables;
use super::process;

/// The version of the object that an action gets.
const SCHEMA_VERSION: u32 = 1;

/// How long an action can take.
const LIMIT: Duration = Duration::from_secs(20);

/// How long the search for a terminal waits for one of them.
const LIMIT_OF_A_LOOK: Duration = Duration::from_secs(2);

/// What `open` gets.
#[derive(Debug, Serialize)]
pub struct Open<'a> {
    pub window: Option<&'a str>,
    pub position: Option<u32>,
    pub title: &'a str,
    pub session: &'a str,
    pub dir: &'a str,
    pub commands: &'a [Vec<String>],
    pub env: &'a Variables,
}

/// The tab that `open` made.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Opened {
    pub window: String,
    pub tab: String,
}

#[derive(Debug, Serialize)]
pub struct Focus<'a> {
    pub window: &'a str,
    pub tab: &'a str,
}

#[derive(Serialize)]
struct Input<T> {
    schema_version: u32,
    #[serde(flatten)]
    content: T,
}

#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("the program `{0}` is missing")]
    Missing(String),
    #[error("the action `{0}` failed: {1}")]
    Failed(&'static str, String),
}

pub async fn open(command: &[String], input: &Open<'_>) -> Result<Opened, ActionError> {
    let printed = act("open", command, input, LIMIT).await?;
    parse("open", &printed)
}

pub async fn focus(command: &[String], input: &Focus<'_>) -> Result<(), ActionError> {
    act("focus", command, input, LIMIT).await.map(drop)
}

/// Whether the action `list` works, so that the terminal runs here.
pub async fn is_there(list: &[String]) -> bool {
    #[derive(Serialize)]
    struct NothingMore {}
    act("list", list, &NothingMore {}, LIMIT_OF_A_LOOK)
        .await
        .is_ok()
}

async fn act(
    action: &'static str,
    command: &[String],
    input: &(impl Serialize + Sync),
    limit: Duration,
) -> Result<Vec<u8>, ActionError> {
    let failed = |why: String| ActionError::Failed(action, why);
    let Some((program, arguments)) = command.split_first() else {
        return Err(failed("it names no program".to_owned()));
    };
    let input = Input {
        schema_version: SCHEMA_VERSION,
        content: input,
    };
    let input = serde_json::to_vec(&input).map_err(|error| failed(error.to_string()))?;
    let mut start = Command::new(program);
    start.args(arguments);
    let done = process::run(start, &input, limit).await;
    let done = done.map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => ActionError::Missing(program.clone()),
        _ => failed(error.to_string()),
    })?;
    if done.is_ok {
        return Ok(done.stdout);
    }
    let cause = String::from_utf8_lossy(&done.stderr);
    let cause = cause.trim();
    Err(failed(if cause.is_empty() {
        format!("`{program}` gave no cause")
    } else {
        cause.to_owned()
    }))
}

fn parse<T: DeserializeOwned>(action: &'static str, printed: &[u8]) -> Result<T, ActionError> {
    serde_json::from_slice(printed).map_err(|error| {
        let why = format!("its answer cannot be read: {error}");
        ActionError::Failed(action, why)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(text: &str) -> Vec<String> {
        ["sh", "-c", text].map(str::to_owned).to_vec()
    }

    #[tokio::test]
    async fn an_action_gets_and_gives_one_object() {
        let env = Variables::from([("A".to_owned(), "b c".to_owned())]);
        let input = Open {
            window: None,
            position: None,
            title: "$(false)",
            session: "worker-shop",
            dir: "/tmp",
            commands: &[vec!["robin".to_owned(), "--x".to_owned()]],
            env: &env,
        };
        let expected = r#"{"schema_version":1,"window":null,"position":null,"title":"$(false)","session":"worker-shop","dir":"/tmp","commands":[["robin","--x"]],"env":{"A":"b c"}}"#;
        let text = format!(
            "test \"$(cat)\" = '{expected}' && \
             echo '{{\"window\":\"w\",\"tab\":\"t\",\"desktop_window\":null}}'"
        );
        let opened = open(&shell(&text), &input).await.unwrap();
        assert_eq!((&*opened.window, &*opened.tab), ("w", "t"));

        let error = open(&shell("echo nothing"), &input).await.unwrap_err();
        assert!(error.to_string().contains("cannot be read"), "{error}");
        let error = open(&shell("echo no window >&2; exit 1"), &input).await;
        let error = error.unwrap_err().to_string();
        assert_eq!(error, "the action `open` failed: no window");
        let missing = ["no-such-program".to_owned()];
        let error = open(&missing, &input).await.unwrap_err().to_string();
        assert_eq!(error, "the program `no-such-program` is missing");
    }
}
