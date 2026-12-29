//! The sessions as they are now.

use std::path::{Path, PathBuf};

use super::by_hand::ByHand;
use super::messages::caller_of;
use super::people::People;
use super::sessions::failed;
use super::{Caller, Service};
use crate::adapters::project::checkout_of;
use crate::domain::name::USER;
use crate::domain::party::PartyId;
use crate::domain::session::{Session, Superior, top_of_the_chain};
use crate::domain::text::visible;
use crate::protocol::{Answer, Exit, Failure, Listed, Me, Reply};

const NOT_SHOWN: &str = "The sessions were not shown.";
const NOT_KNOWN: &str = "The session was not shown.";

/// Every session, or the live ones, or the ones of one project.
pub fn list(service: &Service, caller: &Caller, live: bool, dir: Option<&str>) -> Answer {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed(NOT_SHOWN, &error))?;
    let known = root_of_the_caller(&sessions, caller);
    let project = dir.map(|dir| root_for_the_filter(dir, known)).transpose()?;
    let shown = sessions.iter().filter(|session| {
        (!live || session.is_live()) && (project.is_none() || session.project == project)
    });
    let shown = shown.map(|session| listed(&sessions, session));
    let by_hand = service.by_hand.look(service, &sessions);
    let by_hand = by_hand
        .iter()
        .filter(|agent| project.is_none() || agent.project == project);
    Ok(Reply::Sessions(
        shown.chain(by_hand.map(by_the_user)).collect(),
    ))
}

/// The root that a calling session opened with.
pub fn root_of_the_caller<'a>(sessions: &'a [Session], caller: &Caller) -> Option<&'a Path> {
    let Caller::Session(id) = caller else {
        return None;
    };
    let own = sessions.iter().find(|session| session.id == *id)?;
    own.project.as_deref()
}

fn root_for_the_filter(dir: &str, known: Option<&Path>) -> Result<PathBuf, Failure> {
    let failure = |why: String| {
        Failure::new(Exit::Failed, "sessions/no-project", NOT_SHOWN, why)
            .next("Give `--dir` a folder of a git repository with a main checkout.")
    };
    let checkout = checkout_of(Path::new(dir))
        .map_err(|error| failure(format!("`{}` cannot be read: {error}", visible(dir))))?
        .ok_or_else(|| failure(format!("`{}` is in no git repository", visible(dir))))?;
    checkout.root(known.as_slice()).ok_or_else(|| {
        let why = format!(
            "`{}` belongs to a repository with no main checkout there",
            visible(dir)
        );
        failure(why)
    })
}

/// The session that calls, with the order and the rules that it got last. The program
/// knows neither for an agent with no rank.
pub fn me(service: &Service, caller: &Caller, pid: Option<u32>) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_KNOWN, &error))?;
    let caller = caller_of(service, &people, caller, pid, NOT_KNOWN)?;
    if let Some(session) = people.session(&caller.id) {
        return Ok(Reply::Me(Me {
            session: listed(&people.sessions, session),
            instructions: session.instructions.clone(),
        }));
    }
    let mut by_hand = people.by_hand.iter();
    let agent = by_hand.find(|agent| caller.id == PartyId::ByHand(agent.id));
    let agent = agent.ok_or_else(|| {
        let why = "the user is no session";
        let failure = Failure::new(Exit::Failed, "service/only-a-session", NOT_KNOWN, why);
        failure.next("Run `agents-army list`, which shows each session.")
    })?;
    Ok(Reply::Me(Me {
        session: by_the_user(agent),
        instructions: None,
    }))
}

fn listed(all: &[Session], session: &Session) -> Listed {
    Listed {
        name: session.name.to_string(),
        rank: Some(session.rank),
        superior: superior_name(all, &session.superior),
        task: None,
        agent: session.agent.clone(),
        state: session.state,
        dir: session.dir.display().to_string(),
        scope: session.scope.clone(),
        generation: session.generation,
        context_tokens: None,
        chain: top_of_the_chain(all, session).name.to_string(),
        older_rules: false,
    }
}

/// An agent that the user started by hand.
fn by_the_user(agent: &ByHand) -> Listed {
    Listed {
        name: agent.name.to_string(),
        rank: None,
        superior: USER.to_owned(),
        task: None,
        agent: agent.agent.clone(),
        state: agent.state,
        dir: agent.dir.display().to_string(),
        scope: None,
        generation: 1,
        context_tokens: None,
        chain: agent.name.to_string(),
        older_rules: false,
    }
}

/// The name of a superior. The user takes the place of one that is gone.
fn superior_name(all: &[Session], superior: &Superior) -> String {
    let found = match superior {
        Superior::User => None,
        Superior::Session(id) => all.iter().find(|session| session.id == *id),
    };
    found.map_or_else(|| USER.to_owned(), |session| session.name.to_string())
}
