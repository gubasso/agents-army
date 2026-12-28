//! `doctor config`.

use std::time::Duration;

use super::client;
use super::config::context_of;
use crate::adapters::folders::{self, Folders};
use crate::cli::doctor::DoctorCommand;
use crate::protocol::{Ask, Exit, Failure, Reply, Request};
use crate::{service, ui};

/// How long the check waits for a service that hangs.
const LIMIT: Duration = Duration::from_secs(2);

const NOT_CHECKED: &str = "The configuration was not checked.";

pub fn run(command: DoctorCommand) -> Result<Exit, Failure> {
    let DoctorCommand::Config { context, json } = command;
    let context = context_of(context)?;
    let request = Request::Config {
        context: context.clone(),
        ask: Ask::Check,
    };
    // The values in use are the ones of the service. Where it gives no answer,
    // the check reads the same files itself.
    let answer = folders::runtime()
        .and_then(|runtime| {
            let socket = client::socket_of_the_caller(&runtime);
            client::ask(&socket, &request, Some(LIMIT), NOT_CHECKED)
        })
        .filter(|answer| !matches!(answer, Err(failure) if *failure.code == *client::NO_ANSWER));
    let answer = match answer {
        Some(answer) => answer,
        None => service::check_configuration(&find_folders()?, &context),
    };
    let Reply::Config(values) = answer? else {
        return Err(client::wrong_answer(NOT_CHECKED));
    };
    ui::config::check(&values, json)?;
    Ok(if values.problems.is_empty() {
        Exit::Done
    } else {
        Exit::Configuration
    })
}

fn find_folders() -> Result<Folders, Failure> {
    Folders::find().map_err(|error| {
        Failure::new(
            Exit::Failed,
            "program/no-home",
            NOT_CHECKED,
            error.to_string(),
        )
        .next("Set `HOME`.")
    })
}
