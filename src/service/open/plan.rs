//! What an opening does, before it changes something.

use std::path::{Path, PathBuf};

use super::home::{self, HomeFolder};
use super::{NOT_OPENED, refused};
use crate::config::profile::{self, agent::Agent};
use crate::config::{Configuration, Context, Problem};
use crate::domain::brief::Brief;
use crate::domain::home::Home;
use crate::domain::name::{NoName, SessionName, of_a_session};
use crate::domain::path_pattern::PathPattern;
use crate::domain::rank::Rank;
use crate::domain::session::{Session, Superior, Wanted, fitting};
use crate::protocol::{Exit, Failure, GivenBrief, Order};
use crate::service::config::{must_be_right, unknown_profile};
use crate::service::sessions::failed;
use crate::service::{Caller, Service};

/// The only sandbox that this version can use.
const NO_SANDBOX: &str = "none";

/// An order whose form is right.
pub struct Draft<'a> {
    pub order: &'a Order,
    pub rank: Rank,
    pub name: Option<SessionName>,
    pub brief: Option<Brief>,
    /// The session that calls, or `None` for the user.
    pub caller: Option<Session>,
}

pub enum Plan {
    /// This live session can take the order.
    Fits(Box<Session>),
    New(Box<New>),
}

/// A session that does not exist yet.
pub struct New {
    pub name: SessionName,
    pub superior: Superior,
    pub superior_name: Option<String>,
    pub home: HomeFolder,
    pub agent: String,
    pub profile: Agent,
    pub configuration: Configuration,
    /// Every session that exists.
    pub sessions: Vec<Session>,
}

fn wrong_use(code: &str, why: impl Into<String>) -> Failure {
    Failure::new(Exit::WrongUse, code, NOT_OPENED, why).next("Run `agents-army open --help`.")
}

fn wrong_name(error: &NoName) -> Failure {
    wrong_use("sessions/name", error.to_string()).next("Give another name with `--name`.")
}

impl<'a> Draft<'a> {
    /// Check all that depends on the caller and its order alone.
    pub fn check(service: &Service, caller: &Caller, order: &'a Order) -> Result<Self, Failure> {
        let is_user = *caller == Caller::User;
        let rank = order.rank.or_else(|| is_user.then_some(Rank::Captain));
        let rank = rank
            .ok_or_else(|| wrong_use("sessions/rank", "a session names the rank that it opens"))?;
        let name = order.name.as_deref().map(SessionName::parse).transpose();
        let name = name.map_err(|error| wrong_name(&error))?;
        if let Some(name) = &name {
            name.fits(rank, None).map_err(|error| wrong_name(&error))?;
        }
        match order.scope.as_deref() {
            None if rank.needs_a_scope() => {
                let why = format!("the rank `{}` needs a scope", rank.name());
                return Err(wrong_use("sessions/scope", why).next("Give it with `--scope`."));
            }
            Some(scope) if scope.trim().is_empty() || scope.contains(char::is_control) => {
                let why = "a scope is one line with a text";
                return Err(wrong_use("sessions/scope", why));
            }
            _ => {}
        }
        let caller = match caller {
            Caller::User => None,
            Caller::Session(id) => {
                let sessions = service.sessions.all();
                let sessions = sessions.map_err(|error| failed(NOT_OPENED, &error))?;
                let own = sessions.into_iter().find(|session| session.id == *id);
                let why = "the calling session has no record";
                Some(own.ok_or_else(|| refused("sessions/unknown", why))?)
            }
        };
        if caller.is_some() && order.is_here {
            let why = "only the user can use `--here`";
            return Err(refused("service/only-the-user", why).next("Leave `--here` out."));
        }
        if caller.is_some() && rank == Rank::General {
            let why = "the general stands directly under the user, so only the user opens it";
            return Err(refused("chain/superior", why).next("Ask the user to open it."));
        }
        let brief = match (&order.brief, &caller) {
            (None, None) => None,
            (None, Some(_)) => {
                let why = "a session gives an order to each session that it opens";
                let failure = refused("sessions/no-brief", why);
                return Err(failure.next("Give the order with `--brief <file>`, or `--brief -`."));
            }
            (Some(given), caller) => Some(read(service, caller.as_ref(), given)?),
        };
        Ok(Self {
            order,
            rank,
            name,
            brief,
            caller,
        })
    }
}

