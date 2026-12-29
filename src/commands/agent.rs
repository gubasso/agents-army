//! `agent list`, `agent settings`, and `event`.

use std::io::{self, IsTerminal as _};
use std::time::Duration;

use super::{client, runtime_folder};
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

/// How long an agent waits for the answer to its event.
const LIMIT: Duration = Duration::from_secs(10);

pub fn run(command: AgentCommand) -> Result<Exit, Failure> {
    match command {
        AgentCommand::List { json } => list(json),
        AgentCommand::Settings { agent } => settings(agent),
    }
}

fn list(as_json: bool) -> Result<Exit, Failure> {
    let runtime = runtime_folder(NOT_SHOWN)?;
    match client::call(&runtime, &Request::Agents, None, NOT_SHOWN)? {
        Reply::Agents(agents) => {
            ui::agents::list(&agents, as_json)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}

fn settings(agent: String) -> Result<Exit, Failure> {
    let runtime = runtime_folder(NO_SETTINGS)?;
    match client::call(&runtime, &Request::Settings { agent }, None, NO_SETTINGS)? {
        Reply::Settings(settings) => {
            ui::agents::settings(&settings)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NO_SETTINGS)),
    }
}

pub fn event(args: &EventArgs) -> Result<Exit, Failure> {
    let is_by_hand = client::own_socket().is_none();
    let runtime = runtime_folder(NOT_KEPT)?;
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
    let reply = if is_by_hand {
        // The same settings serve an agent that no session started. It works also
        // without the service.
        let socket = client::socket_of_the_caller(&runtime);
        client::ask(&socket, &request, Some(LIMIT), NOT_KEPT).transpose()?
    } else {
        Some(client::call(&runtime, &request, Some(LIMIT), NOT_KEPT)?)
    };
    if let Some(Reply::ForTheAgent(answer)) = reply {
        ui::text(&format!("{answer}\n"))?;
    }
    Ok(Exit::Done)
}
