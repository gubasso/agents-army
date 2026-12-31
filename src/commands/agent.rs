//! `agent list`, `agent settings`, and `event`.

use std::io::{self, IsTerminal as _};
use std::time::Duration;

use super::client;
use crate::adapters::files;
use crate::cli::agent::{AgentCommand, EventArgs};
use crate::protocol::{Exit, Failure, Reply, Request};
use crate::ui;

const NOT_SHOWN: &str = "The agents were not shown.";
const NOT_KEPT: &str = "The event was not kept.";

const NO_SETTINGS: &str = "The settings were not shown.";

/// The most bytes of an event that the service reads. The text of an edit can be
/// long.
const LONGEST: u64 = 16 * 1024 * 1024;

/// How long the text of an event can take to its end.
const TEXT_LIMIT: Duration = Duration::from_secs(5);

pub fn run(command: AgentCommand) -> Result<Exit, Failure> {
    match command {
        AgentCommand::List { json } => list(json),
        AgentCommand::Settings { agent } => settings(agent),
    }
}

fn list(as_json: bool) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_SHOWN)?;
    match client::call(&socket, &Request::Agents, NOT_SHOWN)? {
        Reply::Agents(agents) => {
            ui::agents::list(&agents, as_json)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}

fn settings(agent: String) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NO_SETTINGS)?;
    match client::call(&socket, &Request::Settings { agent }, NO_SETTINGS)? {
        Reply::Settings(settings) => {
            ui::agents::settings(&settings)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NO_SETTINGS)),
    }
}

/// How long the event of an agent that is no soldier waits for a service that hangs.
const OF_ANOTHER_AGENT: Duration = Duration::from_secs(1);

// SATISFIES service:missing-service-is-named
pub fn event(args: &EventArgs) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_KEPT)?;
    // The event counts also where nobody can read its text.
    let text = if io::stdin().is_terminal() {
        Vec::new()
    } else {
        files::take_all(io::stdin(), LONGEST, TEXT_LIMIT).unwrap_or_default()
    };
    let request = Request::Event {
        kind: args.kind,
        text: String::from_utf8_lossy(&text).into_owned(),
    };
    // The answer comes after a look for a tab, and the texts for the agent come with it.
    let reply = if client::own_socket().is_some() {
        client::call(&socket, &request, NOT_KEPT)?
    } else {
        // An agent that is no soldier works without the program.
        match client::ask_in_passing(&socket, &request, OF_ANOTHER_AGENT, NOT_KEPT) {
            Ok(answer) => answer?,
            Err(why) => {
                ui::warn(&[format!("{NOT_KEPT} {why}.")]);
                return Ok(Exit::Done);
            }
        }
    };
    let (answer, warning) = match reply {
        Reply::ForTheAgent(answer) => (Some(answer), None),
        Reply::Warned { text, warning } => (text, Some(warning)),
        _ => (None, None),
    };
    // The agent gets its text also where nobody reads stderr.
    if let Some(answer) = answer {
        ui::text(&format!("{answer}\n"))?;
    }
    ui::warn(warning.as_slice());
    Ok(Exit::Done)
}
