//! The task file of a coordinator: its domains, its tracks, and its tasks.

pub mod change;
pub mod history;
pub mod marks;
mod node;
mod path;
pub mod problem;
pub mod read;
pub mod ready;
pub mod restart;
pub mod write;

pub use node::LARGEST;

use std::fmt;

use serde::{Deserialize, Serialize};

/// The one version of the file.
const VERSION: u64 = 1;

/// The whole file, with each list in the order of the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskFile {
    pub domains: Vec<Domain>,
    pub tracks: Vec<Track>,
    pub tasks: Vec<Task>,
}

/// A part of the project that can change on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Domain {
    pub id: String,
    pub summary: String,
}

/// The tasks of one unit of work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub domain: Option<String>,
    pub summary: String,
    pub branch: Option<String>,
    /// The worktree, as the file names it.
    pub dir: String,
}

/// One task, with its fields in the order of the contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub track: Option<String>,
    pub domain: Option<String>,
    pub branch: Option<String>,
    pub agent: Option<String>,
    pub summary: String,
    pub order: String,
    pub done_when: String,
    pub status: Status,
    pub depends_on: Vec<String>,
    pub touches: Vec<String>,
    pub waits_for: Vec<Entry>,
    pub session: Option<String>,
    pub dir: Option<String>,
    pub note: Option<String>,
    pub outcome: Option<Outcome>,
    pub closed_at: Option<String>,
    pub successor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Todo,
    Doing,
    Review,
    Closed,
}

impl Status {
    pub const ALL: [Self; 4] = [Self::Todo, Self::Doing, Self::Review, Self::Closed];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Doing => "doing",
            Self::Review => "review",
            Self::Closed => "closed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == text)
    }
}

/// How a task ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Cut,
    Reshaped,
}

impl Outcome {
    pub const ALL: [Self; 3] = [Self::Done, Self::Cut, Self::Reshaped];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Cut => "cut",
            Self::Reshaped => "reshaped",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == text)
    }
}

/// What a task waits for beside other tasks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Entry {
    /// The id of a question.
    Decision(String),
    /// The id of a script.
    Script(String),
    Reboot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("an entry is `decision:<id>`, `script:<id>`, or `reboot`")]
pub struct NoEntry;

impl Entry {
    pub fn parse(text: &str) -> Result<Self, NoEntry> {
        if text == "reboot" {
            return Ok(Self::Reboot);
        }
        let is_sign = |sign: char| sign.is_ascii_lowercase() || sign.is_ascii_digit();
        match text.split_once(':') {
            Some((kind, id)) if !id.is_empty() && id.chars().all(is_sign) => match kind {
                "decision" => Ok(Self::Decision(id.to_owned())),
                "script" => Ok(Self::Script(id.to_owned())),
                _ => Err(NoEntry),
            },
            _ => Err(NoEntry),
        }
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decision(id) => write!(out, "decision:{id}"),
            Self::Script(id) => write!(out, "script:{id}"),
            Self::Reboot => out.write_str("reboot"),
        }
    }
}

impl TryFrom<String> for Entry {
    type Error = NoEntry;

    fn try_from(text: String) -> Result<Self, NoEntry> {
        Self::parse(&text)
    }
}

impl From<Entry> for String {
    fn from(entry: Entry) -> Self {
        entry.to_string()
    }
}

/// Whether a text is lowercase words with dashes, as each id of the file is.
pub fn is_slug(text: &str) -> bool {
    let is_sign = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    text.split('-')
        .all(|word| !word.is_empty() && word.bytes().all(is_sign))
}

impl Task {
    /// A task that nobody started.
    pub fn new(id: &str, summary: &str, order: &str, done_when: &str) -> Self {
        Self {
            id: id.to_owned(),
            track: None,
            domain: None,
            branch: None,
            agent: None,
            summary: summary.to_owned(),
            order: order.to_owned(),
            done_when: done_when.to_owned(),
            status: Status::Todo,
            depends_on: Vec::new(),
            touches: Vec::new(),
            waits_for: Vec::new(),
            session: None,
            dir: None,
            note: None,
            outcome: None,
            closed_at: None,
            successor: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.status != Status::Closed
    }

    /// Whether it is closed as `done`, which is what the tasks after it need.
    pub fn is_done(&self) -> bool {
        self.status == Status::Closed && self.outcome == Some(Outcome::Done)
    }
}

impl TaskFile {
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == id)
    }

    /// The domain that counts for a task: its own one, else the one of its track.
    pub fn domain_of<'a>(&'a self, task: &'a Task) -> Option<&'a str> {
        let of_the_track = || self.track(task.track.as_deref()?)?.domain.as_deref();
        task.domain.as_deref().or_else(of_the_track)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn an_entry_names_what_the_task_waits_for() {
        for text in ["decision:d12", "script:s7", "reboot"] {
            assert_eq!(Entry::parse(text).unwrap().to_string(), text);
        }
        let wrong = [
            "",
            "sometime",
            "decision:",
            "decision:a b",
            "d12",
            "reboot:1",
        ];
        for text in wrong {
            assert_eq!(Entry::parse(text), Err(NoEntry), "{text}");
        }
    }

    #[test]
    fn an_id_is_lowercase_words_with_dashes() {
        for text in ["a", "limit-the-search", "step-2"] {
            assert!(is_slug(text), "{text}");
        }
        for text in ["", "-a", "a-", "a--b", "West Side", "a_b", "é"] {
            assert!(!is_slug(text), "{text}");
        }
    }
}
