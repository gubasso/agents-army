//! The session, the tab, and the desktop of a new soldier.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::plan::{Draft, New};
use super::{NOT_OPENED, first_tab, refused};
use crate::adapters::action::{ActionError, own_file};
use crate::adapters::desktop::Desktops;
use crate::adapters::environment::Variables;
use crate::adapters::starts::{Content, Prepared};
use crate::adapters::state::StateError;
use crate::adapters::terminal::{self, Open, Opened, Session, Sessions, Tab};
use crate::config::profile::{desktop::Desktop, terminal::Terminal};
use crate::config::{Configuration, Key};
use crate::domain::soldier::{Soldier, Superior};
use crate::domain::tabs::position;
use crate::domain::text::visible;
use crate::protocol::{Exit, Failure, Start};
use crate::service::Service;
use crate::service::focus::holds_the_soldier;
use crate::service::places::{self, Named, failed};

/// The file of the state with the sessions that opened for a project.
pub const FILE: &str = "sessions.json";

/// One lock for each project. Two openings at the same time would each make a
/// session.
#[derive(Debug, Default)]
pub struct Openings(RefCell<BTreeMap<Option<PathBuf>, Arc<Mutex<()>>>>);

impl Openings {
    async fn wait(&self, project: Option<&Path>) -> OwnedMutexGuard<()> {
        let lock = {
            let mut all = self.0.borrow_mut();
            all.entry(project.map(Path::to_owned)).or_default().clone()
        };
        lock.lock_owned().await
    }
}

/// A session that opened for a project. It stays the one of the project when no
/// soldier runs in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remembered {
    /// The name of the terminal profile.
    terminal: String,
    session: String,
    desktop_window: Option<String>,
    project: Option<PathBuf>,
}

/// The programs that place the soldier, and what they show now.
pub struct Screen {
    terminal: Named<Terminal>,
    /// The action `open` of the terminal.
    open: Vec<String>,
    desktop: Option<Named<Desktop>>,
    sessions: Option<Sessions>,
    /// The cause, where the desktop cannot tell them.
    desktops: Result<Option<Desktops>, ActionError>,
    /// No other soldier of the project opens as long as this one lives.
    _lock: OwnedMutexGuard<()>,
}

/// Where the soldier opens.
#[derive(Debug)]
pub struct Target {
    /// The session with the place of the tab in it, or `None` for a new one.
    session: Option<(String, Option<u32>)>,
    /// The desktop of a new session.
    desktop: Option<String>,
    warnings: Vec<String>,
}

/// The desktop that a soldier gets.
#[derive(Debug)]
struct Wanted {
    name: String,
    /// The key that gives it, or `None` for the option of the command.
    key: Option<String>,
}

impl Screen {
    pub async fn look(service: &Service, draft: &Draft<'_>, new: &New) -> Result<Self, Failure> {
        let (folders, configuration) = (&service.folders, &new.configuration);
        let desktop = places::desktop(folders, configuration, NOT_OPENED)?;
        if desktop.is_none() && draft.order.desktop.is_some() {
            let why = "no desktop profile is set, so nothing can place a window";
            return Err(refused("places/no-desktop", why)
                .next("Name one in `places.desktop`, or leave `--desktop` out."));
        }
        let none = |why: String| {
            refused("places/no-terminal", why).next(
                "Name a terminal profile in `places.terminal`, or let the user open the soldier \
                 with `--here`.",
            )
        };
        let terminal = places::terminal(folders, configuration, NOT_OPENED).await?;
        let terminal =
            terminal.ok_or_else(|| none("no terminal with a profile runs here".to_owned()))?;
        let open = terminal.profile.actions.open.clone().ok_or_else(|| {
            none(format!(
                "the profile `{}` has no action `open`",
                terminal.name
            ))
        })?;
        let lock = service.openings.wait(new.home.project.as_deref()).await;
        let (sessions, desktops) = tokio::join!(
            places::sessions(&terminal),
            places::desktops(desktop.as_ref())
        );
        let of_the_terminal = |error| failed("terminal", &terminal.name, &error, NOT_OPENED);
        let sessions = sessions.map_err(of_the_terminal)?;
        Ok(Self {
            terminal,
            open,
            desktop,
            sessions,
            desktops,
            _lock: lock,
        })
    }