fn read(service: &Service, caller: Option<&Session>, given: &GivenBrief) -> Result<Brief, Failure> {
    if let (Some(caller), Some(file)) = (caller, &given.file) {
        let scratch = service.folders.scratch(caller.name.as_str());
        let scratch = std::fs::canonicalize(&scratch).unwrap_or(scratch);
        // A second name of a file can stand outside the folder.
        if !file.path.starts_with(&scratch) || file.names > 1 {
            let why = format!(
                "`{}` is no file of your scratch folder",
                file.path.display()
            );
            return Err(refused("sessions/brief-file", why).next(format!(
                "Write the brief in `{}`, or give it with `--brief -`.",
                scratch.display()
            )));
        }
    }
    Brief::parse(&given.text).map_err(|error| {
        refused("sessions/brief", error.to_string())
            .next("Write an order below `## Order`, and its end below `## Done when`.")
    })
}

/// Decide what to do with the sessions, the files, and the configuration as they
/// are now. It changes nothing.
pub fn plan(service: &Service, draft: &Draft<'_>) -> Result<Plan, Failure> {
    let general = load(service, &Context::General)?;
    must_be_right(&general, NOT_OPENED)?;
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed(NOT_OPENED, &error))?;
    let above = superior(draft, &sessions)?;
    let above_rank = above.as_ref().map(|session| session.rank);
    let captain = above
        .as_ref()
        .filter(|session| session.rank == Rank::Captain)
        .map(|session| &session.name);
    if let Some(name) = &draft.name {
        let fits = name.fits(draft.rank, captain);
        fits.map_err(|error| wrong_name(&error))?;
    }
    let folders = home::Folders {
        given: draft.order.dir.as_deref(),
        from: &draft.order.from,
    };
    let is_beside = draft.rank == Rank::Aide;
    let home = home::find(
        Home::of(draft.rank, above_rank),
        folders,
        above.as_ref().or(draft.caller.as_ref()),
        home_of_the_general(service, &general)?,
        is_beside,
    )?;
    let superior = above.as_ref().map_or(Superior::User, |session| {
        Superior::Session(session.id.clone())
    });
    let wanted = Wanted {
        rank: draft.rank,
        superior: &superior,
        dir: &home.dir,
        project: home.project.as_ref(),
        scope: draft.order.scope.as_deref(),
        by_the_user: draft.caller.is_none(),
    };
    // A second general is never an answer to `--new`.
    if (!draft.order.is_new || draft.rank == Rank::General)
        && let Some(session) = fitting(&sessions, &wanted)
    {
        return Ok(Plan::Fits(Box::new(session.clone())));
    }
    if draft.rank == Rank::General && !draft.order.is_new {
        must_not_wait_for_its_return(&sessions)?;
    }

    let is_in_use = |name: &str| sessions.iter().any(|one| one.name.as_str() == name);
    let name = match &draft.name {
        Some(name) if is_in_use(name.as_str()) => {
            let why = format!("another session has the name `{name}`");
            return Err(refused("sessions/name-in-use", why)
                .next("Give another name with `--name`, or none."));
        }
        Some(name) => name.clone(),
        None => {
            let project = home.project_folder.as_ref().map(|(name, _)| name.as_str());
            let after = draft.order.scope.as_deref();
            let after = after.filter(|_| draft.rank.needs_a_scope()).or(project);
            of_a_session(draft.rank, captain, after, is_in_use)
        }
    };
    let configuration = if home.project.is_some() {
        load(service, &Context::Folder(home.dir.display().to_string()))?
    } else {
        general
    };
    let (agent, profile) = agent(service, draft, &configuration)?;
    let sandbox = configuration.text(&["ranks", draft.rank.name(), "sandbox"]);
    if let Some(sandbox) = sandbox.filter(|sandbox| sandbox != NO_SANDBOX) {
        let why = format!("the session needs the sandbox `{sandbox}`, and no sandbox works yet");
        return Err(refused("sandbox/none-works", why).next(format!(
            "Set `ranks.{}.sandbox` to `{NO_SANDBOX}`, where the session can work with no sandbox.",
            draft.rank.name()
        )));
    }
    Ok(Plan::New(Box::new(New {
        name,
        superior,
        superior_name: above.map(|session| session.name.to_string()),
        home,
        agent,
        profile,
        configuration,
        sessions,
    })))
}

