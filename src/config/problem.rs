//! A mistake in the configuration.

use serde::{Deserialize, Serialize};

/// One mistake. No text holds the value, because that can be a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub origin: String,
    pub line: Option<usize>,
    pub message: String,
    pub next: String,
    /// `everything`, or the file whose users the mistake stops.
    pub stops: String,
}

impl Problem {
    /// A mistake that stops each session and each script.
    pub fn of_everything(origin: &str, line: Option<usize>, message: String, fix: &str) -> Self {
        Self {
            origin: origin.to_owned(),
            line,
            message,
            next: format!("In {}, {fix}.", place(origin, line)),
            stops: "everything".to_owned(),
        }
    }

    pub fn stops_everything(&self) -> bool {
        self.stops == "everything"
    }

    /// The place and the mistake in one line.
    pub fn text(&self) -> String {
        format!("{}: {}", place(&self.origin, self.line), self.message)
    }
}

/// `file:line`, or the file alone.
pub fn place(origin: &str, line: Option<usize>) -> String {
    line.map_or_else(|| origin.to_owned(), |line| format!("{origin}:{line}"))
}
