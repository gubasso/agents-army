//! The output of the commands. No other folder prints.

pub mod agents;
pub mod checks;
pub mod config;
pub mod items;
pub mod messages;
pub mod rules;
pub mod sessions;
mod table;
pub mod tasks;

use std::io::{self, Write};

use serde::Serialize;

use crate::domain::text::{visible, visible_json};
use crate::protocol::{Exit, Failure};

/// The version of each `--json` output. A field that changes its meaning or
/// goes away needs a new number.
const SCHEMA_VERSION: u32 = 1;

/// One object of the machine output.
#[derive(Serialize)]
struct Versioned<T> {
    schema_version: u32,
    #[serde(flatten)]
    content: T,
}

#[derive(Serialize)]
struct ErrorObject<'a> {
    error: ErrorFields<'a>,
}

#[derive(Serialize)]
struct ErrorFields<'a> {
    code: &'a str,
    what: &'a str,
    why: &'a str,
    next: Option<&'a str>,
}

/// Print a text on stdout. A reader that went away needs no more of it.
pub fn text(text: &str) -> Result<(), Failure> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            let what = "The output was not written.";
            Err(Failure::new(
                Exit::Failed,
                "program/output",
                what,
                error.to_string(),
            ))
        }
        _ => Ok(()),
    }
}

/// Print a text on stdout, and say whether a reader was there for it.
pub fn text_for_a_reader(text: &str) -> io::Result<bool> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        done => done.map(|()| true),
    }
}

/// Print one object with the version of its form.
pub fn json(content: &impl Serialize) -> Result<(), Failure> {
    let object = Versioned {
        schema_version: SCHEMA_VERSION,
        content,
    };
    json_as_it_is(&object)
}

/// Print one value that has no version of its form.
pub fn json_as_it_is(content: &impl Serialize) -> Result<(), Failure> {
    let line = serde_json::to_string(content).map_err(|error| {
        let what = "The output was not written.";
        Failure::new(Exit::Failed, "program/output", what, error.to_string())
    })?;
    text(&format!("{}\n", visible_json(&line)))
}

/// Tell on stderr why a command did not do its work, and also on stdout for a
/// caller that reads JSON.
pub fn failure(failure: &Failure, as_json: bool) {
    if as_json {
        let error = ErrorFields {
            code: &failure.code,
            what: &failure.what,
            why: &failure.why,
            next: failure.next.as_deref(),
        };
        // The error below says more than a second one about the output.
        let _ = json(&ErrorObject { error });
    }
    warn(&failure.warnings);
    let next = failure.next.as_ref();
    let next = next.map_or_else(String::new, |next| format!("next: {}\n", visible(next)));
    let commands = failure.commands.iter();
    let commands: Vec<String> = commands
        .map(|command| format!("run: {}\n", visible(command)))
        .collect();
    let commands = commands.concat();
    let shown = format!(
        "error: {}\nwhy: {}\n{next}{commands}code: {}\n",
        visible(&failure.what),
        visible(&failure.why),
        failure.code
    );
    message(&shown);
}

/// Print each warning on stderr.
pub fn warn(warnings: &[String]) {
    for warning in warnings {
        message(&format!("warning: {}\n", visible(warning)));
    }
}

/// Print a text on stderr.
pub fn message(text: &str) {
    // Nobody can tell the user that stderr is closed.
    let _ = io::stderr().lock().write_all(text.as_bytes());
}
