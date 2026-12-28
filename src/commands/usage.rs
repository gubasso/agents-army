//! What a wrong use of the command line, `--help`, and `--version` print.

use clap::error::{ContextKind, ErrorKind};

use crate::protocol::{Exit, Failure};
use crate::ui;

/// Print the help that the caller asked for, or say what is wrong.
pub fn explain(error: &clap::Error) -> Result<Exit, Failure> {
    let text = error.render().to_string();
    match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            ui::text(&text)?;
            return Ok(Exit::Done);
        }
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            ui::message(&text);
            return Ok(Exit::WrongUse);
        }
        _ => {}
    }
    // The first part is the cause, and the next ones are the use and the help.
    let cause = text.split("\n\n").next().unwrap_or_default();
    let cause = cause.trim_start_matches("error: ");
    let cause: Vec<&str> = cause.lines().map(str::trim).collect();
    let what = "The command did nothing.";
    let failure = Failure::new(Exit::WrongUse, "program/wrong-use", what, cause.join(" "));
    let usage = error.get(ContextKind::Usage).map(ToString::to_string);
    Err(failure.next(format!(
        "Run `{} --help`.",
        command_of(&usage.unwrap_or_default())
    )))
}

/// The words of the command in a line such as `Usage: agents-army config get`.
fn command_of(usage: &str) -> String {
    let words = usage.trim_start_matches("Usage: ").split_whitespace();
    let words: Vec<&str> = words
        .take_while(|word| !word.starts_with(['[', '<', '-']))
        .collect();
    if words.is_empty() {
        "agents-army".to_owned()
    } else {
        words.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_stands_before_its_arguments() {
        let command = command_of("Usage: agents-army config get [OPTIONS] <KEY>");
        assert_eq!(command, "agents-army config get");
        assert_eq!(command_of(""), "agents-army");
    }
}
