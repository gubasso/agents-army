//! `message wait`, which stays in the background until a text is there.

use std::io::{Error, ErrorKind};
use std::path::Path;
use std::time::Duration;

use super::client;
use crate::adapters::folders;
use crate::adapters::processes::{self, EndOf};
use crate::adapters::socket::LongCall;
use crate::protocol::{Answer, Exit, Failure, Receipt, Reply, Request, decode, encode};
use crate::ui;

/// The pause between two tries to reach the service.
const PAUSE: Duration = Duration::from_secs(1);

/// Wait for a text, print it, and end with this code.
pub fn run(code: u8) -> Result<Exit, Failure> {
    let Some(socket) = client::own_socket() else {
        return Ok(Exit::Done);
    };
    let Some(agent) = processes::outermost_with(client::SOCKET, &socket).and_then(EndOf::process)
    else {
        return Ok(Exit::Done);
    };
    loop {
        // Each failure of the service can go away, for example with a restart.
        if let Ok(mut call) = LongCall::start(&socket, &request()?) {
            if agent.comes_before(&call) {
                return Ok(Exit::Done);
            }
            match call.answer().map(|line| decode::<Answer>(&line)) {
                Ok(Ok(Ok(Reply::Nothing))) => return Ok(Exit::Done),
                Ok(Ok(Ok(Reply::ForTheAgent(text)))) => {
                    return print(&mut call, &agent, &text, code);
                }
                _ => {}
            }
        } else if knows_no_such_session(&agent, &socket)? {
            return Ok(Exit::Done);
        }
        if agent.comes_within(PAUSE) {
            return Ok(Exit::Done);
        }
    }
}

/// Whether the service runs and has no socket for this session. An agent can outlive its
/// session, and no text comes for it then.
fn knows_no_such_session(agent: &EndOf, own: &Path) -> Result<bool, Failure> {
    let Some(runtime) = folders::runtime() else {
        return Ok(false);
    };
    // The service opens the socket of the user as the last one, so its answer there tells
    // that the one of each session is open.
    let Ok(mut call) = LongCall::start(&folders::user_socket(&runtime), &request()?) else {
        return Ok(false);
    };
    let answers = !agent.comes_before(&call)
        && call
            .answer()
            .is_ok_and(|line| decode::<Answer>(&line).is_ok());
    // Each other error, such as a full queue, tells nothing about the session.
    let has_no_listener = |error: &Error| {
        matches!(
            error.kind(),
            ErrorKind::NotFound | ErrorKind::ConnectionRefused
        )
    };
    Ok(answers
        && LongCall::start(own, &request()?)
            .err()
            .is_some_and(|error| has_no_listener(&error)))
}

fn request() -> Result<Vec<u8>, Failure> {
    encode(&Request::Wait).map_err(|error| not_printed(&error.into()))
}

fn print(call: &mut LongCall, agent: &EndOf, text: &str, code: u8) -> Result<Exit, Failure> {
    let printed = if agent.comes_within(Duration::ZERO) {
        Ok(false)
    } else {
        ui::text_for_a_reader(text)
    };
    let receipt = if matches!(printed, Ok(true)) {
        Receipt::Printed
    } else {
        Receipt::NotPrinted
    };
    // Without the receipt, the service names the text to the agent once more.
    let _ = encode(&receipt).map(|line| call.say(&line));
    match printed {
        Ok(true) => Ok(Exit::Chosen(code)),
        Ok(false) => Ok(Exit::Done),
        Err(error) => Err(not_printed(&error)),
    }
}

fn not_printed(error: &Error) -> Failure {
    let what = "The text was not printed.";
    Failure::new(Exit::Failed, "program/output", what, error.to_string())
        .next("Read it with `agents-army message list`.")
}
