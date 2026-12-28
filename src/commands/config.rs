//! `config list`, `config get`, and `config options`.

use std::path::PathBuf;

use super::{client, runtime_folder};
use crate::cli::config::{ConfigCommand, ContextArgs};
use crate::config::{Context, Key, Setting, settings};
use crate::protocol::{Ask, Exit, Failure, Reply, Request};
use crate::ui;

const NOT_SHOWN: &str = "The configuration was not shown.";

pub fn run(command: ConfigCommand) -> Result<Exit, Failure> {
    let runtime = runtime_folder(NOT_SHOWN)?;
    let (context, ask, json) = match command {
        ConfigCommand::List { context, json } => (context, Ask::List, json),
        ConfigCommand::Get {
            key,
            all_levels,
            context,
            json,
        } => (context, Ask::Get { key, all_levels }, json),
        ConfigCommand::Options { key, json } => {
            ui::config::options(&options(key.as_deref())?, json)?;
            return Ok(Exit::Done);
        }
    };
    let context = context_of(context)?;
    let request = Request::Config { context, ask };
    let Reply::Config(values) = client::call(&runtime, &request, None, NOT_SHOWN)? else {
        return Err(client::wrong_answer(NOT_SHOWN));
    };
    ui::config::values(&values, json)?;
    Ok(Exit::Done)
}

/// The context of the options.
pub fn context_of(args: ContextArgs) -> Result<Context, Failure> {
    if args.general {
        return Ok(Context::General);
    }
    let next = "Go to a folder that exists, or use `--general`.";
    context_of_the_folder(args.project, NOT_SHOWN, next)
}

/// The context of the option `--project`, or of the current folder. The folder
/// comes from the caller, because the service runs somewhere else.
pub fn context_of_the_folder(
    project: Option<PathBuf>,
    what: &str,
    next: &str,
) -> Result<Context, Failure> {
    let failed =
        |why: String| Failure::new(Exit::Failed, "config/no-project", what, why).next(next);
    let here = || {
        std::env::current_dir()
            .map_err(|error| failed(format!("the current folder cannot be read: {error}")))
    };
    let text = |folder: PathBuf| {
        let text = folder.into_os_string().into_string();
        text.map_err(|name| {
            let why = format!("the name of the folder is no UTF-8: {}", name.display());
            failed(why)
        })
    };
    match project {
        // A full path counts also where the current folder is gone.
        Some(folder) if folder.is_absolute() => Ok(Context::Project(text(folder)?)),
        Some(folder) => Ok(Context::Project(text(here()?.join(folder))?)),
        None => Ok(Context::Folder(text(here()?)?)),
    }
}

/// Each setting, or the ones that a key or its start names.
fn options(start: Option<&str>) -> Result<Vec<&'static Setting>, Failure> {
    let Some(start) = start else {
        return Ok(settings().iter().collect());
    };
    let key = Key::parse(start);
    let fits = |setting: &&Setting| {
        let has_the_parts = key.as_ref().is_some_and(|key| setting.starts_with(&key.0));
        setting.name().starts_with(start) || has_the_parts
    };
    let found: Vec<&Setting> = settings().iter().filter(fits).collect();
    if found.is_empty() {
        let why = format!("no key starts with `{start}`");
        let failure = Failure::new(
            Exit::WrongUse,
            "config/unknown-key",
            "No key was shown.",
            why,
        );
        return Err(failure.next("Run `agents-army config options`, which shows every key."));
    }
    Ok(found)
}
