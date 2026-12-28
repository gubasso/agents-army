//! `agent list` and `event`.

use std::io::{self, IsTerminal as _};
use std::time::Duration;

use super::{client, runtime_folder};
use crate::adapters::files;
use crate::cli::agent::{AgentCommand, EventArgs};
use crate::protocol::{Exit, Failure, Reply, Request};
use crate::ui;

const NOT_SHOWN: &str = "The agents were not shown.";
const NOT_KEPT: &str = "The event was not kept.";

/// How long an agent waits for the answer to its event.
const LIMIT: Duration = Duration::from_secs(10);

pub fn run(command: &AgentCommand) -> Result<Exit, Failure> {
    let AgentCommand::List { json } = command;
    let runtime = runtime_folder(NOT_SHOWN)?;
    match client::call(&runtime, &Request::Agents, None, NOT_SHOWN)? {
        Reply::Agents(agents) => {
            ui::agents::list(&agents, *json)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}

pub fn event(args: &EventArgs) -> Result<Exit, Failure> {
    let is_by_hand = client::own_socket().is_none();
    let runtime = runtime_folder(NOT_KEPT)?;
    let text = if io::stdin().is_terminal() {
        Vec::new()
    } else {
        files::read_up_to(io::stdin().lock(), files::BY_HAND).map_err(|error| {
            let why = format!("the text of the event cannot be read: {error}");
            Failure::new(Exit::Failed, "agents/event", NOT_KEPT, why)
        })?
    };
    let request = Request::Event {
        kind: args.kind,
        text: String::from_utf8_lossy(&text).into_owned(),
    };
    if is_by_hand {
        // The same settings serve an agent that no session started. It works also
        // without the service.
        let socket = client::socket_of_the_caller(&runtime);
        client::ask(&socket, &request, Some(LIMIT), NOT_KEPT).transpose()?;
    } else {
        client::call(&runtime, &request, Some(LIMIT), NOT_KEPT)?;
    }
    Ok(Exit::Done)
}
