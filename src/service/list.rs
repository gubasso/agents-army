//! The sessions as they are now.

use std::path::{Path, PathBuf};

use super::by_hand::ByHand;
use super::messages::caller_of;
use super::people::People;
use super::sessions::failed;
use super::{Caller, Service};
use crate::adapters::processes;
use crate::adapters::project::checkout_of;
use crate::domain::brief::{self, Author, Place};
use crate::domain::name::USER;
use crate::domain::party::PartyId;
use crate::domain::session::{KeptBrief, Session, State, Superior, top_of_the_chain};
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
    let agent_runs = |session: &Session| match session.state {
        State::Ended => false,
        // The process of a tab runs this program until it becomes the agent.
        State::Starting => session
            .first
            .is_some_and(|first| processes::runs(first) && !processes::runs_this_program(first)),
        _ => true,
    };
    let shown = sessions.iter().filter(|session| {
        (!live || agent_runs(session)) && (project.is_none() || session.project == project)
    });
    let shown = shown.map(|session| listed(&sessions, session));
    let by_hand = service.by_hand.look(service, &sessions);
    let by_hand = by_hand
        .iter()
        .filter(|agent| project.is_none() || agent.project == project);
    let shown = shown.chain(by_hand.map(by_the_user)).collect();
    Ok(Reply::Sessions(chain_by_chain(shown)))
}

/// Put the sessions of one chain together. The chains and the sessions in each of
/// them keep their order.
fn chain_by_chain(mut sessions: Vec<Listed>) -> Vec<Listed> {
    let mut chains: Vec<String> = Vec::new();
    for session in &sessions {
        if !chains.contains(&session.chain) {
            chains.push(session.chain.clone());
        }
    }
    sessions.sort_by_key(|session| chains.iter().position(|chain| *chain == session.chain));
    sessions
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
        let order = session.instructions.order.as_ref();
        return Ok(Reply::Me(Box::new(Me {
            session: listed(&people.sessions, session),
            scope_line: Some(scope_line(service, session)),
            author_line: order.and_then(|order| author_line(&people, session, order)),
            instructions: Some(session.instructions.clone()),
        })));
    }
    let mut by_hand = people.by_hand.iter();
    let agent = by_hand.find(|agent| caller.id == PartyId::ByHand(agent.id));
    let agent = agent.ok_or_else(|| {
        let why = "the user is no session";
        let failure = Failure::new(Exit::Failed, "service/only-a-session", NOT_KNOWN, why);
        failure.next("Run `agents-army list`, which shows each session.")
    })?;
    Ok(Reply::Me(Box::new(Me {
        session: by_the_user(agent),
        scope_line: None,
        author_line: None,
        instructions: None,
    })))
}

/// The line that names the author of a brief, with the present name. A brief that the
/// program wrote has none.
fn author_line(people: &People, session: &Session, order: &KeptBrief) -> Option<String> {
    let id = &order.author.id;
    match id {
        PartyId::Program => None,
        PartyId::User => Some(brief::author_line(None)),
        PartyId::Session(_) | PartyId::ByHand(_) => {
            let own = PartyId::Session(session.id.clone());
            Some(brief::author_line(Some(&Author {
                name: &people.now(&order.author).name,
                was_the_superior: order.is_from_the_superior,
                is_the_superior: people.is_the_superior(id, &own),
            })))
        }
    }
}

/// The line with the scope of a session, as its first message holds it.
pub fn scope_line(service: &Service, session: &Session) -> String {
    let place = Place {
        project: session.project.as_deref(),
        dir: &session.dir,
        home: &service.folders.home,
    };
    brief::scope_line(session.rank, session.scope.as_deref(), &place)
}

fn listed(all: &[Session], session: &Session) -> Listed {
    Listed {
        name: session.name.to_string(),
        rank: Some(session.rank),
        superior: superior_name(all, &session.superior),
        task: None,
        agent: session.agent.clone(),
        conversation: session.conversation.clone(),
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
        conversation: agent.conversation.clone(),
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
