//! What the agent of a session reports.

use std::path::Path;

use serde_json::Value;

use super::by_hand::Profiles;
use super::sessions::failed;
use super::{Service, stuck};
use crate::adapters::clock;
use crate::adapters::processes::{self, Process, variable};
use crate::config::profile::{self, agent::Agent};
use crate::domain::conversation::field as field_of;
use crate::domain::process::is_inside_another;
use crate::domain::session::{Event, SessionId, State};
use crate::domain::wait::Wait;
use crate::protocol::Failure;

/// The variable that leads each process of a session to its socket.
pub const SOCKET: &str = "AGENTS_ARMY_SOCKET";

/// The most bytes of the id of a conversation. A longer one is no id.
const LONGEST_ID: usize = 1024;

/// Take an event of this session, whatever else the text says. `caller` is the
/// process that reports it. An agent that runs inside the one of the session
/// changes nothing.
pub fn take(
    service: &Service,
    id: &SessionId,
    caller: Option<u32>,
    event: Event,
    text: &str,
) -> Result<(), Failure> {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The event was not kept.", &error))?;
    let Some(session) = sessions.iter().find(|session| session.id == *id) else {
        return Ok(());
    };
    let socket = service.sessions.socket_of(session);
    let profiles = Profiles::load(service);
    let is_of_the_session = |process: &Process| {
        variable(process.pid, SOCKET).is_some_and(|own| Path::new(&own) == socket)
    };
    let senders = caller.map_or_else(Vec::new, |caller| {
        profiles.senders_above(caller, is_of_the_session)
    });
    // Before the first event, the session has its oldest agent.
    let known = session
        .process
        .or_else(|| profiles.oldest(is_of_the_session));
    let line = known.map_or_else(Vec::new, processes::line_of);
    if is_inside_another(&senders, session.process, &line) {
        return Ok(());
    }
    let sender = senders.first().map(|sender| sender.id);
    let loaded = profile::load::<Agent>(&service.folders, &session.agent);
    // The session goes on with a profile that got a mistake later.
    let profile = loaded.and_then(|loaded| loaded.content.ok());
    let tells_turns = profile
        .as_ref()
        .map_or(session.state != State::Unknown, Agent::tells_turns);
    let report: Value = serde_json::from_str(text).unwrap_or_default();
    let conversation = profile
        .as_ref()
        .and_then(Agent::conversation_field)
        .and_then(|field| conversation(&report, field));
    let told = profile.and_then(|profile| profile.wait_in(event, &report));
    service.sessions.change(id, |session| {
        session.has_events = true;
        session.process = sender.or(session.process);
        session.wait = Wait::after(session.wait.as_ref(), event, told, |kind| Wait {
            number: stuck::next_number(service),
            kind,
            since: clock::now(),
            process: session
                .process
                .or_else(|| processes::first_with(SOCKET, &socket)),
        });
        session.state = if session.wait.is_some() {
            State::Stuck
        } else {
            session.state.after(event, tells_turns)
        };
        if conversation.is_some() {
            session.conversation = conversation;
        }
    })
}

/// Take an event of an agent that the user started by hand. `caller` is the
/// process that reports it.
pub fn take_by_hand(
    service: &Service,
    caller: u32,
    event: Event,
    text: &str,
) -> Result<(), Failure> {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The event was not kept.", &error))?;
    service
        .by_hand
        .take(service, &sessions, caller, event, text);
    Ok(())
}

/// The id of the conversation in the field of an event, such as `session.id`.
pub fn conversation(report: &Value, field: &str) -> Option<String> {
    let id = field_of(report, field)?;
    // It goes into the arguments and the paths of later commands.
    let is_id = |id: &&str| {
        !id.is_empty()
            && id.len() <= LONGEST_ID
            && !id.starts_with(['-', '.'])
            && !id.contains(|sign: char| sign.is_control() || sign == '/')
    };
    id.as_str().filter(is_id).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_id_counts_as_one() {
        let of = |text: &str, field: &str| {
            let report = serde_json::from_str(text).unwrap_or_default();
            conversation(&report, field)
        };
        let text = r#"{"session": {"id": "a-1", "n": 4}, "plain": "b"}"#;
        assert_eq!(of(text, "session.id").as_deref(), Some("a-1"));
        assert_eq!(of(text, "plain").as_deref(), Some("b"));
        for field in ["session", "session.n", "other", "plain.id"] {
            assert_eq!(of(text, field), None, "{field}");
        }
        for id in ["", "--resume=x", "../x", "a/b", "a\\nb"] {
            assert_eq!(of(&format!(r#"{{"id": "{id}"}}"#), "id"), None, "{id}");
        }
        let long = "a".repeat(LONGEST_ID + 1);
        assert_eq!(of(&format!(r#"{{"id": "{long}"}}"#), "id"), None);
        assert_eq!(of("no JSON", "id"), None);
    }
}
