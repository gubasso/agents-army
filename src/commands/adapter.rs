//! The actions of the shipped terminal and desktop profiles. Each one reads one
//! JSON object from stdin and prints one. The service calls them, and no session does.

use std::io;

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::client;
use crate::adapters::action::Input;
use crate::adapters::{dwm, files, json, kitty, starts};
use crate::cli::adapter::{AdapterCommand, Dwm, Kitty};
use crate::domain::text::visible;
use crate::protocol::{Exit, Failure};
use crate::ui;

/// The most bytes that an action gets.
const LARGEST: u64 = 16 * 1024 * 1024;

pub fn run(command: AdapterCommand) -> Result<Exit, Failure> {
    // A new tab can stand in a terminal that a session started.
    let is_for_each_caller = matches!(command, AdapterCommand::Start { .. });
    if !is_for_each_caller && client::is_a_session() {
        let what = "The action did not run.";
        let why = "only the user can do this";
        return Err(Failure::new(
            Exit::Failed,
            "service/only-the-user",
            what,
            why,
        ));
    }
    let done = match command {
        AdapterCommand::Kitty(action) => match action {
            Kitty::List => kitty::list().and_then(print),
            Kitty::Open => input().and_then(|input| print(kitty::open(&input)?)),
            Kitty::Focus => input().and_then(|input| kitty::focus(&input)),
            Kitty::Close => input().and_then(|input| kitty::close(&input)),
            Kitty::Screen => input().and_then(|input| print(kitty::screen(&input)?)),
            Kitty::Type => input().and_then(|input| kitty::enter(&input)),
        },
        AdapterCommand::Dwm(action) => match action {
            Dwm::Desktops => dwm::desktops().and_then(print),
            Dwm::Place => input().and_then(|input| dwm::place(&input)),
            Dwm::Focus => input().and_then(|input| dwm::focus(&input)),
        },
        AdapterCommand::Start { in_kitty, file } => {
            Err(starts::become_the_program(&file, in_kitty))
        }
    };
    match done {
        Ok(()) => Ok(Exit::Done),
        // The program that called the action shows the text as the cause.
        Err(why) => {
            ui::message(&format!("{}\n", visible(&why)));
            Ok(Exit::Failed)
        }
    }
}

fn input<T: DeserializeOwned>() -> Result<T, String> {
    let text = files::read_up_to(io::stdin().lock(), LARGEST);
    let text = text.map_err(|error| format!("stdin cannot be read: {error}"))?;
    let input = serde_json::from_slice::<Input<T>>(&text);
    let input = input.map_err(|error| {
        let why = json::mistake(&text, &error);
        format!("stdin holds no input of the action: {why}")
    })?;
    Ok(input.content)
}

fn print(content: impl Serialize) -> Result<(), String> {
    ui::json_as_it_is(&content).map_err(|failure| failure.why)
}
