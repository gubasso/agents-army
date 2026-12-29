//! `doctor agents`, `doctor config`, and `doctor service`.

mod of_the_service;

use std::time::Duration;

use super::client;
use super::config::context_of;
use crate::adapters::folders::Folders;
use crate::cli::config::ContextArgs;
use crate::cli::doctor::DoctorCommand;
use crate::domain::check::{Check, Verdict};
use crate::protocol::{Ask, Exit, Failure, Reply, Request};
use crate::service::InUse;
use crate::{service, ui};

/// How long the check waits for a service that hangs.
const LIMIT: Duration = Duration::from_secs(10);

const NOT_CHECKED: &str = "The configuration was not checked.";

const NO_AGENTS: &str = "The agents were not checked.";

pub fn run(command: DoctorCommand) -> Result<Exit, Failure> {
    match command {
        DoctorCommand::Agents { json } => agents(json),
        DoctorCommand::Config { context, json } => config(context, json),
        DoctorCommand::Service { json } => of_the_service::run(json),
    }
}

fn agents(as_json: bool) -> Result<Exit, Failure> {
    let folders = find_folders(NO_AGENTS)?;
    let checks = service::check_agents(&folders, agents_of_the_sessions())?;
    show(&checks, as_json)
}

fn show(checks: &[Check], as_json: bool) -> Result<Exit, Failure> {
    ui::checks::list(checks, as_json)?;
    Ok(match Verdict::of(checks) {
        Verdict::Well => Exit::Done,
        Verdict::Configuration => Exit::Configuration,
        Verdict::Problem => Exit::Failed,
    })
}

/// What the live sessions use, or why nobody knows it.
fn agents_of_the_sessions() -> Result<InUse, String> {
    let socket = client::socket_of_the_caller(NO_AGENTS).map_err(|failure| failure.why)?;
    let request = Request::List {
        live: true,
        dir: None,
    };
    let ask = |request: &Request| {
        let answer = client::call_once(&socket, request, Some(LIMIT), NO_AGENTS);
        answer.map_err(|failure| failure.why)
    };
    let (Reply::Sessions(sessions), Reply::Agents(agents)) =
        (ask(&request)?, ask(&Request::Agents)?)
    else {
        return Err(client::wrong_answer(NO_AGENTS).why);
    };
    // An agent without a rank belongs to no session.
    let own = sessions.into_iter().filter(|one| one.rank.is_some());
    let alone = agents
        .into_iter()
        .filter(|one| one.command.is_none() && one.in_use);
    Ok(InUse {
        ids: own.map(|session| session.agent).collect(),
        profiles: alone.map(|one| one.profile).collect(),
    })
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
