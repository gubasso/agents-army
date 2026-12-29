//! `rules show`.

use super::client;
use super::config::context_of_the_folder;
use crate::cli::rules::RulesCommand;
use crate::protocol::{Exit, Failure, Reply, Request};
use crate::ui;

const NOT_SHOWN: &str = "The rules were not shown.";

pub fn run(command: RulesCommand) -> Result<Exit, Failure> {
    let RulesCommand::Show {
        rank,
        project,
        json,
    } = command;
    let socket = client::socket_of_the_caller(NOT_SHOWN)?;
    let next = "Go to a folder that exists, or give one with `--project`.";
    let context = context_of_the_folder(project, NOT_SHOWN, next)?;
    let request = Request::Rules { rank, context };
    match client::call(&socket, &request, None, NOT_SHOWN)? {
        Reply::Rules(rules) => {
            ui::rules::show(&rules, json)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}
