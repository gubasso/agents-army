//! The requests of a command, and the answers of the service.
//!
//! A connection carries one request and one answer. Each of them is one line of
//! JSON.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::config::{Context, Problem, Reading};

/// What a command asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// The configuration in one context.
    Config { context: Context, ask: Ask },
}

/// A question about the configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// The value in use of each key.
    List,
    /// The value of one key.
    Get { key: String, all_levels: bool },
    /// The values that can be read, with each mistake.
    Check,
}

/// The end of a request.
pub type Answer = Result<Reply, Failure>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Config(Settings),
}

/// Values of the configuration in one context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The root of the project whose values count.
    pub project: Option<String>,
    pub values: Vec<Reading>,
    pub problems: Vec<Problem>,
}

/// Why a command did not do its work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// A fixed name, such as `config/mistake`.
    pub code: String,
    pub what: String,
    pub why: String,
    pub next: Option<String>,
    pub exit: Exit,
}

/// How a command ends. The number is its exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Exit {
    Done = 0,
    /// The command refused or failed.
    Failed = 1,
    WrongUse = 2,
    /// The configuration holds a mistake.
    Configuration = 78,
}

impl Failure {
    pub fn new(exit: Exit, code: &str, what: &str, why: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            what: what.to_owned(),
            why: why.into(),
            next: None,
            exit,
        }
    }

    #[must_use]
    pub fn next(mut self, step: impl Into<String>) -> Self {
        self.next = Some(step.into());
        self
    }
}

/// Write a message as one line.
pub fn encode(message: &impl Serialize) -> serde_json::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    Ok(line)
}

pub fn decode<T: DeserializeOwned>(line: &[u8]) -> serde_json::Result<T> {
    serde_json::from_slice(line)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn a_message_is_one_line_and_arrives_as_it_was(why in ".*", next in prop::option::of(".*")) {
            let mut failure = Failure::new(Exit::Failed, "a/b", "Nothing.", why);
            failure.next = next;
            let sent: Answer = Err(failure);
            let line = encode(&sent).unwrap();
            prop_assert_eq!(line.iter().position(|byte| *byte == b'\n'), Some(line.len() - 1));
            prop_assert_eq!(decode::<Answer>(&line).unwrap(), sent);
        }
    }
}
