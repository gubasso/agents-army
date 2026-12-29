//! What an opening does, before it changes something.

use std::path::{Path, PathBuf};

use super::home::{self, HomeFolder};
use super::{NOT_OPENED, refused};
use crate::config::profile::{self, agent::Agent};
use crate::config::{Configuration, Context, Problem};
use crate::domain::brief::Brief;
use crate::domain::home::Home;
use crate::domain::name::{NoName, SessionName, USER, of_a_session};
use crate::domain::party::{Party, PartyId};
use crate::domain::path_pattern::PathPattern;
use crate::domain::rank::Rank;
use crate::domain::session::{Session, Superior, Wanted, captains, fitting, top_of_the_chain};
use crate::protocol::{Exit, Failure, GivenBrief, Order};
use crate::service::Service;
use crate::service::by_hand::{ByHand, of_the_project};
use crate::service::config::{must_be_right, unknown_profile};
use crate::service::people::People;
use crate::service::places;
use crate::service::sessions::{failed, unknown};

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
    /// What the caller has to know about the new session.
    pub warnings: Vec<String>,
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
    pub fn check(
        service: &Service,
        people: &People,
        caller: &Party,
        order: &'a Order,
    ) -> Result<Self, Failure> {
        let is_user = caller.id == PartyId::User;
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
        let session = people.session(&caller.id).cloned();
        if session.is_none() && !is_user {
            let own = format!("`{}`, an agent with no rank", caller.name);
            return Err(not_under(rank, &own).next("Ask the user to open the session."));
        }
        let caller = session;
        if caller.is_some() && order.is_here {
            let why = "only the user can use `--here`";
            return Err(refused("service/only-the-user", why).next("Leave `--here` out."));
        }
        if rank.needs_a_scope() && order.desktop.is_some() {
            let why = format!(
                "the rank `{}` opens beside its superior, so it takes no desktop",
                rank.name()
            );
            return Err(wrong_use("places/desktop", why).next("Leave `--desktop` out."));
        }
        if caller.is_some() && order.superior.is_some() {
            let why = "a session opens each session under itself, so only the user can use \
                       `--superior`";
            return Err(refused("service/only-the-user", why).next("Leave `--superior` out."));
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
    must_be_allowed(draft, above.as_ref())?;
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
        names_the_superior: draft.order.superior.is_some(),
    };
    let configuration = if home.project.is_some() {
        load(service, &Context::Folder(home.dir.display().to_string()))?
    } else {
        general
    };
    must_name_profiles(service, draft, &configuration)?;
    // A second general is never an answer to `--new`.
    if (!draft.order.is_new || draft.rank == Rank::General)
        && let Some(session) = fitting(&sessions, &wanted)
    {
        return Ok(Plan::Fits(Box::new(session.clone())));
    }
    if draft.rank == Rank::General && !draft.order.is_new {
        must_not_wait_for_its_return(service, draft, &sessions, &configuration)?;
    }
    let by_hand = service.by_hand.look(service, &sessions);
    if let Some(project) = &home.project
        && draft.caller.is_none()
        && !draft.order.is_new
    {
        must_not_leave_out(&of_the_project(&by_hand, project), draft)?;
    }
    let warnings = match &home.project {
        Some(project) if draft.rank == Rank::Captain => {
            other_captains(&sessions, project, above.as_ref())?
        }
        _ => Vec::new(),
    };

    let is_in_use = |name: &str| {
        sessions.iter().any(|one| one.name.as_str() == name)
            || by_hand.iter().any(|one| one.name.as_str() == name)
    };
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
    let (agent, profile) = agent(service, draft, &configuration)?;
    must_need_no_sandbox(draft.rank, &configuration)?;
    Ok(Plan::New(Box::new(New {
        name,
        superior,
        superior_name: above.map(|session| session.name.to_string()),
        home,
        agent,
        profile,
        configuration,
        warnings,
        sessions,
    })))
}

/// No sandbox works in this version.
fn must_need_no_sandbox(rank: Rank, configuration: &Configuration) -> Result<(), Failure> {
    let sandbox = configuration.text(&["ranks", rank.name(), "sandbox"]);
    if let Some(sandbox) = sandbox.filter(|sandbox| sandbox != NO_SANDBOX) {
        let why = format!("the session needs the sandbox `{sandbox}`, and no sandbox works yet");
        return Err(refused("sandbox/none-works", why).next(format!(
            "Set `ranks.{}.sandbox` to `{NO_SANDBOX}`, where the session can work with no sandbox.",
            rank.name()
        )));
    }
    Ok(())
}

/// The user can adopt an agent of the project in place of a new session.
fn must_not_leave_out(agents: &[&ByHand], draft: &Draft<'_>) -> Result<(), Failure> {
    if agents.is_empty() {
        return Ok(());
    }
    let command = |agent: &&ByHand| {
        let mut words = vec![
            "agents-army",
            "adopt",
            agent.name.as_str(),
            draft.rank.name(),
        ];
        for (option, value) in [
            ("--superior", &draft.order.superior),
            ("--scope", &draft.order.scope),
        ] {
            if let Some(value) = value {
                words.extend([option, value]);
            }
        }
        // No argument of a command holds a NUL character.
        shlex::try_join(words).unwrap_or_default()
    };
    let why = "agents that you started by hand run in this project";
    let mut failure = refused("sessions/by-hand", why)
        .next("Adopt one with its command below, or open a new session with `--new`.");
    failure.commands = agents.iter().map(command).collect();
    Err(failure)
}