    /// Pick the place. It changes nothing.
    pub fn target(
        &self,
        service: &Service,
        draft: &Draft<'_>,
        new: &New,
    ) -> Result<Target, Failure> {
        let sessions = self.sessions.as_ref().map_or(&[][..], |all| &all.sessions);
        let soldier_in = |tab: &Tab| new.soldiers.iter().find(|one| holds_the_soldier(tab, one));
        let soldiers: Vec<Vec<Option<&Soldier>>> = sessions
            .iter()
            .map(|session| session.tabs.iter().map(soldier_in).collect())
            .collect();
        let holds_the_superior = |session: &usize| match &new.superior {
            Superior::User => false,
            Superior::Soldier(id) => {
                let mut tabs = soldiers[*session].iter().flatten();
                tabs.any(|soldier| soldier.id == *id)
            }
        };
        let in_session = |session: usize| {
            let place = position(&soldiers[session], draft.rank);
            let place = place.and_then(|place| u32::try_from(place).ok());
            Some((sessions[session].session.clone(), place))
        };
        // A helper takes no desktop of its own.
        if draft.rank.needs_a_scope()
            && let Some(session) = (0..sessions.len()).find(holds_the_superior)
        {
            return Ok(Target {
                session: in_session(session),
                desktop: None,
                warnings: Vec::new(),
            });
        }
        let wanted = self
            .desktop
            .as_ref()
            .and_then(|_| wanted(service, draft, new));
        wanted.as_ref().map_or(Ok(()), must_be_a_value)?;
        let mut warnings = Vec::new();
        if let (Some(wanted), Some(desktop)) = (&wanted, &self.desktop) {
            match &self.desktops {
                Ok(Some(all)) if !all.desktops.is_empty() => must_exist(wanted, &all.desktops)?,
                Err(error) => warnings.push(format!(
                    "`{}` does not tell where its windows are, so the soldier gets a new session, \
                     and nobody checked that the desktop `{}` exists: {error}",
                    desktop.name,
                    visible(&wanted.name)
                )),
                _ => warnings.push(format!(
                    "`{}` gives no names of desktops, so nobody checked that the desktop `{}` \
                     exists",
                    desktop.name,
                    visible(&wanted.name)
                )),
            }
        }
        let project = new.home.project.as_ref();
        let remembered = remembered(service);
        let is_of_the_project = |session: &usize| {
            let own = &sessions[*session];
            let is_one =
                |one: &Remembered| one.project.as_ref() == project && self.is_the_same(one, own);
            remembered.iter().any(is_one)
                || soldiers[*session]
                    .iter()
                    .flatten()
                    .any(|soldier| soldier.project.as_ref() == project)
        };
        let is_there = |session: &usize| {
            wanted
                .as_ref()
                .is_none_or(|wanted| self.is_on(&sessions[*session], &wanted.name))
        };
        let own: Vec<usize> = (0..sessions.len())
            .filter(is_of_the_project)
            .filter(is_there)
            .collect();
        let beside = own.iter().copied().find(holds_the_superior);
        Ok(Target {
            session: beside.or_else(|| own.first().copied()).and_then(in_session),
            desktop: wanted.map(|wanted| wanted.name),
            warnings,
        })
    }

    fn is_the_same(&self, remembered: &Remembered, session: &Session) -> bool {
        remembered.terminal == self.terminal.name
            && remembered.session == session.session
            && remembered.desktop_window == session.desktop_window
    }

    /// Whether a session stands on a desktop. One that stands on each desktop does,
    /// and one that nobody can place counts too. After a failure of the desktop, none does.
    fn is_on(&self, session: &Session, desktop: &str) -> bool {
        let desktops = match &self.desktops {
            Ok(Some(desktops)) => desktops,
            Ok(None) => return true,
            Err(_) => return false,
        };
        let Some(id) = &session.desktop_window else {
            return true;
        };
        let mut placed = desktops.windows.iter();
        placed
            .find(|one| one.window == *id)
            .map_or(desktops.desktops.is_empty(), |one| {
                one.desktop.as_deref().is_none_or(|own| own == desktop)
            })
    }

