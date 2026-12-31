//! The terminal where the tabs of the soldiers open, and the desktop where their
//! windows stand.

use super::config::unknown_profile;
use crate::adapters::action::ActionError;
use crate::adapters::desktop::{self, Desktops, Move, Shown};
use crate::adapters::folders::Folders;
use crate::adapters::terminal::{self, Sessions};
use crate::config::profile::{self, Profile, desktop::Desktop, terminal::Terminal};
use crate::config::{Configuration, Problem};
use crate::protocol::{Exit, Failure};

/// The key of the terminal.
pub const TERMINAL: [&str; 2] = ["places", "terminal"];
/// The key of the desktop profile.
pub const DESKTOP: [&str; 2] = ["places", "desktop"];

/// A profile with its name.
#[derive(Clone, Debug)]
pub struct Named<T> {
    pub name: String,
    pub profile: T,
}

/// A terminal that gave no answer. Nobody knows whether it runs.
pub struct Silent {
    name: String,
    error: ActionError,
}

impl Silent {
    fn failure(&self, what: &str) -> Failure {
        let next = format!(
            "Run the command again. If you do not use `{}`, name another terminal profile in \
             `places.terminal`.",
            self.name
        );
        no_answer(&self.name, &self.error, what).next(next)
    }

    /// The warning of a command that shows the default.
    pub fn warning(&self) -> String {
        format!(
            "`places.terminal` has no default, because nobody knows whether `{}` runs: {}",
            self.name, self.error
        )
    }
}

/// Where no value names a terminal, the first one that runs here is the default. A
/// silent one before it stops the search.
pub async fn set_the_default(
    folders: &Folders,
    configuration: &mut Configuration,
) -> Option<Silent> {
    if configuration.text(&TERMINAL).is_some() {
        return None;
    }
    match first_that_runs(folders).await {
        Ok(first) => {
            if let Some(first) = first {
                configuration.set_default(&TERMINAL, first.name);
            }
            None
        }
        Err(silent) => Some(silent),
    }
}

async fn first_that_runs(folders: &Folders) -> Result<Option<Named<Terminal>>, Silent> {
    for name in profile::names::<Terminal>(folders) {
        let loaded = profile::load::<Terminal>(folders, &name);
        // A profile with a mistake stops only the soldiers that name it.
        let Some(profile) = loaded.and_then(|loaded| loaded.content.ok()) else {
            continue;
        };
        let Some(list) = &profile.actions.list else {
            continue;
        };
        match terminal::list(list).await {
            Ok(_) => return Ok(Some(Named { name, profile })),
            Err(error @ ActionError::TooSlow(..)) => return Err(Silent { name, error }),
            Err(_) => {}
        }
    }
    Ok(None)
}

/// The mistake of each key of the places that names a missing profile.
pub fn missing_profiles(folders: &Folders, configuration: &Configuration) -> Vec<Problem> {
    let terminal = unknown_profile::<Terminal>(folders, configuration, &TERMINAL);
    let desktop = unknown_profile::<Desktop>(folders, configuration, &DESKTOP);
    terminal.into_iter().chain(desktop).collect()
}

/// The profile that a key names, or `None` where the key has no value or no such
/// profile exists.
fn named<T: Profile>(
    folders: &Folders,
    configuration: &Configuration,
    key: &[&str],
    what: &str,
) -> Result<Option<Named<T>>, Failure> {
    let name = configuration.text(key);
    let named = name.map(|name| load(folders, &name, what)).transpose()?;
    Ok(named.flatten())
}

/// Each profile that a key of the places names exists, used now or not.
pub fn must_exist(
    folders: &Folders,
    configuration: &Configuration,
    what: &str,
) -> Result<(), Failure> {
    let missing = missing_profiles(folders, configuration);
    missing
        .first()
        .map_or(Ok(()), |problem| Err(mistake(Some(problem), what)))
}

/// Each profile that a key of the places names holds no mistake.
pub fn must_be_right(
    folders: &Folders,
    configuration: &Configuration,
    what: &str,
) -> Result<(), Failure> {
    let _: Option<Named<Terminal>> = named(folders, configuration, &TERMINAL, what)?;
    let _: Option<Named<Desktop>> = named(folders, configuration, &DESKTOP, what)?;
    Ok(())
}