/// Warn about each captain of the project in another chain. One in the same chain
/// is a refusal.
fn other_captains(
    sessions: &[Session],
    project: &Path,
    superior: Option<&Session>,
) -> Result<Vec<String>, Failure> {
    let captains = captains(sessions, project, superior);
    if let Some(first) = captains.in_the_chain {
        let name = &first.name;
        let why = format!("`{name}` is the captain of this project in the same chain");
        return Err(refused("chain/captain", why).next(format!("Use `{name}`.")));
    }
    let others = captains.in_other_chains.into_iter();
    let warning = |captain: &Session| {
        let top = top_of_the_chain(sessions, captain);
        let chain = if top.id == captain.id {
            format!("and leads a chain of its own under the {USER}")
        } else {
            format!("in the chain of `{}`", top.name)
        };
        format!(
            "`{}` is a captain of this project too, {chain}",
            captain.name
        )
    };
    Ok(others.map(warning).collect())
}

/// Refuse a superior that the table of the ranks does not allow.
fn must_be_allowed(draft: &Draft<'_>, superior: Option<&Session>) -> Result<(), Failure> {
    let rank = draft.rank;
    if rank.stands_under(superior.map(|session| session.rank)) {
        return Ok(());
    }
    let own = superior.map_or_else(
        || format!("the {USER}"),
        |session| format!("`{}`, a {}", session.name, session.rank.name()),
    );
    let next = if draft.caller.is_some() {
        "Open a session of another rank, or ask your superior."
    } else {
        "Name another session with `--superior`."
    };
    Err(not_under(rank, &own).next(next))
}

/// The refusal of `superior`, with each superior that the rank can have.
fn not_under(rank: Rank, superior: &str) -> Failure {
    let superiors = rank.superiors().iter();
    let mut allowed: Vec<String> = superiors.map(|rank| format!("a {}", rank.name())).collect();
    if rank.stands_under(None) {
        allowed.push(format!("the {USER}"));
    }
    let why = format!(
        "the rank `{}` cannot stand under {superior}. It stands under {}",
        rank.name(),
        allowed.join(" or ")
    );
    refused("chain/superior", why)
}

/// A general that ended keeps its work, so another one takes its place only with
/// `--new`.
fn must_not_wait_for_its_return(
    service: &Service,
    draft: &Draft<'_>,
    sessions: &[Session],
    configuration: &Configuration,
) -> Result<(), Failure> {
    let mut newest_first = sessions.iter().rev();
    let Some(ended) = newest_first.find(|session| session.rank == Rank::General) else {
        return Ok(());
    };
    if draft.order.is_bare {
        // The way back needs the agent of the general, and a tab as an opening does.
        must_have_no_mistake(service, &ended.agent)?;
        if !draft.order.is_here {
            places::must_be_right(&service.folders, configuration, NOT_OPENED)?;
        }
    }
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
    if let Some(name) = &draft.order.superior {
        return named_superior(name, sessions);
    }
    if draft.caller.is_some() || !draft.rank.needs_a_scope() {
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

/// The superior that the user names.
fn named_superior(name: &str, sessions: &[Session]) -> Result<Option<Session>, Failure> {
    if name == USER {
        return Ok(None);
    }
    let Some(superior) = sessions.iter().find(|one| one.name.as_str() == name) else {
        let live = sessions.iter().filter(|session| session.is_live());
        let names: Vec<String> = live.map(|session| session.name.to_string()).collect();
        return Err(unknown(name, &names, NOT_OPENED));
    };
    if !superior.is_live() {
        let why = format!("`{name}` ended, so it can lead no session");
        return Err(refused("chain/ended", why).next("Name a session that runs."));
    }
    Ok(Some(superior.clone()))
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

/// Each profile that a key names for this order is there, also where a session fits
/// and nothing opens.
fn must_name_profiles(
    service: &Service,
    draft: &Draft<'_>,
    configuration: &Configuration,
) -> Result<(), Failure> {
    let key = ["ranks", draft.rank.name(), "agent"];
    if draft.order.agent.is_none()
        && let Some(problem) = unknown_profile::<Agent>(&service.folders, configuration, &key)
    {
        return Err(wrong_agent(&problem));
    }
    places::must_exist(&service.folders, configuration, NOT_OPENED)
}

fn must_have_no_mistake(service: &Service, agent: &str) -> Result<(), Failure> {
    let loaded = profile::load::<Agent>(&service.folders, agent);
    let problems = loaded.and_then(|loaded| loaded.content.err());
    let first = problems.as_ref().and_then(|all| all.first());
    first.map_or(Ok(()), |problem| Err(wrong_agent(problem)))
}

fn wrong_agent(problem: &Problem) -> Failure {
    let why = problem.text();
    let failure = Failure::new(Exit::Configuration, "agents/mistake", NOT_OPENED, why);
    failure.next(problem.next.clone())
}

/// The agent of the session, by the option or else by the configuration.
fn agent(
    service: &Service,
    draft: &Draft<'_>,
    configuration: &Configuration,
) -> Result<(String, Agent), Failure> {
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
        let why = format!("no agent profile is named `{name}`");
        let failure = refused("agents/unknown", why);
        return Err(failure.next("Run `agents-army agent list`, which shows each one."));
    };
    match loaded.content {
        Ok(profile) => Ok((name, profile)),
        Err(problems) => Err(problems.first().map_or_else(
            || refused("agents/mistake", format!("the profile `{name}` is wrong")),
            wrong_agent,
        )),
    }
}
