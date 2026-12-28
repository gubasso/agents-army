//! The sessions as they are now.

use std::path::Path;

use super::by_hand::ByHand;
use super::sessions::failed;
use super::{Caller, Service, rules};
use crate::adapters::project::root_of;
use crate::config::Context;
use crate::domain::name::USER;
use crate::domain::session::{Session, Superior, top_of_the_chain};
use crate::domain::text::visible;
use crate::protocol::{Answer, Exit, Failure, Listed, Me, Reply};

const NOT_SHOWN: &str = "The sessions were not shown.";
const NOT_KNOWN: &str = "The session was not shown.";

/// Every session, or the live ones, or the ones of one project.
pub fn list(service: &Service, live: bool, dir: Option<&str>) -> Answer {
    let project = dir.map(root_for_the_filter).transpose()?;
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed(NOT_SHOWN, &error))?;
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

fn root_for_the_filter(dir: &str) -> Result<std::path::PathBuf, Failure> {
    let failure = |why: String| {
        Failure::new(Exit::Failed, "sessions/no-project", NOT_SHOWN, why)
            .next("Give `--dir` a folder of a git repository.")
    };
    root_of(Path::new(dir))
        .map_err(|error| failure(format!("`{}` cannot be read: {error}", visible(dir))))?
        .ok_or_else(|| failure(format!("`{}` is in no git repository", visible(dir))))
}

/// The session that calls, with the rules that a new one in its place would get.
pub fn me(service: &Service, caller: &Caller) -> Answer {
    let Caller::Session(id) = caller else {
        let why = "the user is no session";
        let failure = Failure::new(Exit::Failed, "service/only-a-session", NOT_KNOWN, why);
        return Err(failure.next("Run `agents-army list`, which shows each session."));
    };
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed(NOT_KNOWN, &error))?;
    let session = sessions.iter().find(|session| session.id == *id);
    let session = session.ok_or_else(|| {
        let why = "the calling session has no record";
        Failure::new(Exit::Failed, "sessions/unknown", NOT_KNOWN, why)
    })?;
    // A home that is gone belongs to no project.
    let project = session.project.as_ref().filter(|_| session.dir.is_dir());
    let context = project.map_or(Context::General, |_| {
        Context::Folder(session.dir.display().to_string())
    });
    let rules = rules::of_the_rank(&service.folders, session.rank, &context, NOT_KNOWN)?;
    Ok(Reply::Me(Me {
        session: listed(&sessions, session),
        rules,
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
