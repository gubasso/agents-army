//! The actions of a terminal profile.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::action::{self, ActionError, LIMIT, NothingMore, act, parse};
use super::environment::Variables;

/// How long `list` can take. A terminal with no answer by then possibly runs.
const LIMIT_OF_THE_LIST: Duration = Duration::from_secs(10);

/// What `list` gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sessions {
    /// From the oldest to the newest.
    pub sessions: Vec<Session>,
    /// `false` where a part of the terminal runs and did not answer. A session or a tab
    /// that such a list lacks can still be there.
    #[serde(default = "yes", skip_serializing_if = "is_so")]
    pub complete: bool,
}

const fn yes() -> bool {
    true
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde gives a reference")]
const fn is_so(value: &bool) -> bool {
    *value
}

impl Sessions {
    /// Whether no session is this one any more.
    pub fn closed(&self, is_it: impl Fn(&Session) -> bool) -> bool {
        self.complete && !self.sessions.iter().any(is_it)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::struct_field_names, reason = "the contract names the fields")]
pub struct Session {
    pub session: String,
    /// The id that the desktop knows.
    pub desktop_window: Option<String>,
    /// From the first to the last.
    pub tabs: Vec<Tab>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::struct_field_names, reason = "the contract names the fields")]
pub struct Tab {
    pub tab: String,
    pub title: String,
    pub soldier: Option<String>,
    pub processes: Vec<Running>,
}

/// A program that runs in a tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
    pub pid: u32,
    pub command: Vec<String>,
}

/// What `open` gets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Open {
    pub session: Option<String>,
    pub position: Option<u32>,
    pub title: String,
    pub soldier: Option<String>,
    pub dir: String,
    pub commands: Vec<Vec<String>>,
    pub env: Variables,
}

/// The tab that `open` made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub session: String,
    pub tab: String,
    pub desktop_window: Option<String>,
}

/// What `focus` gets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub session: String,
    pub tab: String,
}

/// What `close` gets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Closing {
    pub session: String,
    pub tab: String,
    /// A process of the part that closes, or `None` for the whole tab.
    pub pid: Option<u32>,
}

pub async fn list(command: &[String]) -> Result<Sessions, ActionError> {
    let printed = act("list", command, &NothingMore {}, LIMIT_OF_THE_LIST).await?;
    parse("list", &printed)
}

pub async fn open(command: &[String], input: &Open) -> Result<Opened, ActionError> {
    let printed = action::open(command, input, LIMIT).await?;
    parse("open", &printed)
}

pub async fn focus(command: &[String], input: &Place) -> Result<(), ActionError> {
    act("focus", command, input, LIMIT).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(text: &str) -> Vec<String> {
        ["sh", "-c", text].map(str::to_owned).to_vec()
    }

    /// The action with no `systemd-run`, which would reach the systemd of the host.
    async fn open(command: &[String], input: &Open) -> Result<Opened, ActionError> {
        parse("open", &act("open", command, input, LIMIT).await?)
    }

    #[tokio::test]
    async fn an_action_gets_and_gives_one_object() {
        let env = Variables::from([("A".to_owned(), "b c".to_owned())]);
        let input = Open {
            session: None,
            position: None,
            title: "$(false)".to_owned(),
            soldier: Some("worker-shop".to_owned()),
            dir: "/tmp".to_owned(),
            commands: vec![vec!["robin".to_owned(), "--x".to_owned()]],
            env,
        };
        let expected = r#"{"schema_version":1,"session":null,"position":null,"title":"$(false)","soldier":"worker-shop","dir":"/tmp","commands":[["robin","--x"]],"env":{"A":"b c"}}"#;
        let text = format!(
            "test \"$(cat)\" = '{expected}' && \
             echo '{{\"session\":\"s\",\"tab\":\"t\",\"desktop_window\":null}}'"
        );
        let opened = open(&shell(&text), &input).await.unwrap();
        assert_eq!((&*opened.session, &*opened.tab), ("s", "t"));

        let error = open(&shell("echo nothing"), &input).await.unwrap_err();
        assert!(error.to_string().contains("cannot be read"), "{error}");
        let wrong = r#"echo '{"session":"s","tab":4711}'"#;
        let error = open(&shell(wrong), &input).await.unwrap_err().to_string();
        let cause = "the action `open` failed: its answer cannot be read: the field `tab` has a \
                     wrong value at line 1, column";
        assert!(
            error.starts_with(cause) && !error.contains("4711"),
            "{error}"
        );
        let error = open(&shell("echo no session >&2; exit 1"), &input).await;
        let error = error.unwrap_err().to_string();
        assert_eq!(error, "the action `open` failed: no session");
        let missing = ["no-such-program".to_owned()];
        let error = open(&missing, &input).await.unwrap_err().to_string();
        assert_eq!(error, "the program `no-such-program` is missing");
    }
}
