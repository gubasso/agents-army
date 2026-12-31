//! The report of a failure whose error nobody reads on a screen.

use std::path::PathBuf;
use std::time::Duration;

use super::client;
use crate::adapters::folders::{self, Folders};
use crate::adapters::{clock, failure_files};
use crate::domain::failure::{
    Line, Taken, command_of, in_one_line, is_an_event, is_of_the_settings,
};
use crate::domain::name::USER;
use crate::protocol::{Failure, Request};

/// How long the service can take for a report. The command failed already.
const LIMIT: Duration = Duration::from_secs(5);

const NOT_KEPT: &str = "The failure was not kept.";

/// Give the failure to the service, or write its line where no service takes it.
pub fn report(words: &[String], failure: &Failure) {
    let (command, error) = (command_of(words), in_one_line(&failure.why));
    let request = Request::Failed {
        command: command.clone(),
        error: error.clone(),
    };
    // A service that hangs counts as missing, so nobody waits for it once more. An event
    // that no service took leaves its line too: the service reads there that the state of
    // the soldier can be old.
    let is_missing =
        *failure.code == *client::HANGS || is_an_event(&command) && client::took_nothing(failure);
    let socket = client::socket_of_the_caller(NOT_KEPT);
    let taken =
        !is_missing && socket.is_ok_and(|socket| client::is_taken(&socket, &request, LIMIT));
    if !taken {
        write_alone(command, error);
    }
}

/// Nobody can tell the user an error of this.
fn write_alone(command: String, error: String) {
    let Ok(folders) = Folders::find() else {
        return;
    };
    let own = client::own_socket();
    // An agent that is no soldier works without the program.
    if own.is_none() && is_of_the_settings(&command) {
        return;
    }
    let soldier = own.as_deref().and_then(folders::soldier_of_a_socket);
    let line = Line {
        at: clock::now(),
        taken: Taken::ByNobody,
        caller: soldier.unwrap_or(USER).to_owned(),
        command,
        error,
    };
    let (log, text) = (folders.log_file(), line.written());
    if failure_files::append(&log, &text).is_err()
        && is_of_the_settings(&line.command)
        && let Some(scratch) = scratch(&folders, soldier)
    {
        let _ = failure_files::append_in_the_scratch(&scratch, &text);
    }
}

/// The scratch folder of the soldier. A sandbox can leave its variable out.
fn scratch(folders: &Folders, soldier: Option<&str>) -> Option<PathBuf> {
    let named = std::env::var_os("AGENTS_ARMY_SCRATCH").filter(|value| !value.is_empty());
    let named = named.map(PathBuf::from);
    named.or_else(|| soldier.map(|soldier| folders.scratch(soldier)))
}
