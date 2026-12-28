//! What the configuration says in one context.

use super::places;
use crate::adapters::folders::Folders;
use crate::config::profile::{self, Profile, agent::Agent, desktop::Desktop, terminal::Terminal};
use crate::config::{Configuration, Context, Key, Problem, Reading, unknown_key};
use crate::domain::rank::Rank;
use crate::protocol::{Answer, Configured, Exit, Failure, Reply};

const NOT_SHOWN: &str = "The configuration was not shown.";

/// The value in use of each key.
pub async fn list(folders: &Folders, context: &Context) -> Answer {
    let mut configuration = load(folders, context)?;
    must_name_profiles(folders, &configuration)?;
    places::set_the_default(folders, &mut configuration).await;
    let values = configuration.values();
    Ok(reply(configuration, values))
}

/// The value of one key: the one in use, or the one of each level.
pub async fn get(folders: &Folders, context: &Context, key: &str, all_levels: bool) -> Answer {
    let key = known_key(key)?;
    let mut configuration = load(folders, context)?;
    must_name_profiles(folders, &configuration)?;
    if key == Key::of(&places::TERMINAL) {
        places::set_the_default(folders, &mut configuration).await;
    }
    let values = if all_levels {
        configuration.every_value(&key)
    } else {
        vec![configuration.value(&key)]
    };
    Ok(reply(configuration, values))
}

/// Each value that can be read, with each mistake, the ones of the profiles
/// included.
pub async fn check(folders: &Folders, context: &Context) -> Answer {
    let mut configuration = load(folders, context)?;
    let mut problems = of_the_profiles::<Agent>(folders);
    problems.extend(of_the_profiles::<Terminal>(folders));
    problems.extend(of_the_profiles::<Desktop>(folders));
    problems.extend(missing_profiles(folders, &configuration));
    for problem in problems {
        if !configuration.problems.contains(&problem) {
            configuration.problems.push(problem);
        }
    }
    places::set_the_default(folders, &mut configuration).await;
    let values = configuration.values();
    Ok(reply(configuration, values))
}

/// The mistake of each key that names a profile, where no such one exists.
pub fn missing_profiles(folders: &Folders, configuration: &Configuration) -> Vec<Problem> {
    let mut agents = vec![vec!["agents", "default"]];
    agents.extend(Rank::ALL.map(|rank| vec!["ranks", rank.name(), "agent"]));
    let mut all: Vec<Problem> = Vec::new();
    for key in agents {
        let problem = unknown_profile::<Agent>(folders, configuration, &key);
        // Several ranks can take the value of one key.
        all.extend(problem.filter(|problem| !all.contains(problem)));
    }
    all.extend(places::missing_profiles(folders, configuration));
    all
}

fn of_the_profiles<T: Profile>(folders: &Folders) -> Vec<Problem> {
    let names = profile::names::<T>(folders);
    let all = names
        .iter()
        .filter_map(|name| profile::load::<T>(folders, name));
    all.filter_map(|loaded| loaded.content.err())
        .flatten()
        .collect()
}

/// The mistake of a key that names a profile, where no such one exists. A missing
/// agent stops only what would use it.
pub fn unknown_profile<T: Profile>(
    folders: &Folders,
    configuration: &Configuration,
    key: &[&str],
) -> Option<Problem> {
    let key = Key::of(key);
    let reading = configuration.value(&key);
    let name = reading.value.as_ref()?.as_str()?;
    if profile::load::<T>(folders, name).is_some() {
        return None;
    }
    let file = profile::file_of::<T>(folders, name).display().to_string();
    let message = format!(
        "`{}` names `{name}`, and no such profile exists",
        configuration.source(&key)
    );
    let fix = format!("name another profile, or write `{file}`");
    let origin = reading.origin.as_deref().unwrap_or(&file);
    let problem = Problem::of_everything(origin, reading.line, message, &fix);
    Some(if T::EVERYTHING_NEEDS_IT {
        problem
    } else {
        problem.of_the_users_of(&file)
    })
}

fn load(folders: &Folders, context: &Context) -> Result<Configuration, Failure> {
    Configuration::load(folders, context).map_err(|error| {
        Failure::new(
            Exit::Failed,
            "config/no-project",
            NOT_SHOWN,
            error.to_string(),
        )
        .next("Give `--project` a folder of a git repository, or use `--general`.")
    })
}

/// A mistake that stops everything ends the work that `what` names.
pub fn must_be_right(configuration: &Configuration, what: &str) -> Result<(), Failure> {
    let mut stops = configuration.problems.iter();
    let first = stops.find(|problem| problem.stops_everything());
    first.map_or(Ok(()), |problem| Err(mistake(problem, what)))
}

/// The values show only where each key has a right one, with a profile that exists.
fn must_name_profiles(folders: &Folders, configuration: &Configuration) -> Result<(), Failure> {
    must_be_right(configuration, NOT_SHOWN)?;
    let missing = missing_profiles(folders, configuration);
    let first = missing.first();
    first.map_or(Ok(()), |problem| Err(mistake(problem, NOT_SHOWN)))
}

fn mistake(problem: &Problem, what: &str) -> Failure {
    let failure = Failure::new(Exit::Configuration, "config/mistake", what, problem.text());
    failure.next("Run `agents-army doctor config`, which shows every mistake.")
}

fn known_key(text: &str) -> Result<Key, Failure> {
    let failure = |why: String| {
        let failure = Failure::new(Exit::WrongUse, "config/unknown-key", NOT_SHOWN, why);
        failure.next("Run `agents-army config options`, which shows every key.")
    };
    let key = Key::parse(text);
    let is_of_a_project = key.as_ref().is_some_and(|key| key.0[0] == "projects");
    if is_of_a_project || text.starts_with("projects.") {
        let why = format!(
            "`{text}` belongs to a section of a project, and shows as the key that it replaces"
        );
        return Err(failure(why).next("Run `agents-army config list --project <folder>`."));
    }
    let setting = key.as_ref().and_then(Key::setting);
    match (key, setting) {
        (Some(key), Some(_)) => Ok(key),
        (Some(key), None) => {
            let failure = failure(format!("`{key}` is an unknown key"));
            Err(match unknown_key(&key).near {
                Some(near) if near.setting().is_some() => {
                    failure.next(format!("Run `agents-army config get {near}`."))
                }
                _ => failure,
            })
        }
        (None, _) => Err(failure(format!("`{text}` is no key"))),
    }
}

fn reply(configuration: Configuration, values: Vec<Reading>) -> Reply {
    Reply::Config(Configured {
        project: configuration.project,
        values,
        problems: configuration.problems,
    })
}
