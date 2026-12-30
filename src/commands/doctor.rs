//! `doctor agents`, `doctor config`, and `doctor service`.

mod of_the_service;

use std::time::Duration;

use super::client;
use super::config::context_of;
use crate::adapters::folders::Folders;
use crate::cli::config::ContextArgs;
use crate::cli::doctor::DoctorCommand;
use crate::domain::check::{Check, HostCheck, HostLook, Verdict};
use crate::protocol::{Ask, Exit, Failure, Reply, Request};
use crate::{service, ui};

/// How long the check waits for a service that hangs.
const LIMIT: Duration = Duration::from_secs(10);

/// How long the service can take for its looks at the host. The login shell comes first,
/// and then all agents at the same time, and each look has 10 seconds.
const LIMIT_OF_THE_LOOKS: Duration = Duration::from_secs(30);

const NOT_CHECKED: &str = "The configuration was not checked.";

const NO_LOOK: &str = "The host was not checked.";

pub fn run(command: DoctorCommand) -> Result<Exit, Failure> {
    match command {
        DoctorCommand::Agents { json } => agents(json),
        DoctorCommand::Config { context, json } => config(context, json),
        DoctorCommand::Service { json } => of_the_service::run(json),
    }
}

fn agents(as_json: bool) -> Result<Exit, Failure> {
    let waits = "The command waits for your login shell and for the version of each agent.\n";
    show(&look(HostLook::Agents, waits)?, as_json)
}

/// The checks of a look at the host. The service looks, and the command looks itself
/// only where no service answers. `waits` tells the user what takes long.
fn look(what: HostLook, waits: &str) -> Result<Vec<Check>, Failure> {
    let checks = match checks_of_the_service(what, waits) {
        Ok(checks) => checks,
        Err(why) => {
            let folders = find_folders(NO_LOOK)?;
            let is_inside = client::own_socket().is_some();
            let own = || service::check_the_host(&folders, what, why, is_inside);
            client::after_the_silence(|| ui::message(waits), own)?
        }
    };
    Ok(checks.into_iter().map(Check::from).collect())
}

fn show(checks: &[Check], as_json: bool) -> Result<Exit, Failure> {
    ui::checks::list(checks, as_json)?;
    Ok(match Verdict::of(checks) {
        Verdict::Well => Exit::Done,
        Verdict::Configuration => Exit::Configuration,
        Verdict::Problem => Exit::Failed,
    })
}

/// The checks that the service made, or why it gave none. The first question needs no
/// look at the host, so it finds a service that hangs.
fn checks_of_the_service(what: HostLook, waits: &str) -> Result<Vec<HostCheck>, String> {
    let socket = client::socket_of_the_caller(NO_LOOK).map_err(|failure| failure.why)?;
    let ask = |request: &Request, limit| {
        let answer = client::call_once(&socket, request, Some(limit), NO_LOOK);
        answer.map_err(|failure| failure.why)
    };
    let _ = ask(&Request::Agents, LIMIT)?;
    let look = || ask(&Request::Look(what), LIMIT_OF_THE_LOOKS);
    match client::after_the_silence(|| ui::message(waits), look)? {
        Reply::HostChecks(checks) => Ok(checks),
        _ => Err(client::wrong_answer(NO_LOOK).why),
    }
}

fn config(context: ContextArgs, json: bool) -> Result<Exit, Failure> {
    let context = context_of(context)?;
    let request = Request::Config {
        context: context.clone(),
        ask: Ask::Check,
    };
    // The values in use are the ones of the service. Where it gives no answer,
    // the check reads the same files itself.
    let answer = client::socket_of_the_caller(NOT_CHECKED)
        .ok()
        .and_then(|socket| client::ask(&socket, &request, Some(LIMIT), NOT_CHECKED))
        .filter(|answer| !matches!(answer, Err(failure) if *failure.code == *client::NO_ANSWER));
    let answer = match answer {
        Some(answer) => answer,
        None => service::check_configuration(&find_folders(NOT_CHECKED)?, &context),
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

fn find_folders(what: &str) -> Result<Folders, Failure> {
    Folders::find().map_err(|error| {
        Failure::new(Exit::Failed, "program/no-home", what, error.to_string()).next("Set `HOME`.")
    })
}
