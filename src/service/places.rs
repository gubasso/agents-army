//! The terminal where the tabs of the sessions open, and the desktop where their
//! windows stand.

use super::config::unknown_profile;
use crate::adapters::action::ActionError;
use crate::adapters::desktop::{self, Desktops, Move, Shown};
use crate::adapters::folders::Folders;
use crate::adapters::terminal::{self, Windows};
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

/// Where no value names a terminal, the first one that runs here is the default.
pub async fn set_the_default(folders: &Folders, configuration: &mut Configuration) {
    if configuration.text(&TERMINAL).is_some() {
        return;
    }
    if let Some(first) = first_that_runs(folders).await {
        configuration.set_default(&TERMINAL, first.name);
    }
}

async fn first_that_runs(folders: &Folders) -> Option<Named<Terminal>> {
    for name in profile::names::<Terminal>(folders) {
        let loaded = profile::load::<Terminal>(folders, &name);
        // A profile with a mistake stops only the sessions that name it.
        let Some(profile) = loaded.and_then(|loaded| loaded.content.ok()) else {
            continue;
        };
        if let Some(list) = &profile.actions.list
            && terminal::is_there(list).await
        {
            return Some(Named { name, profile });
        }
    }
    None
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
    match named(folders, configuration, &TERMINAL, what)? {
        Some(terminal) => Ok(Some(terminal)),
        None => Ok(first_that_runs(folders).await),
    }
}

/// The desktop profile of the configuration.
pub fn desktop(
    folders: &Folders,
    configuration: &Configuration,
    what: &str,
) -> Result<Option<Named<Desktop>>, Failure> {
    named(folders, configuration, &DESKTOP, what)
}

/// The windows of a terminal, or `None` where it cannot list them.
pub async fn windows(terminal: &Named<Terminal>) -> Result<Option<Windows>, ActionError> {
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

/// The failure of a terminal or a desktop.
pub fn failed(kind: &str, name: &str, error: &ActionError, what: &str) -> Failure {
    let code = format!("places/{kind}");
    let profile = format!("the {kind} or its profile, `{kind}s/{name}.toml`");
    let next = match error {
        ActionError::Missing(_) => format!("Correct {profile}, and try it again."),
        // A window can close during the action, and then nothing is wrong.
        ActionError::Failed(..) | ActionError::Told(..) => {
            format!("Try it again. If it fails again, correct {profile}.")
        }
    };
    Failure::new(Exit::Failed, &code, what, format!("`{name}`: {error}")).next(next)
}
