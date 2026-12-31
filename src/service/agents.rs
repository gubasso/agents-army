//! The agents that the user enabled, and their profiles.

use std::path::{Path, PathBuf};

use tokio::process::Command;

use super::Service;
use super::event::SOCKET;
use super::soldiers::failed;
use crate::adapters::action::own_file;
use crate::adapters::environment::{self, Variables};
use crate::adapters::folders::{self, Folders};
use crate::adapters::process;
use crate::config::profile::{self, agent::Agent};
use crate::config::{Configuration, Context, Key, Problem, nearest};
use crate::domain::enabled::{Enabled, Surroundings};
use crate::domain::rank::Rank;
use crate::domain::soldier::Soldier;
use crate::domain::text::visible;
use crate::protocol::{Answer, Exit, Failure, ListedAgent, Reply};

/// The agent of a new soldier: the one that the caller asks for, or else the one of
/// its rank.
pub fn choose(
    folders: &Folders,
    configuration: &Configuration,
    rank: Rank,
    asked: Option<&str>,
    what: &str,
) -> Result<Enabled, Failure> {
    let key = ["ranks", rank.name(), "agent"];
    if asked.is_none()
        && let Some(problem) = unknown_agent(configuration, &key)
    {
        return Err(wrong(&problem, what));
    }
    let id = asked
        .map(str::to_owned)
        .or_else(|| configuration.text(&key));
    let enabled = with_the_id(configuration, &id.unwrap_or_default(), what)?;
    let missing = missing_profile(folders, configuration, &enabled);
    missing.map_or(Ok(enabled), |problem| Err(wrong(&problem, what)))
}

/// The entry of `agents.list` with this id. A soldier that keeps an id finds its
/// present command here.
pub fn with_the_id(
    configuration: &Configuration,
    id: &str,
    what: &str,
) -> Result<Enabled, Failure> {
    let mut all = configuration.agents().unwrap_or_default();
    let place = all.iter().position(|one| one.id == id);
    place.map(|place| all.swap_remove(place)).ok_or_else(|| {
        let why = format!(
            "no agent in `agents.list` has the id `{}`. The enabled ones: {}",
            visible(id),
            ids(configuration)
        );
        let failure = Failure::new(Exit::Failed, "agents/unknown", what, why);
        failure.next("Name one of them, or add an entry with this id to `agents.list`.")
    })
}

fn ids(configuration: &Configuration) -> String {
    let all = configuration.agents().unwrap_or_default().into_iter();
    all.map(|one| one.id).collect::<Vec<_>>().join(", ")
}

/// The profile of an agent, or its first mistake.
pub fn profile_of(
    folders: &Folders,
    configuration: &Configuration,
    enabled: &Enabled,
    what: &str,
) -> Result<Agent, Failure> {
    let Some(loaded) = profile::load::<Agent>(folders, enabled.profile()) else {
        let problem = no_profile(folders, configuration, enabled);
        return Err(wrong(&problem, what));
    };
    loaded.content.map_err(|problems| {
        problems.first().map_or_else(
            || {
                let why = format!("the profile `{}` is wrong", loaded.name);
                Failure::new(Exit::Configuration, "agents/mistake", what, why)
            },
            |problem| wrong(problem, what),
        )
    })
}

fn wrong(problem: &Problem, what: &str) -> Failure {
    let why = problem.text();
    let failure = Failure::new(Exit::Configuration, "agents/mistake", what, why);
    failure.next(problem.next.clone())
}

/// The mistake of each key that names an agent that the user did not enable, and of
/// each entry with no profile.
pub fn missing(folders: &Folders, configuration: &Configuration) -> Vec<Problem> {
    let mut keys = vec![vec!["agents", "default"]];
    keys.extend(Rank::ALL.map(|rank| vec!["ranks", rank.name(), "agent"]));
    let mut all: Vec<Problem> = Vec::new();
    for key in keys {
        let problem = unknown_agent(configuration, &key);
        // Several ranks can take the value of one key.
        all.extend(problem.filter(|problem| !all.contains(problem)));
    }
    let entries = configuration.agents().unwrap_or_default();
    let of_entries = entries
        .iter()
        .filter_map(|one| missing_profile(folders, configuration, one));
    all.extend(of_entries);
    all
}

