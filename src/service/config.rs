//! What the configuration says in one context.

use std::path::{Path, PathBuf};

use super::agents;
use super::places::{self, Silent};
use crate::adapters::folders::Folders;
use crate::adapters::project::wrong_pointer;
use crate::config::profile::{self, Profile, agent::Agent, desktop::Desktop, terminal::Terminal};
use crate::config::{
    Configuration, Context, Key, Problem, Reading, conflicts_in_named_projects, unknown_key,
};
use crate::domain::path_pattern::PathPattern;
use crate::domain::text::visible;
use crate::protocol::{Answer, Configured, Exit, Failure, Reply};

/// The key of the home of the general.
const HOME: [&str; 2] = ["general", "home"];

const NOT_SHOWN: &str = "The configuration was not shown.";

/// The value in use of each key.
pub async fn list(folders: &Folders, context: &Context) -> Answer {
    let mut configuration = load(folders, context)?;
    must_be_complete(folders, &configuration)?;
    let silent = places::set_the_default(folders, &mut configuration).await;
    let values = configuration.values();
    Ok(reply(configuration, values, silent.as_ref()))
}

/// The value of one key: the one in use, or the one of each level.
pub async fn get(folders: &Folders, context: &Context, key: &str, all_levels: bool) -> Answer {
    let key = known_key(key)?;
    let mut configuration = load(folders, context)?;
    must_be_complete(folders, &configuration)?;
    let silent = if key == Key::of(&places::TERMINAL) {
        places::set_the_default(folders, &mut configuration).await
    } else {
        None
    };
    let values = if all_levels {
        configuration.every_value(&key)
    } else {
        vec![configuration.value(&key)]
    };
    Ok(reply(configuration, values, silent.as_ref()))
}

/// Each value that can be read, with each mistake, the ones of the profiles and of the
/// projects that a rule file names included.
pub async fn check(folders: &Folders, context: &Context) -> Answer {
    let mut configuration = load(folders, context)?;
    let mut problems = conflicts_in_named_projects(folders);
    problems.extend(of_the_profiles::<Agent>(folders));
    problems.extend(of_the_profiles::<Terminal>(folders));
    problems.extend(of_the_profiles::<Desktop>(folders));
    problems.extend(missing(folders, &configuration));
    problems.extend(wrong_home(folders, &configuration));
    for problem in problems {
        if !configuration.problems.contains(&problem) {
            configuration.problems.push(problem);
        }
    }
    let silent = places::set_the_default(folders, &mut configuration).await;
    let values = configuration.values();
    Ok(reply(configuration, values, silent.as_ref()))
}

/// The mistake of each key that names an agent or a profile that does not exist, and
/// of each agent with no profile.
pub fn missing(folders: &Folders, configuration: &Configuration) -> Vec<Problem> {
    let mut all = agents::missing(folders, configuration);
    all.extend(places::missing_profiles(folders, configuration));
    all
}

/// The folder in `general.home`.
pub fn home_in(folders: &Folders, configuration: &Configuration) -> PathBuf {
    let user = folders.home.display().to_string();
    let named = configuration.text(&HOME);
    let named = named.and_then(|path| PathPattern::parse(&path).ok());
    named.map_or_else(
        || folders.general_home(),
        |path| PathBuf::from(path.expand(&user)),
    )
}

/// The mistake of a home that the configuration names, where no such folder exists. The
/// default folder needs none, because the program makes it.
pub fn wrong_home(folders: &Folders, configuration: &Configuration) -> Option<Problem> {
    let key = Key::of(&HOME);
    let reading = configuration.value(&key);
    let origin = reading.origin.as_deref()?;
    let home = home_in(folders, configuration);
    if home.is_dir() {
        return None;
    }
    let home = visible(&home.display().to_string());
    let message = format!("`{key}` names `{home}`, and no such folder exists");
    let fix = "name another folder, or make this one";
    let problem = Problem::of_everything(origin, reading.line, message, fix);
    Some(problem.of_the_users_of(&key.to_string()))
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

/// The mistake of a key that names a profile, where no such one exists.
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
    // An opening in the terminal of the user needs neither of the two.
    Some(problem.of_the_users_of(&key.to_string()))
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

/// The values show only where each key has a right one, with an agent or a profile
/// that exists.
fn must_be_complete(folders: &Folders, configuration: &Configuration) -> Result<(), Failure> {
    must_be_right(configuration, NOT_SHOWN)?;
    let missing = missing(folders, configuration);
    let first = missing.first();
    first.map_or(Ok(()), |problem| Err(mistake(problem, NOT_SHOWN)))
}

// SATISFIES config:mistake-is-found-before-the-start
fn mistake(problem: &Problem, what: &str) -> Failure {
    let failure = Failure::new(Exit::Configuration, "config/mistake", what, problem.text());
    let next = &problem.next;
    failure.next(format!(
        "{next} `agents-army doctor config` shows every mistake."
    ))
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

/// `silent` is the terminal that stopped the search for the default one.
fn reply(configuration: Configuration, values: Vec<Reading>, silent: Option<&Silent>) -> Reply {
    let warning = wrong_pointer(configuration.project.as_deref().map(Path::new));
    let silent = silent.map(Silent::warning);
    Reply::Config(Configured {
        warnings: warning.into_iter().chain(silent).collect(),
        project: configuration.project,
        values,
        problems: configuration.problems,
    })
}
