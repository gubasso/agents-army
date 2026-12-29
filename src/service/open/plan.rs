//! What an opening does, before it changes something.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::home::{self, HomeFolder};
use super::{NOT_OPENED, refused};
use crate::config::profile::agent::Agent;
use crate::config::{Configuration, Context};
use crate::domain::brief::Brief;
use crate::domain::enabled::{Enabled, is_id};
use crate::domain::home::Home;
use crate::domain::name::{NoName, SessionName, USER, not_in_use, of_the_rank};
use crate::domain::party::{Party, PartyId};
use crate::domain::rank::Rank;
use crate::domain::session::{Session, Superior, Wanted, captains, fitting, top_of_the_chain};
use crate::domain::text::visible;
use crate::protocol::{Exit, Failure, GivenBrief, Order};
use crate::service::Service;
use crate::service::by_hand::{ByHand, of_the_project};
use crate::service::config::{home_in, must_be_right, wrong_home};
use crate::service::people::People;
use crate::service::sessions::{failed, unknown};
use crate::service::{agents, places};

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
    pub agent: Enabled,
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
        no_value_is_an_option(order)?;
        let is_user = caller.id == PartyId::User;
        let rank = order.rank.or_else(|| is_user.then_some(Rank::Captain));
        let rank = rank
            .ok_or_else(|| wrong_use("sessions/rank", "a session names the rank that it opens"))?;
        let name = order.name.as_deref().map(SessionName::parse).transpose();
        let name = name.map_err(|error| wrong_name(&error))?;
        if let Some(name) = &name {
            name.fits(rank, None).map_err(|error| wrong_name(&error))?;
        }
        if let Some(id) = order.agent.as_deref().filter(|id| !is_id(id)) {
            let why = format!(
                "`{}` is no id of an agent. An id has 1 to 64 characters of `a-z`, `0-9`, and `-`",
                visible(id)
            );
            let next = "Give an id of `agents-army agent list` with `--agent`.";
            return Err(wrong_use("agents/id", why).next(next));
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
            Some(scope) if of_the_rank(rank, None, Some(scope)) == Err(NoName::Empty) => {
                // Only the scope of a helper gives a name.
                if rank.needs_a_scope() {
                    let why = "a scope holds at least one letter or digit, for the name";
                    return Err(wrong_use("sessions/scope", why));
                }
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
        let has_its_home = matches!(rank, Rank::General | Rank::Colonel | Rank::Aide);
        if caller.is_none() && has_its_home && order.dir.is_some() {
            let why = format!(
                "the program gives the rank `{}` its folder, so it takes no `<dir>`",
                rank.name()
            );
            return Err(wrong_use("sessions/dir", why).next("Leave the folder out."));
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
            (Some(given), _) => {
                must_be_reachable(service, &people.sessions, given)?;
                let brief = if is_user {
                    Brief::of_the_user(&given.text)
                } else {
                    Brief::parse(&given.text).map(Some)
                };
                brief.map_err(|error| {
                    refused("sessions/brief", error.to_string())
                        .next("Write an order below `## Order`, and its end below `## Done when`.")
                })?
            }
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

/// Another program can read a value that starts with `-` as an option.
fn no_value_is_an_option(order: &Order) -> Result<(), Failure> {
    for (option, value) in [
        ("--name", &order.name),
        ("--scope", &order.scope),
        ("--desktop", &order.desktop),
    ] {
        if let Some(value) = value.as_deref().filter(|value| value.starts_with('-')) {
            let why = format!(
                "the value of `{option}` starts with `-`: `{}`",
                visible(value)
            );
            let failure = wrong_use("sessions/option", why);
            return Err(failure.next("Give a value that starts with another character."));
        }
    }
    Ok(())
}

/// A brief comes from stdin, or from the scratch folder of any session.
fn must_be_reachable(
    service: &Service,
    sessions: &[Session],
    given: &GivenBrief,
) -> Result<(), Failure> {
    if let Some(file) = &given.file {
        let is_inside = |session: &Session| {
            let scratch = service.folders.scratch(session.name.as_str());
            let scratch = std::fs::canonicalize(&scratch).unwrap_or(scratch);
            file.path.starts_with(scratch)
        };
        // A second name of a file can stand outside the folder.
        if !sessions.iter().any(is_inside) || file.names > 1 {
            let path = file.path.display().to_string();
            let why = format!(
                "`{}` is no file of the scratch folder of a session",
                visible(&path)
            );
            let next = "Give the brief on stdin, with `--brief -`, or from the scratch folder of \
                        a session.";
            return Err(refused("sessions/brief-file", why).next(next));
        }
    }
    Ok(())
}

/// Decide what to do with the sessions, the files, and the configuration as they
/// are now. It changes nothing.
pub fn plan(service: &Service, draft: &Draft<'_>) -> Result<Plan, Failure> {
    let general = right_configuration(service, &Context::General)?;
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed(NOT_OPENED, &error))?;
    let above = superior(draft, &sessions)?;
    must_be_allowed(draft, above.as_ref(), &sessions)?;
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
    let home = home::find(
        Home::of(draft.rank, above.as_ref().map(|session| session.rank)),
        folders,
        (above.as_ref(), draft.caller.as_ref()),
        || home_of_the_general(service, &general),
        draft.rank == Rank::Aide,
    )?;
    let configuration = match &home.project {
        Some(project) => {
            right_configuration(service, &Context::Root(project.display().to_string()))?
        }
        None => general,
    };
    let superior = above.as_ref().map_or(Superior::User, |session| {
        Superior::Session(session.id.clone())
    });
    let of_the_scope = draft.order.scope.as_deref();
    let of_the_scope = of_the_scope.filter(|_| draft.rank.needs_a_scope());
    // Without a scope, the folder where the session works gives the name.
    let after = of_the_scope.or(home.name_of_the_folder.as_deref());
    let own_name = of_the_rank(draft.rank, captain, after);
    let wanted = Wanted {
        rank: draft.rank,
        superior: &superior,
        dir: &home.dir,
        project: home.project.as_ref(),
        scope: draft.order.scope.as_deref(),
        name_of_the_scope: own_name.as_ref().ok().filter(|_| of_the_scope.is_some()),
        by_the_user: draft.caller.is_none(),
        names_the_superior: draft.order.superior.is_some(),
    };
    // A mistake in what the order names counts also where a session fits and nothing
    // opens.
    let asked = draft.order.agent.as_deref();
    let folders = &service.folders;
    let agent = agents::choose(folders, &configuration, draft.rank, asked, NOT_OPENED)?;
    // A session in the terminal of the user needs no other terminal and no desktop.
    if !draft.order.is_here {
        places::must_exist(folders, &configuration, NOT_OPENED)?;
    }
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
    // The look for a session that fits comes first, so none fits here.
    if let Some(project) = home.project.as_ref().filter(|_| offers_an_agent(draft)) {
        let enabled = configuration.agents().unwrap_or_default();
        must_not_leave_out(&of_the_project(&by_hand, project), &enabled, draft)?;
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
            let name = own_name.and_then(|name| not_in_use(&name, is_in_use));
            name.map_err(|error| no_name(&error, after))?
        }
    };
    let profile = agents::profile_of(folders, &configuration, &agent, NOT_OPENED)?;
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

/// The refusal of a folder or a scope that gives no name to a session.
fn no_name(error: &NoName, after: Option<&str>) -> Failure {
    let why = match (error, after) {
        (NoName::Empty, Some(folder)) => format!(
            "the folder `{}` has no letter and no digit for the name of the session",
            visible(folder)
        ),
        _ => error.to_string(),
    };
    refused("sessions/no-name", why).next("Give a name with `--name`.")
}

/// Whether the user hears first about the agents that they started by hand.
const fn offers_an_agent(draft: &Draft<'_>) -> bool {
    let works_on_a_project = matches!(draft.rank, Rank::Captain | Rank::Lieutenant | Rank::Worker);
    works_on_a_project && draft.caller.is_none() && !draft.order.is_new
}

/// The user can adopt an agent of the project in place of a new session.
fn must_not_leave_out(
    agents: &[&ByHand],
    enabled: &[Enabled],
    draft: &Draft<'_>,
) -> Result<(), Failure> {
    if agents.is_empty() {
        return Ok(());
    }
    let command = |agent: &ByHand, id: Option<&str>| {
        let mut words = vec![
            "agents-army",
            "adopt",
            agent.name.as_str(),
            draft.rank.name(),
        ];
        for (option, value) in [
            ("--agent", id),
            ("--superior", draft.order.superior.as_deref()),
            ("--scope", draft.order.scope.as_deref()),
        ] {
            if let Some(value) = value {
                words.extend([option, value]);
            }
        }
        // No argument of a command holds a NUL character.
        shlex::try_join(words).unwrap_or_default()
    };
    let mut why = "agents that you started by hand run in this project".to_owned();
    let mut commands = Vec::new();
    for agent in agents {
        match agent.choices(enabled)[..] {
            [] => {
                let profiles = agent.profiles.join("`, `");
                let _ = write!(
                    why,
                    ". `{}` has the profile `{profiles}`, and no entry of `agents.list` has it",
                    agent.name
                );
            }
            // Only here is it sure which command starts the agent again.
            [_] if agent.profiles.len() == 1 => commands.push(command(agent, None)),
            ref all => commands.extend(all.iter().map(|one| command(agent, Some(&one.id)))),
        }
    }
    let next = if commands.is_empty() {
        "Add an entry with this profile to `agents.list`, or open a new session with `--new`."
    } else {
        "Adopt one with its command below, or open a new session with `--new`."
    };
    let mut failure = refused("sessions/by-hand", why).next(next);
    failure.commands = commands.into();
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
        let chain = words_for_the_chain(sessions, first);
        let why = format!("`{name}` is a captain of this project already, {chain}");
        return Err(refused("chain/captain", why).next(format!("Use `{name}`.")));
    }
    let others = captains.in_other_chains.into_iter();
    let warning = |captain: &Session| {
        let chain = words_for_the_chain(sessions, captain);
        format!(
            "`{}` is a captain of this project too, {chain}",
            captain.name
        )
    };
    Ok(others.map(warning).collect())
}

/// The chain of a captain, as the end of a sentence.
fn words_for_the_chain(sessions: &[Session], captain: &Session) -> String {
    let top = top_of_the_chain(sessions, captain);
    if top.id == captain.id {
        format!("and leads a chain of its own under the {USER}")
    } else {
        format!("in the chain of `{}`", top.name)
    }
}

/// Refuse a superior that the table of the ranks does not allow.
fn must_be_allowed(
    draft: &Draft<'_>,
    superior: Option<&Session>,
    sessions: &[Session],
) -> Result<(), Failure> {
    let rank = draft.rank;
    if rank.stands_under(superior.map(|session| session.rank)) {
        // A general that ended can come back, and a colonel does not wait for it.
        return match rank {
            Rank::Colonel => the_general_that_runs(draft, sessions).map(|_| ()),
            _ => Ok(()),
        };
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
        let agent = agents::with_the_id(configuration, &ended.agent, NOT_OPENED)?;
        agents::profile_of(&service.folders, configuration, &agent, NOT_OPENED)?;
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

/// The configuration of one context. A mistake that stops everything can show only in
/// the context of its project.
fn right_configuration(service: &Service, context: &Context) -> Result<Configuration, Failure> {
    let configuration = Configuration::load(&service.folders, context)
        .map_err(|error| refused("sessions/no-folder", error.to_string()))?;
    must_be_right(&configuration, NOT_OPENED)?;
    Ok(configuration)
}

/// The session above the new one, or `None` for the user.
fn superior(draft: &Draft<'_>, sessions: &[Session]) -> Result<Option<Session>, Failure> {
    if let Some(name) = &draft.order.superior {
        return named_superior(name, sessions);
    }
    if draft.caller.is_some() || !draft.rank.needs_a_scope() {
        return Ok(draft.caller.clone());
    }
    Ok(Some(the_general_that_runs(draft, sessions)?.clone()))
}

fn the_general_that_runs<'a>(
    draft: &Draft<'_>,
    sessions: &'a [Session],
) -> Result<&'a Session, Failure> {
    let mut live = sessions.iter().filter(|session| session.is_live());
    let general = live.find(|session| session.rank == Rank::General);
    general.ok_or_else(|| {
        let why = format!(
            "the rank `{}` stands under the general, and no general runs",
            draft.rank.name()
        );
        refused("chain/no-general", why).next("Open one with `agents-army open general`.")
    })
}

/// The superior that the user names. One that ended counts too, because it can come
/// back.
fn named_superior(name: &str, sessions: &[Session]) -> Result<Option<Session>, Failure> {
    if name == USER {
        return Ok(None);
    }
    // A session that never ran leads nothing, and it leaves the list soon.
    let there = sessions.iter().filter(|session| !session.is_given_up);
    // The general can have another name, and an earlier one can be in the list too.
    let is_general = |one: &&Session| one.rank == Rank::General;
    let mut generals = there.clone().rev().filter(is_general);
    let general = generals.clone().find(|one| one.is_live());
    let general = general.or_else(|| generals.next());
    let superior = if name == Rank::General.name() {
        general
    } else {
        there.clone().find(|one| one.name.as_str() == name)
    };
    let Some(superior) = superior else {
        let live = there.filter(|session| session.is_live());
        let names: Vec<String> = live.map(|session| session.name.to_string()).collect();
        return Err(unknown(name, &names, NOT_OPENED));
    };
    Ok(Some(superior.clone()))
}

/// The program makes only the default folder.
fn home_of_the_general(service: &Service, general: &Configuration) -> Result<PathBuf, Failure> {
    if let Some(problem) = wrong_home(&service.folders, general) {
        let why = problem.text();
        let failure = Failure::new(Exit::Configuration, "sessions/no-folder", NOT_OPENED, why);
        return Err(failure.next(problem.next));
    }
    let home = home_in(&service.folders, general);
    // The folder of a session is a real path, as in a project.
    match std::fs::canonicalize(&home) {
        Ok(home) if home.is_dir() => Ok(home),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !Path::is_symlink(&home) => {
            Ok(home)
        }
        _ => {
            let home = home.display().to_string();
            let why = format!(
                "`{}`, the default of `general.home`, is no folder",
                visible(&home)
            );
            Err(refused("sessions/no-folder", why).next("Give the key another folder."))
        }
    }
}