/// The mistake of a key that names an agent outside the list. It stops only what
/// takes its agent from this key.
fn unknown_agent(configuration: &Configuration, key: &[&str]) -> Option<Problem> {
    let enabled = configuration.agents()?;
    let key = Key::of(key);
    let reading = configuration.value(&key);
    let id = reading.value.as_ref()?.as_str()?;
    if enabled.iter().any(|one| one.id == id) {
        return None;
    }
    let source = configuration.source(&key).to_string();
    let message = format!(
        "`{source}` names `{id}`, which is no agent in `agents.list`. The enabled ones: {}",
        ids(configuration)
    );
    let fix = format!("name one of them, or add an entry with the id `{id}` to `agents.list`");
    let origin = reading.origin.as_deref().unwrap_or_default();
    let problem = Problem::of_everything(origin, reading.line, message, &fix);
    Some(problem.of_the_users_of(&source))
}

fn missing_profile(
    folders: &Folders,
    configuration: &Configuration,
    enabled: &Enabled,
) -> Option<Problem> {
    let is_there = profile::load::<Agent>(folders, enabled.profile()).is_some();
    (!is_there).then(|| no_profile(folders, configuration, enabled))
}

fn no_profile(folders: &Folders, configuration: &Configuration, enabled: &Enabled) -> Problem {
    let name = enabled.profile();
    let file = profile::file_of::<Agent>(folders, name);
    let file = file.display().to_string();
    let message = format!(
        "the entry `{}` of `agents.list` has the profile `{name}`, and no such profile exists",
        enabled.id
    );
    let fix = format!("name another one with `profile`, or write `{file}`");
    let (origin, line) = configuration.place_of_the_agent(&enabled.id);
    Problem::of_everything(origin, line, message, &fix).of_the_users_of(&file)
}

/// Each enabled agent in the order of the list, and then each profile that no entry
/// has. One with a mistake stays in the list.
pub fn list(service: &Service) -> Answer {
    let folders = &service.folders;
    let soldiers = service.soldiers.all();
    let soldiers = soldiers.map_err(|error| failed(NOT_SHOWN, &error))?;
    let configuration = general(folders, NOT_SHOWN)?;
    let enabled = configuration.agents().unwrap_or_default();
    let entry = |name: &str, own: Option<&Enabled>, profile: &str| {
        let mut live = soldiers.iter().filter(|soldier| soldier.is_live());
        let loaded = profile::load::<Agent>(folders, profile);
        let file = loaded.as_ref().and_then(|loaded| loaded.file.clone());
        let (cannot, problems) = match loaded.map(|loaded| loaded.content) {
            Some(Ok(agent)) => (agent.cannot, Vec::new()),
            Some(Err(problems)) => (Vec::new(), problems),
            None => (Vec::new(), Vec::new()),
        };
        ListedAgent {
            in_use: live.any(|soldier| match own {
                Some(_) => soldier.agent == name,
                // No entry has it any more, and a soldier can still run with it.
                None => soldier.profile == profile,
            }),
            name: name.to_owned(),
            command: own.map(|own| own.command.clone()),
            args: own.map_or_default(|own| own.args.clone()),
            profile: profile.to_owned(),
            file,
            cannot,
            problems,
        }
    };
    let of_the_list = enabled.iter().map(|one| {
        let mut entry = entry(&one.id, Some(one), one.profile());
        let missing = missing_profile(folders, &configuration, one);
        entry.problems.extend(missing);
        entry
    });
    let names = profile::names::<Agent>(folders);
    let others = names
        .iter()
        .filter(|name| enabled.iter().all(|one| one.profile() != *name));
    let others = others.map(|name| entry(name, None, name));
    Ok(Reply::Agents(of_the_list.chain(others).collect()))
}

/// The configuration with no project, which holds the whole list.
fn general(folders: &Folders, what: &str) -> Result<Configuration, Failure> {
    Configuration::load(folders, &Context::General)
        .map_err(|error| Failure::new(Exit::Failed, "agents/list", what, error.to_string()))
}

const NOT_SHOWN: &str = "The agents were not shown.";