/// A general that ended keeps its work, so another one takes its place only with
/// `--new`.
fn must_not_wait_for_its_return(sessions: &[Session]) -> Result<(), Failure> {
    let mut newest_first = sessions.iter().rev();
    let Some(ended) = newest_first.find(|session| session.rank == Rank::General) else {
        return Ok(());
    };
    let name = &ended.name;
    let why = format!("`{name}` ended and did not retire");
    Err(refused("sessions/general-ended", why).next(format!(
        "Bring it back with `agents-army resume {name}`, or open another one with `--new`."
    )))
}

fn load(service: &Service, context: &Context) -> Result<Configuration, Failure> {
    Configuration::load(&service.folders, context)
        .map_err(|error| refused("sessions/no-folder", error.to_string()))
}

/// The session above the new one, or `None` for the user.
fn superior(draft: &Draft<'_>, sessions: &[Session]) -> Result<Option<Session>, Failure> {
    let is_under_the_general = match draft.rank {
        Rank::Colonel => true,
        Rank::Aide => draft.caller.is_none(),
        _ => false,
    };
    if !is_under_the_general {
        return Ok(draft.caller.clone());
    }
    let mut live = sessions.iter().filter(|session| session.is_live());
    let general = live.find(|session| session.rank == Rank::General);
    let general = general.ok_or_else(|| {
        let why = format!(
            "the rank `{}` stands under the general, and no general runs",
            draft.rank.name()
        );
        refused("chain/no-general", why).next("Open one with `agents-army open general`.")
    })?;
    Ok(Some(general.clone()))
}

fn home_of_the_general(service: &Service, general: &Configuration) -> Result<PathBuf, Failure> {
    let user = service.folders.home.display().to_string();
    let named = general.text(&["general", "home"]);
    let named = named.and_then(|path| PathPattern::parse(&path).ok());
    let home = named.map_or_else(
        || service.folders.general_home(),
        |path| PathBuf::from(path.expand(&user)),
    );
    // The folder of a session is a real path, as in a project.
    match std::fs::canonicalize(&home) {
        Ok(home) if home.is_dir() => Ok(home),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !Path::is_symlink(&home) => {
            Ok(home)
        }
        _ => {
            let why = format!(
                "`general.home` names `{}`, which is no folder",
                home.display()
            );
            Err(refused("sessions/no-folder", why).next("Give the key another folder."))
        }
    }
}

/// The agent of the session, by the option or else by the configuration.
fn agent(
    service: &Service,
    draft: &Draft<'_>,
    configuration: &Configuration,
) -> Result<(String, Agent), Failure> {
    let of_a_problem = |problem: &Problem| {
        let failure = Failure::new(
            Exit::Configuration,
            "agents/mistake",
            NOT_OPENED,
            problem.text(),
        );
        failure.next(problem.next.clone())
    };
    let key = ["ranks", draft.rank.name(), "agent"];
    let name = draft
        .order
        .agent
        .clone()
        .or_else(|| configuration.text(&key));
    let name = name.unwrap_or_default();
    let known = profile::is_name(&name)
        .then(|| profile::load::<Agent>(&service.folders, &name))
        .flatten();
    let Some(loaded) = known else {
        let problem = unknown_profile::<Agent>(&service.folders, configuration, &key);
        let of_the_file = problem.filter(|_| draft.order.agent.is_none());
        let unknown = || {
            refused(
                "agents/unknown",
                format!("no agent profile is named `{name}`"),
            )
            .next("Run `agents-army agent list`, which shows each one.")
        };
        return Err(of_the_file.as_ref().map_or_else(unknown, of_a_problem));
    };
    match loaded.content {
        Ok(profile) => Ok((name, profile)),
        Err(problems) => Err(problems.first().map_or_else(
            || refused("agents/mistake", format!("the profile `{name}` is wrong")),
            of_a_problem,
        )),
    }
}
