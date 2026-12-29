//! `message wait`, which stays in the background until a text is there.

use std::time::Duration;

use super::client;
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
        }
        if agent.comes_within(PAUSE) {
            return Ok(Exit::Done);
        }
    }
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

fn not_printed(error: &std::io::Error) -> Failure {
    let what = "The text was not printed.";
    Failure::new(Exit::Failed, "program/output", what, error.to_string())
        .next("Read it with `agents-army message list`.")
}
