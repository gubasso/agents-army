//! The result of a command.

use serde_json::Value;

use super::protocol::Answer;

/// What a command printed, and how it ended.
#[derive(Clone, Debug)]
pub struct Output {
    pub command: String,
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub(super) fn new(command: &[String], answer: Answer) -> Self {
        Self {
            command: command.join(" "),
            code: answer.code,
            stdout: answer.stdout,
            stderr: answer.stderr,
        }
    }

    /// The command did its work.
    #[track_caller]
    #[must_use]
    pub fn ok(self) -> Self {
        self.ends_with(0)
    }

    /// The command refused or failed.
    #[track_caller]
    #[must_use]
    pub fn refused(self) -> Self {
        self.ends_with(1)
    }

    /// The command did not do its work, for a rule that gives no exit code. A wrong use
    /// does not count, because a command that does not exist is one too.
    #[track_caller]
    #[must_use]
    pub fn failed(self) -> Self {
        assert!(![0, 2].contains(&self.code), "the exit code of {self}");
        self
    }

    #[track_caller]
    #[must_use]
    pub fn ends_with(self, code: i32) -> Self {
        assert_eq!(self.code, code, "the exit code of {self}");
        self
    }

    /// Both streams, for a rule that names no stream.
    #[must_use]
    pub fn text(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }

    #[track_caller]
    #[must_use]
    pub fn says(self, text: &str) -> Self {
        assert!(self.text().contains(text), "no `{text}` in {self}");
        self
    }

    #[track_caller]
    #[must_use]
    pub fn error_says(self, text: &str) -> Self {
        assert!(
            self.stderr.contains(text),
            "no `{text}` on stderr of {self}"
        );
        self
    }

    /// The seconds that the command waits for the service at most. The command names them
    /// while it waits, so a busy computer does not change them.
    #[track_caller]
    #[must_use]
    pub fn longest_wait(&self) -> u64 {
        let line = self.stderr.split_once("The command waits up to ");
        let seconds = line.and_then(|(_, rest)| rest.split_once(" seconds for the service"));
        let seconds = seconds.and_then(|(seconds, _)| seconds.parse().ok());
        seconds.unwrap_or_else(|| panic!("no time of the wait in {self}"))
    }

    #[track_caller]
    #[must_use]
    pub fn never_says(self, text: &str) -> Self {
        assert!(!self.text().contains(text), "`{text}` in {self}");
        self
    }

    /// The one JSON value on stdout.
    #[track_caller]
    #[must_use]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|error| panic!("stdout is no JSON value ({error}): {self}"))
    }
}

impl std::fmt::Display for Output {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "`{}`, which ended with {}\n--- stdout\n{}\n--- stderr\n{}",
            self.command, self.code, self.stdout, self.stderr
        )
    }
}
