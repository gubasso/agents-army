//! `pending`.

use super::client;
use crate::adapters::clock;
use crate::cli::pending::PendingArgs;
use crate::protocol::{Exit, Failure, Reply, Request};
use crate::ui;

const NOT_SHOWN: &str = "The items were not shown.";

pub fn run(args: &PendingArgs) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_SHOWN)?;
    match client::call(&socket, &Request::Pending, None, NOT_SHOWN)? {
        Reply::Items(items) => {
            ui::items::list(&items, args.json, clock::local)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}
