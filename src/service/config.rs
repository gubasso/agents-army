//! What the configuration says in one context.

use crate::adapters::folders::Folders;
use crate::config::{Configuration, Context, Key, Reading, unknown_key};
use crate::protocol::{Answer, Exit, Failure, Reply, Settings};

const NOT_SHOWN: &str = "The configuration was not shown.";

/// The value in use of each key.
pub fn list(folders: &Folders, context: &Context) -> Answer {
    let configuration = load(folders, context)?;
    must_be_right(&configuration)?;
    let values = configuration.values();
    Ok(reply(configuration, values))
}

/// The value of one key: the one in use, or the one of each level.
pub fn get(folders: &Folders, context: &Context, key: &str, all_levels: bool) -> Answer {
    let key = known_key(key)?;
    let configuration = load(folders, context)?;
    must_be_right(&configuration)?;
    let values = if all_levels {
        configuration.every_value(&key)
    } else {
        vec![configuration.value(&key)]
    };
    Ok(reply(configuration, values))
}

/// Each value that can be read, with each mistake.
pub fn check(folders: &Folders, context: &Context) -> Answer {
    let configuration = load(folders, context)?;
    let values = configuration.values();
    Ok(reply(configuration, values))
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

fn must_be_right(configuration: &Configuration) -> Result<(), Failure> {
    let mut stops = configuration.problems.iter();
    let Some(problem) = stops.find(|problem| problem.stops_everything()) else {
        return Ok(());
    };
    let failure = Failure::new(
        Exit::Configuration,
        "config/mistake",
        NOT_SHOWN,
        problem.text(),
    );
    Err(failure.next("Run `agents-army doctor config`, which shows every mistake."))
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
    Reply::Config(Settings {
        project: configuration.project,
        values,
        problems: configuration.problems,
    })
}