/// The settings in the profile of an agent. `name` is the id of an entry, or the
/// name of a profile. It changes no file.
pub fn settings(folders: &Folders, name: &str) -> Answer {
    let what = "The settings were not shown.";
    let failure = |code: &str, why: String| Failure::new(Exit::Failed, code, what, why);
    let shown = visible(name);
    let enabled = general(folders, what)?.agents().unwrap_or_default();
    let own = enabled.iter().find(|one| one.id == name);
    let own = own.map_or(name, Enabled::profile);
    let loaded = profile::is_name(own)
        .then(|| profile::load::<Agent>(folders, own))
        .flatten();
    let loaded = loaded.ok_or_else(|| {
        let mut names = profile::names::<Agent>(folders);
        names.extend(enabled.iter().map(|one| one.id.clone()));
        let why = format!("no agent and no profile has the name `{shown}`");
        let failure = failure("agents/unknown", why);
        failure.next(
            nearest(&names, name)
                .filter(|near| *near != name)
                .map_or_else(
                    || "Run `agents-army agent list`, which shows each agent.".to_owned(),
                    |near| format!("Use `{near}`, if you mean that agent."),
                ),
        )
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

/// The command of an entry for one process of a soldier. An agent with no soldier
/// has none of the folders that such a command can name.
pub fn command_of(
    service: &Service,
    enabled: &Enabled,
    soldier: Option<&Soldier>,
    what: &str,
) -> Result<Vec<String>, Failure> {
    if soldier.is_none() && enabled.needs_a_soldier() {
        let id = &enabled.id;
        let why = format!("the command of the agent `{id}` names a folder of a soldier");
        return Err(Failure::new(Exit::Failed, "agents/no-soldier", what, why));
    }
    let home = service.folders.home.display().to_string();
    around(service, soldier, what, |around| {
        enabled.words(around, &home)
    })
}

/// The arguments of the user for one process of a soldier.
pub fn arguments_of(
    service: &Service,
    enabled: &Enabled,
    soldier: &Soldier,
    what: &str,
) -> Result<Vec<String>, Failure> {
    around(service, Some(soldier), what, |around| {
        enabled.arguments(around)
    })
}

/// Fill words with the folders of a soldier.
fn around(
    service: &Service,
    soldier: Option<&Soldier>,
    what: &str,
    fill: impl FnOnce(&Surroundings<'_>) -> Vec<String>,
) -> Result<Vec<String>, Failure> {
    let own = own_file().map_err(|error| {
        let why = format!("the file of this program is not known: {error}");
        Failure::new(Exit::Failed, "soldiers/program", what, why).next("Start the service again.")
    })?;
    let text = |path: &Path| path.display().to_string();
    let socket = soldier.map(|soldier| service.soldiers.socket_of(soldier));
    let scratch = soldier.map(|soldier| service.folders.scratch(soldier.name.as_str()));
    Ok(fill(&Surroundings {
        dir: &soldier.map_or_else(String::new, |soldier| text(&soldier.dir)),
        socket_dir: &socket
            .as_deref()
            .map_or_else(String::new, |own| text(folder_of(own))),
        scratch: &scratch.as_deref().map_or_else(String::new, text),
        program: &text(&own),
    }))
}

fn folder_of(socket: &Path) -> &Path {
    socket.parent().unwrap_or(socket)
}

/// The variables that name the places of a soldier to each of its processes.
pub fn places_of(service: &Service, soldier: &Soldier) -> [(String, String); 3] {
    let socket = service.soldiers.socket_of(soldier);
    let scratch = service.folders.scratch(soldier.name.as_str());
    [
        (SOCKET, &*socket),
        ("AGENTS_ARMY_SOCKET_DIR", folder_of(&socket)),
        ("AGENTS_ARMY_SCRATCH", &scratch),
    ]
    .map(|(name, path)| (name.to_owned(), path.display().to_string()))
}

/// The process of a command that asks an agent or tells it something, beside its
/// soldier. It works in the folder of the state, because in a project the agent would
/// read the configuration of that project.
pub fn beside_a_soldier(
    service: &Service,
    agent: &str,
    soldier: Option<&Soldier>,
    command: &[String],
    mut env: Variables,
) -> Result<Command, Failure> {
    environment::remove_the_marks_of_a_wrapper(&mut env);
    let program = find_program(agent, &command[0], &env, "The command did not start.")?;
    // With a socket, the process is no agent that the user started by hand.
    if let Some(soldier) = soldier {
        env.extend(places_of(service, soldier));
    } else {
        let socket = folders::user_socket(&folders::runtime().unwrap_or_default());
        env.insert(SOCKET.to_owned(), socket.display().to_string());
    }
    let mut start = Command::new(program);
    start.args(&command[1..]).env_clear().envs(env);
    start.current_dir(&service.folders.state);
    Ok(start)
}

/// The file of the program that starts an agent, as a login shell finds it.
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