    /// Open the tab of a soldier, with a session where it needs one. The result
    /// holds each warning. `env` is the environment of the user.
    pub async fn open(
        &self,
        service: &Service,
        new: &New,
        soldier: &Soldier,
        start: Start,
        target: &Target,
        env: &Variables,
    ) -> Result<(Opened, Vec<String>), Failure> {
        let mut warnings = target.warnings.clone();
        let name = soldier.name.as_str();
        let mut tab = Open {
            session: None,
            position: None,
            title: name.to_owned(),
            soldier: Some(name.to_owned()),
            dir: soldier.dir.display().to_string(),
            commands: vec![start.command],
            env: start.env,
        };
        if let Some((session, position)) = &target.session {
            tab.session = Some(session.clone());
            tab.position = *position;
            return Ok((self.act(&tab).await?, warnings));
        }
        // Only the session of a project has a tab of the user.
        if let Some((project, main)) = &new.home.project_folder {
            let (commands, missing) = first_tab::commands(&new.configuration, env);
            warnings.extend(missing);
            if !commands.is_empty() {
                let first = Open {
                    session: None,
                    position: None,
                    title: project.clone(),
                    soldier: None,
                    dir: main.display().to_string(),
                    commands,
                    env: env.clone(),
                };
                let first = self.act(&first).await?;
                tab.session = Some(first.session.clone());
                self.a_session_opened(service, new, target, &first, &mut warnings)
                    .await;
            }
        }
        let opened = self.act(&tab).await?;
        if tab.session.is_none() {
            self.a_session_opened(service, new, target, &opened, &mut warnings)
                .await;
        }
        Ok((opened, warnings))
    }

    /// The desktop where the session of a new tab stands now, or a warning where the soldier
    /// has a desktop. One that failed before the opening has its warning already.
    pub async fn desktop_of(
        &self,
        tab: &Opened,
        target: &Target,
    ) -> Result<Option<String>, String> {
        let Some(window) = tab
            .desktop_window
            .as_ref()
            .filter(|_| self.desktops.is_ok())
        else {
            return Ok(None);
        };
        let now = match places::desktops(self.desktop.as_ref()).await {
            Err(error) if target.desktop.is_some() => {
                let name = self.desktop.as_ref().map_or("", |desktop| &desktop.name);
                return Err(format!(
                    "`{name}` does not tell where its windows are: {error}"
                ));
            }
            now => now.ok().flatten(),
        };
        let mut all = now.into_iter().flat_map(|now| now.windows);
        Ok(all
            .find(|one| one.window == *window)
            .and_then(|own| own.desktop))
    }

    async fn act(&self, tab: &Open) -> Result<Opened, Failure> {
        let opened = terminal::open(&self.open, tab).await;
        opened.map_err(|error| {
            let mut failure = failed("terminal", &self.terminal.name, &error, NOT_OPENED);
            if places::possibly_worked(&error) {
                failure.why.push_str(
                    ". A tab that comes late starts no agent, and the user can close each late \
                     tab that stays",
                );
            }
            failure
        })
    }

    /// Remember a new session, and put it on its desktop.
    async fn a_session_opened(
        &self,
        service: &Service,
        new: &New,
        target: &Target,
        opened: &Opened,
        warnings: &mut Vec<String>,
    ) {
        if let Err(why) = self.remember(service, new, opened) {
            tracing::error!("{why}");
            warnings.push(why);
        }
        let Some(desktop) = &target.desktop else {
            return;
        };
        let window = opened.desktop_window.as_deref();
        let placed = places::place(self.desktop.as_ref(), window, desktop).await;
        if let Err(error) = placed {
            warnings.push(format!(
                "the session did not move to the desktop `{desktop}`: {error}"
            ));
        }
    }

    fn remember(&self, service: &Service, new: &New, opened: &Opened) -> Result<(), String> {
        let not_kept = |error: StateError| {
            let file = service.folders.state.join(FILE);
            format!(
                "nobody remembers the new session, because `{}` cannot be used: {error}",
                visible(&file.display().to_string())
            )
        };
        // A file that nobody can read stays as it is.
        let all = service.soldiers.read::<Vec<Remembered>>(FILE);
        let mut all = all.map_err(not_kept)?.unwrap_or_default();
        // Another terminal can be closed now, and its sessions with it. Only the
        // list of the same terminal tells which sessions are gone.
        if let Some(sessions) = &self.sessions {
            all.retain(|one| {
                one.terminal != self.terminal.name
                    || !sessions.closed(|own| self.is_the_same(one, own))
            });
        }
        all.push(Remembered {
            terminal: self.terminal.name.clone(),
            session: opened.session.clone(),
            desktop_window: opened.desktop_window.clone(),
            project: new.home.project.clone(),
        });
        service.soldiers.write(FILE, &all).map_err(not_kept)
    }

