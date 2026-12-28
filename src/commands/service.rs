//! `service run`.

use super::runtime_folder;
use crate::adapters::folders::Folders;
use crate::cli::service::ServiceCommand;
use crate::protocol::{Exit, Failure};
use crate::service;

const NOT_STARTED: &str = "The service did not start.";

pub fn run(command: &ServiceCommand) -> Result<Exit, Failure> {
    match command {
        ServiceCommand::Run => {
            let runtime = runtime_folder(NOT_STARTED)?;
            let folders = Folders::find().map_err(|error| {
                let why = error.to_string();
                Failure::new(Exit::Failed, "program/no-home", NOT_STARTED, why).next("Set `HOME`.")
            })?;
            service::run(&folders, &runtime)?;
            Ok(Exit::Done)
        }
    }
}
