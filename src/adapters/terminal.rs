//! The actions of a terminal profile.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::action::{ActionError, LIMIT, NothingMore, act, act_apart, parse};
use super::environment::Variables;

/// How long the search for a terminal waits for one of them.
const LIMIT_OF_A_LOOK: Duration = Duration::from_secs(2);

/// What `list` gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Windows {
    /// From the oldest to the newest.
    pub windows: Vec<Window>,
    /// `false` where a part of the terminal runs and did not answer. A window or a tab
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

impl Windows {
    /// Whether no window is this one any more.
    pub fn closed(&self, is_it: impl Fn(&Window) -> bool) -> bool {
        self.complete && !self.windows.iter().any(is_it)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::struct_field_names, reason = "the contract names the fields")]
pub struct Window {
    pub window: String,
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
    pub session: Option<String>,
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
    pub window: Option<String>,
    pub position: Option<u32>,
    pub title: String,
    pub session: Option<String>,
    pub dir: String,
    pub commands: Vec<Vec<String>>,
    pub env: Variables,
}

/// The tab that `open` made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub window: String,
    pub tab: String,
    pub desktop_window: Option<String>,
}

/// What `focus` gets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub window: String,
    pub tab: String,
}

/// What `close` gets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Closing {
    pub window: String,
    pub tab: String,
    /// A process of the part that closes, or `None` for the whole tab.
    pub pid: Option<u32>,
}

/// One part of a tab: the one where a process runs.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    pub window: String,
    pub tab: String,
    pub pid: u32,
}

#[derive(Deserialize)]
struct Screen {
    text: String,
}

/// What `type` gets.
#[derive(Serialize)]
struct Typing<'a> {
    #[serde(flatten)]
    at: &'a Part,
    text: &'a str,
}

/// The text on the screen. The words of an action that failed can hold a part of the
/// screen, and so a text that the user did not send. So no error carries them.
pub async fn screen(command: &[String], at: &Part) -> Result<String, ActionError> {
    let printed = act("screen", command, at, LIMIT).await;
    let printed = printed.map_err(ActionError::without_the_words)?;
    parse("screen", &printed).map(|screen: Screen| screen.text)
}

/// Type a text as one paste, and then Enter.
pub async fn enter(command: &[String], at: &Part, text: &str) -> Result<(), ActionError> {
    let input = Typing { at, text };
    act("type", command, &input, LIMIT).await.map(drop)
}

pub async fn list(command: &[String]) -> Result<Windows, ActionError> {
    let printed = act("list", command, &NothingMore {}, LIMIT).await?;
    parse("list", &printed)
}

pub async fn open(command: &[String], input: &Open) -> Result<Opened, ActionError> {
    // A terminal that starts here goes on after the end of the service.
    let printed = act_apart("open", command, input, LIMIT).await?;
    parse("open", &printed)
}

pub async fn focus(command: &[String], input: &Place) -> Result<(), ActionError> {
    act("focus", command, input, LIMIT).await.map(drop)
}

/// Whether the action `list` works, so that the terminal runs here.
pub async fn is_there(list: &[String]) -> bool {
    act("list", list, &NothingMore {}, LIMIT_OF_A_LOOK)
        .await
        .is_ok()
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
            window: None,
            position: None,
            title: "$(false)".to_owned(),
            session: Some("worker-shop".to_owned()),
            dir: "/tmp".to_owned(),
            commands: vec![vec!["robin".to_owned(), "--x".to_owned()]],
            env,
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
        let wrong = r#"echo '{"window":"w","tab":4711}'"#;
        let error = open(&shell(wrong), &input).await.unwrap_err().to_string();
        let cause = "the action `open` failed: its answer cannot be read: the field `tab` has a \
                     wrong value at line 1, column";
        assert!(
            error.starts_with(cause) && !error.contains("4711"),
            "{error}"
        );
        let error = open(&shell("echo no window >&2; exit 1"), &input).await;
        let error = error.unwrap_err().to_string();
        assert_eq!(error, "the action `open` failed: no window");
        let missing = ["no-such-program".to_owned()];
        let error = open(&missing, &input).await.unwrap_err().to_string();
        assert_eq!(error, "the program `no-such-program` is missing");
    }
}
