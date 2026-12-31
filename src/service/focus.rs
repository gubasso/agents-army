//! `focus`: the place of a soldier, and its way to the front.

use super::by_hand::ByHand;
use super::messages::caller_of;
use super::people::People;
use super::places::{self, Named, failed, possibly_worked};
use super::soldiers::{failed as not_read, unknown};
use super::{Caller, Service};
use crate::adapters::processes;
use crate::adapters::terminal::{self, Place, Sessions, Tab};
use crate::config::profile::{desktop::Desktop, terminal::Terminal};
use crate::config::{Configuration, Context, Problem};
use crate::domain::party::PartyId;
use crate::domain::soldier::Soldier;
use crate::protocol::{Answer, Exit, Failure, Reply, ShownPlace};

const NOT_SHOWN: &str = "Nothing came to the front.";

/// The same after an action that possibly worked.
pub const POSSIBLY_SHOWN: &str = "The tab is possibly in front.";

/// What the tab of the program that the caller looks for holds.
#[derive(Clone, Copy, Debug)]
pub enum Target<'a> {
    Soldier(&'a Soldier),
    ByHand(&'a ByHand),
}

/// The tab of a soldier as it is now.
pub struct Found {
    pub terminal: Named<Terminal>,
    pub place: Place,
    desktop_window: Option<String>,
}

/// Bring the tab to the front for the user. A soldier reads only its place.
pub async fn focus(service: &Service, caller: &Caller, pid: Option<u32>, name: &str) -> Answer {
    // The mistakes show also with a failure.
    let general = Configuration::load(&service.folders, &Context::General);
    let problems = general.map_or_else(|_| Vec::new(), |all| all.problems);
    let warnings = problems.iter().map(Problem::text);
    match place_of(service, caller, pid, name).await {
        Ok(place) => Ok(Reply::Place(ShownPlace {
            warnings: warnings.collect(),
            ..place
        })),
        Err(failure) => Err(Failure {
            warnings: warnings.collect(),
            ..failure
        }),
    }
}

async fn place_of(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    name: &str,
) -> Result<ShownPlace, Failure> {
    let people = People::look(service).map_err(|error| not_read(NOT_SHOWN, &error))?;
    let is_the_user = caller_of(service, &people, caller, pid, NOT_SHOWN)?.id == PartyId::User;
    let People { soldiers, by_hand } = &people;
    let soldier = soldiers.iter().find(|one| one.name.as_str() == name);
    let soldier = soldier.map(Target::Soldier);
    let target = soldier.or_else(|| {
        let mut all = by_hand.iter();
        all.find(|one| one.name.as_str() == name)
            .map(Target::ByHand)
    });
    let Some(target) = target else {
        let names = soldiers.iter().map(|one| &one.name);
        let names = names.chain(by_hand.iter().map(|one| &one.name));
        let names: Vec<String> = names.map(ToString::to_string).collect();
        return Err(unknown(name, &names, NOT_SHOWN));
    };
    let configuration = configuration_of(service, target)?;
    places::must_exist(&service.folders, &configuration, NOT_SHOWN)?;
    let found = find(service, target, &configuration).await?;
    let desktop = places::desktop(&service.folders, &configuration, NOT_SHOWN);
    // A soldier reads only the place, and this part of it can be unknown.
    let desktop = if is_the_user {
        let desktop = desktop?;
        bring_to_the_front(desktop.as_ref(), &found).await?;
        desktop
    } else {
        desktop.ok().flatten()
    };
    let desktop = desktop_of(desktop.as_ref(), &found).await;
    Ok(ShownPlace {
        name: name.to_owned(),
        terminal: found.terminal.name,
        session: found.place.session,
        tab: found.place.tab,
        desktop,
        in_front: is_the_user,
        warnings: Vec::new(),
    })
}

/// The desktop of a tab, where the configuration names a desktop that knows it.
pub async fn known_desktop(
    service: &Service,
    configuration: &Configuration,
    found: &Found,
) -> Option<String> {
    let desktop = places::desktop(&service.folders, configuration, NOT_SHOWN);
    desktop_of(desktop.ok()?.as_ref(), found).await
}

/// The desktop of a tab, where the desktop knows one.
async fn desktop_of(desktop: Option<&Named<Desktop>>, found: &Found) -> Option<String> {
    let window = found.desktop_window.as_ref()?;
    let all = places::desktops(desktop).await.ok()??;
    let mut placed = all.windows.into_iter();
    placed.find(|one| one.window == *window)?.desktop
}

/// Bring the tab of a soldier to the front for the user, also where a key names a
/// missing profile.
pub async fn show(service: &Service, soldier: &Soldier) -> Result<(), Failure> {
    let target = Target::Soldier(soldier);
    let configuration = configuration_of(service, target)?;
    let found = find(service, target, &configuration).await?;
    let desktop = places::desktop(&service.folders, &configuration, NOT_SHOWN)?;
    bring_to_the_front(desktop.as_ref(), &found).await
}

/// The configuration of the project of a soldier.
pub fn configuration_of(service: &Service, target: Target<'_>) -> Result<Configuration, Failure> {
    let project = match target {
        Target::Soldier(soldier) => soldier.project.as_deref(),
        Target::ByHand(agent) => agent.project.as_deref(),
    };
    // The values of a project that is gone count no more.
    let project = project.filter(|project| project.is_dir());
    let context = project.map_or(Context::General, |project| {
        Context::Root(project.display().to_string())
    });
    Configuration::load(&service.folders, &context).map_err(|error| {
        Failure::new(
            Exit::Failed,
            "soldiers/no-folder",
            NOT_SHOWN,
            error.to_string(),
        )
    })
}

/// Look for the tab where the soldier runs now.
pub async fn find(
    service: &Service,
    target: Target<'_>,
    configuration: &Configuration,
) -> Result<Found, Failure> {
    let (name, kept) = match target {
        Target::Soldier(soldier) => (&soldier.name, soldier.tab.as_ref()),
        Target::ByHand(agent) => (&agent.name, None),
    };
    // A later change of the configuration moves no tab.
    let own = kept.map(|tab| places::load(&service.folders, &tab.terminal, NOT_SHOWN));
    let terminal = match own.transpose()?.flatten() {
        Some(terminal) => Some(terminal),
        None => places::terminal(&service.folders, configuration, NOT_SHOWN).await?,
    };
    let none = || {
        let why = format!("no tab of a known terminal holds `{name}`");
        Failure::new(Exit::Failed, "places/no-tab", NOT_SHOWN, why)
            .next("Go to the terminal where the soldier runs.")
    };
    let terminal = terminal.ok_or_else(none)?;
    let sessions = places::sessions(&terminal).await;
    let sessions =
        sessions.map_err(|error| failed("terminal", &terminal.name, &error, NOT_SHOWN))?;
    let (place, desktop_window) = if let Some(sessions) = &sessions {
        let silent = || {
            let terminal = &terminal.name;
            let why = format!("a part of `{terminal}` gave no answer, so `{name}` can be there");
            Failure::new(Exit::Failed, "places/no-answer", NOT_SHOWN, why)
                .next("Look for a window that hangs, and try it again.")
        };
        let found = in_the_sessions(target, sessions);
        found.ok_or_else(|| if sessions.complete { none() } else { silent() })?
    } else {
        // This terminal cannot list its tabs.
        let tab = kept.ok_or_else(none)?;
        let place = Place {
            session: tab.session.clone(),
            tab: tab.id.clone(),
        };
        (place, None)
    };
    Ok(Found {
        terminal,
        place,
        desktop_window,
    })
}

fn in_the_sessions(target: Target<'_>, sessions: &Sessions) -> Option<(Place, Option<String>)> {
    let holds = |tab: &Tab| match target {
        Target::Soldier(soldier) => holds_the_soldier(tab, soldier),
        Target::ByHand(agent) => tab.processes.iter().any(|one| one.pid == agent.id.pid),
    };
    sessions.sessions.iter().find_map(|session| {
        let tab = session.tabs.iter().find(|tab| holds(tab))?;
        let place = Place {
            session: session.session.clone(),
            tab: tab.tab.clone(),
        };
        Some((place, session.desktop_window.clone()))
    })
}

/// Whether a soldier runs in a tab: one that opened for it, or one where the user
/// started it.
pub fn holds_the_soldier(tab: &Tab, soldier: &Soldier) -> bool {
    if let Some(name) = &tab.soldier {
        return name == soldier.name.as_str();
    }
    // The process of an ended soldier can be another program now.
    soldier.is_live()
        && [soldier.process, soldier.first]
            .iter()
            .flatten()
            .any(|own| {
                let mut all = tab.processes.iter();
                all.any(|process| process.pid == own.pid) && processes::runs(*own)
            })
}

async fn bring_to_the_front(
    desktop: Option<&Named<Desktop>>,
    found: &Found,
) -> Result<(), Failure> {
    let terminal = &found.terminal;
    let Some(focus) = &terminal.profile.actions.focus else {
        let why = format!("the profile `{}` has no action `focus`", terminal.name);
        return Err(
            Failure::new(Exit::Failed, "places/terminal", NOT_SHOWN, why).next(format!(
                "Go to the tab `{}` in the session `{}`.",
                found.place.tab, found.place.session
            )),
        );
    };
    let shown = terminal::focus(focus, &found.place).await;
    shown.map_err(|error| {
        let what = if possibly_worked(&error) {
            POSSIBLY_SHOWN
        } else {
            NOT_SHOWN
        };
        failed("terminal", &terminal.name, &error, what)
    })?;
    // The terminal did its part now.
    let shown = places::show_the_window(desktop, found.desktop_window.as_deref()).await;
    let name = desktop.map_or("", |desktop| &desktop.name);
    shown.map_err(|error| failed("desktop", name, &error, POSSIBLY_SHOWN))
}
