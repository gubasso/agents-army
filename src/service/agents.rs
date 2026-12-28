//! The agent profiles that exist now.

use std::path::PathBuf;

use super::Service;
use super::sessions::failed;
use crate::adapters::environment::Variables;
use crate::adapters::folders::Folders;
use crate::adapters::process;
use crate::config::profile::{self, agent::Agent};
use crate::config::{Problem, nearest};
use crate::domain::text::visible;
use crate::protocol::{Answer, Exit, Failure, ListedAgent, Reply};

/// Every profile. One with a mistake stays in the list.
pub fn list(service: &Service) -> Answer {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The agents were not shown.", &error))?;
    let is_used = |name: &str| {
        let mut live = sessions.iter().filter(|session| session.is_live());
        live.any(|session| session.agent == name)
    };
    let names = profile::names::<Agent>(&service.folders);
    let all = names.iter().filter_map(|name| {
        let loaded = profile::load::<Agent>(&service.folders, name)?;
        let (cannot, problems) = match loaded.content {
            Ok(agent) => (agent.cannot, Vec::new()),
            Err(problems) => (Vec::new(), problems),
        };
        Some(ListedAgent {
            in_use: is_used(name),
            name: loaded.name,
            file: loaded.file,
            cannot,
            problems,
        })
    });
    Ok(Reply::Agents(all.collect()))
}

/// The settings in the profile of an agent. It changes no file.
pub fn settings(folders: &Folders, name: &str) -> Answer {
    let failure = |code: &str, why: String| {
        Failure::new(Exit::Failed, code, "The settings were not shown.", why)
    };
    let shown = visible(name);
    let is_name = profile::is_name(name);
    let loaded = is_name
        .then(|| profile::load::<Agent>(folders, name))
        .flatten();
    let loaded = loaded.ok_or_else(|| {
        let names = profile::names::<Agent>(folders);
        let failure = failure("agents/unknown", format!("no agent has the name `{shown}`"));
        failure.next(nearest(&names, name).map_or_else(
            || "Run `agents-army agent list`, which shows each agent.".to_owned(),
            |near| format!("Use `{near}`, if you mean that agent."),
        ))
    })?;
    let profile = loaded.content.map_err(|problems| {
        let texts: Vec<String> = problems.iter().map(Problem::text).collect();
        let next = problems.into_iter().next().map(|problem| problem.next);
        failure("agents/mistake", texts.join(", ")).next(next.unwrap_or_default())
    })?;
    let settings = profile.settings.ok_or_else(|| {
        let why = format!("the profile of `{shown}` has no `settings`");
        failure("agents/no-settings", why).next(
            "Look in the documentation of the agent for a way to run `agents-army event` at each \
             event.",
        )
    })?;
    Ok(Reply::Settings(settings))
}

/// The file of a program that the profile of an agent names, as a login shell
/// finds it.
pub fn find_program(
    agent: &str,
    program: &str,
    variables: &Variables,
    what: &str,
) -> Result<PathBuf, Failure> {
    let path = variables.get("PATH").map_or("", String::as_str);
    process::find_program(program, path).ok_or_else(|| {
        let where_it_is_not = if program.contains('/') {
            "is no full path of a program that this user can start"
        } else {
            "is not on the `PATH` of a login shell"
        };
        let why = format!("the program `{program}` of the agent `{agent}` {where_it_is_not}");
        Failure::new(Exit::Failed, "agents/no-program", what, why)
            .next(format!("Install `{program}`, or choose another agent."))
    })
}
