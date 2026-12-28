//! The terminal where the tabs of the sessions open.

use super::config::unknown_profile;
use crate::adapters::folders::Folders;
use crate::adapters::terminal::{self, ActionError};
use crate::config::profile::{self, terminal::Terminal};
use crate::config::{Configuration, Problem};
use crate::domain::session::Tab;
use crate::protocol::{Exit, Failure};

/// The key of the terminal.
pub const TERMINAL: [&str; 2] = ["places", "terminal"];

/// Where no value names a terminal, the first one that runs here is the default.
pub async fn set_the_default(folders: &Folders, configuration: &mut Configuration) {
    if configuration.text(&TERMINAL).is_some() {
        return;
    }
    if let Some((name, _)) = first_that_runs(folders).await {
        configuration.set_default(&TERMINAL, name);
    }
}

async fn first_that_runs(folders: &Folders) -> Option<(String, Terminal)> {
    for name in profile::names::<Terminal>(folders) {
        let loaded = profile::load::<Terminal>(folders, &name);
        // A profile with a mistake stops only the sessions that name it.
        let Some(profile) = loaded.and_then(|loaded| loaded.content.ok()) else {
            continue;
        };
        if let Some(list) = &profile.actions.list
            && terminal::is_there(list).await
        {
            return Some((name, profile));
        }
    }
    None
}

/// The terminal for a new tab, with its command `open`.
pub async fn for_a_tab(
    folders: &Folders,
    configuration: &Configuration,
    what: &str,
) -> Result<(String, Vec<String>), Failure> {
    let none = |why: String| {
        Failure::new(Exit::Failed, "places/no-terminal", what, why).next(
            "Name a terminal profile in `places.terminal`, or let the user open the session with \
             `--here`.",
        )
    };
    let (name, profile) = match configuration.text(&TERMINAL) {
        Some(name) => {
            let mistake = |problem: Option<&Problem>| {
                let why = problem.map_or_else(String::new, Problem::text);
                let failure = Failure::new(Exit::Configuration, "places/mistake", what, why);
                match problem {
                    Some(problem) => failure.next(problem.next.clone()),
                    None => failure,
                }
            };
            let Some(loaded) = profile::load::<Terminal>(folders, &name) else {
                let problem = unknown_profile::<Terminal>(folders, configuration, &TERMINAL);
                return Err(mistake(problem.as_ref()));
            };
            let profile = loaded.content.map_err(|all| mistake(all.first()))?;
            (name, profile)
        }
        None => first_that_runs(folders)
            .await
            .ok_or_else(|| none("no terminal with a profile runs here".to_owned()))?,
    };
    match profile.actions.open {
        Some(open) => Ok((name, open)),
        None => Err(none(format!("the profile `{name}` has no action `open`"))),
    }
}

/// Bring a tab to the front. A terminal that cannot do it leaves the focus where
/// it is.
pub async fn show(folders: &Folders, tab: &Tab) -> Result<(), ActionError> {
    let loaded = profile::load::<Terminal>(folders, &tab.terminal);
    let profile = loaded.and_then(|loaded| loaded.content.ok());
    let Some(focus) = profile.and_then(|profile| profile.actions.focus) else {
        return Ok(());
    };
    let input = terminal::Focus {
        window: &tab.window,
        tab: &tab.id,
    };
    terminal::focus(&focus, &input).await
}