/// A profile by its name, or `None` where none has it.
pub fn load<T: Profile>(
    folders: &Folders,
    name: &str,
    what: &str,
) -> Result<Option<Named<T>>, Failure> {
    let Some(loaded) = profile::load::<T>(folders, name) else {
        return Ok(None);
    };
    let profile = loaded.content;
    let profile = profile.map_err(|all| mistake(all.first(), what))?;
    let name = name.to_owned();
    Ok(Some(Named { name, profile }))
}

fn mistake(problem: Option<&Problem>, what: &str) -> Failure {
    let why = problem.map_or_else(String::new, Problem::text);
    let failure = Failure::new(Exit::Configuration, "places/mistake", what, why);
    match problem {
        Some(problem) => failure.next(problem.next.clone()),
        None => failure,
    }
}

/// The terminal of the configuration, else the first one that runs here.
pub async fn terminal(
    folders: &Folders,
    configuration: &Configuration,
    what: &str,
) -> Result<Option<Named<Terminal>>, Failure> {
    let own = named(folders, configuration, &TERMINAL, what)?;
    if own.is_some() {
        return Ok(own);
    }
    let first = first_that_runs(folders).await;
    first.map_err(|silent| silent.failure(what))
}

/// The desktop profile of the configuration.
pub fn desktop(
    folders: &Folders,
    configuration: &Configuration,
    what: &str,
) -> Result<Option<Named<Desktop>>, Failure> {
    named(folders, configuration, &DESKTOP, what)
}

/// The sessions of a terminal, or `None` where it cannot list them.
pub async fn sessions(terminal: &Named<Terminal>) -> Result<Option<Sessions>, ActionError> {
    match &terminal.profile.actions.list {
        Some(list) => terminal::list(list).await.map(Some),
        None => Ok(None),
    }
}

/// The desktops, or `None` where nothing can list them.
pub async fn desktops(desktop: Option<&Named<Desktop>>) -> Result<Option<Desktops>, ActionError> {
    match desktop.and_then(|desktop| desktop.profile.actions.desktops.as_ref()) {
        Some(command) => desktop::desktops(command).await.map(Some),
        None => Ok(None),
    }
}

/// Put a window on a desktop, where both can do it.
pub async fn place(
    desktop: Option<&Named<Desktop>>,
    window: Option<&str>,
    on: &str,
) -> Result<(), ActionError> {
    let place = desktop.and_then(|desktop| desktop.profile.actions.place.as_ref());
    let (Some(place), Some(window)) = (place, window) else {
        return Ok(());
    };
    let input = Move {
        window: window.to_owned(),
        desktop: on.to_owned(),
    };
    desktop::place(place, &input).await
}

/// Bring a window to the front of its desktop, where the desktop can do it.
pub async fn show_the_window(
    desktop: Option<&Named<Desktop>>,
    window: Option<&str>,
) -> Result<(), ActionError> {
    let focus = desktop.and_then(|desktop| desktop.profile.actions.focus.as_ref());
    let (Some(focus), Some(window)) = (focus, window) else {
        return Ok(());
    };
    let input = Shown {
        window: window.to_owned(),
    };
    desktop::focus(focus, &input).await
}

/// Whether an action possibly did its work, or does it later. Only one whose program is
/// missing did not.
pub const fn possibly_worked(error: &ActionError) -> bool {
    !matches!(error, ActionError::Missing(_))
}

fn no_answer(name: &str, error: &ActionError, what: &str) -> Failure {
    let why = format!("`{name}` gave no answer: {error}");
    Failure::new(Exit::Failed, "places/no-answer", what, why)
}

/// The failure of a terminal or a desktop.
pub fn failed(kind: &str, name: &str, error: &ActionError, what: &str) -> Failure {
    let code = format!("places/{kind}");
    let profile = format!("the {kind} or its profile, `{kind}s/{name}.toml`");
    let next = match error {
        ActionError::TooSlow("list", _) => {
            let next = format!("Run the command again. If it fails again, correct {profile}.");
            return no_answer(name, error, what).next(next);
        }
        ActionError::Missing(_) => format!("Correct {profile}, and try it again."),
        // A window can close during the action, and then nothing is wrong.
        ActionError::Failed(..) | ActionError::TooSlow(..) => {
            format!("Try it again. If it fails again, correct {profile}.")
        }
    };
    Failure::new(Exit::Failed, &code, what, format!("`{name}`: {error}")).next(next)
}