    pub fn terminal(&self) -> &str {
        &self.terminal.name
    }
}

/// Write the file with the start of a soldier, for the tab that opens next. The result
/// starts the tab with this file. A tab can start long after its opening failed, so the
/// program asks there first, and then becomes the agent.
pub fn prepare(soldier: &Soldier, start: Start) -> Result<(Prepared, Start), Failure> {
    let failed = |error: std::io::Error| {
        let why = format!("the start of the tab cannot be written: {error}");
        refused("soldiers/no-start", why)
            .next("Make sure that this user can write in `XDG_RUNTIME_DIR`.")
    };
    let own = own_file().map_err(|error| {
        let why = format!("the file of this program is not known: {error}");
        refused("soldiers/own-file", why).next("Restart the service.")
    })?;
    let own = own.display().to_string();
    let first = [own.as_str(), "start", &soldier.id.0, "--"];
    let first = first.map(str::to_owned).into_iter();
    let content = Content {
        command: first.chain(start.command).collect(),
        dir: soldier.dir.display().to_string(),
        env: start.env,
    };
    let prepared = Prepared::write(&content).map_err(failed)?;
    let command = prepared.command().map_err(failed)?;
    let start = Start {
        command,
        env: content.env,
        ..start
    };
    Ok((prepared, start))
}

/// The sessions of each project. After an error, each session counts only through
/// its soldiers.
fn remembered(service: &Service) -> Vec<Remembered> {
    service
        .soldiers
        .read(FILE)
        .unwrap_or_else(|error| {
            tracing::warn!("{error}");
            None
        })
        .unwrap_or_default()
}

/// The desktop of the soldier, by the first place that gives one.
fn wanted(service: &Service, draft: &Draft<'_>, new: &New) -> Option<Wanted> {
    if let Some(name) = &draft.order.desktop {
        return Some(Wanted {
            name: name.clone(),
            key: None,
        });
    }
    let configuration = &new.configuration;
    let project = new.home.project.as_deref();
    let project = project.and_then(|project| of_the_project(service, configuration, project));
    // The name of a helper gives no desktop.
    let of_the_name = !draft.rank.needs_a_scope();
    let keys = [
        of_the_name.then(|| Key::of(&["places", "soldiers", new.name.as_str()])),
        Some(Key::of(&["places", "ranks", draft.rank.name()])),
        project,
        Some(Key::of(&["places", "default"])),
    ];
    keys.into_iter().flatten().find_map(|key| {
        let value = configuration.value(&key).value?;
        Some(Wanted {
            name: value.as_str()?.to_owned(),
            key: Some(key.to_string()),
        })
    })
}

fn of_the_project(service: &Service, configuration: &Configuration, project: &Path) -> Option<Key> {
    configuration.key_for_the_project(&service.folders, &["places", "projects"], project)
}

/// A program of the desktop can read such a name as an option. The order itself holds
/// none.
fn must_be_a_value(wanted: &Wanted) -> Result<(), Failure> {
    let Some(key) = wanted.key.as_ref().filter(|_| wanted.name.starts_with('-')) else {
        return Ok(());
    };
    let why = format!(
        "`{key}` names the desktop `{}`, and no desktop can start with `-`",
        visible(&wanted.name)
    );
    let failure = Failure::new(Exit::Configuration, "places/option", NOT_OPENED, why);
    Err(failure.next(format!("Give `{key}` the name of a desktop.")))
}

fn must_exist(wanted: &Wanted, desktops: &[String]) -> Result<(), Failure> {
    if desktops.contains(&wanted.name) {
        return Ok(());
    }
    let names: Vec<String> = desktops
        .iter()
        .map(|name| format!("`{}`", visible(name)))
        .collect();
    let names = names.join(", ");
    let name = visible(&wanted.name);
    let (exit, source, next) = wanted.key.as_ref().map_or_else(
        || {
            let next = "Give one of these with `--desktop`.".to_owned();
            (Exit::Failed, "`--desktop`".to_owned(), next)
        },
        |key| {
            let next = format!("Give `{key}` one of these.");
            (Exit::Configuration, format!("`{key}`"), next)
        },
    );
    let why = format!(
        "{source} names the desktop `{name}`, which does not exist. The desktops are {names}"
    );
    Err(Failure::new(exit, "places/unknown-desktop", NOT_OPENED, why).next(next))
}
