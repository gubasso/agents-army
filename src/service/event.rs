//! What the agent of a session reports.

use serde_json::Value;

use super::Service;
use super::sessions::failed;
use crate::config::profile::{self, agent::Agent};
use crate::domain::session::{Event, SessionId, State};
use crate::protocol::Failure;

/// The most bytes of the id of a conversation. A longer one is no id.
const LONGEST_ID: usize = 1024;

/// Take an event of this session, whatever else the text says.
pub fn take(service: &Service, id: &SessionId, event: Event, text: &str) -> Result<(), Failure> {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The event was not kept.", &error))?;
    let Some(session) = sessions.iter().find(|session| session.id == *id) else {
        return Ok(());
    };
    let loaded = profile::load::<Agent>(&service.folders, &session.agent);
    // The session goes on with a profile that got a mistake later.
    let profile = loaded.and_then(|loaded| loaded.content.ok());
    let tells_turns = profile
        .as_ref()
        .map_or(session.state != State::Unknown, Agent::tells_turns);
    let conversation = profile
        .as_ref()
        .and_then(Agent::conversation_field)
        .and_then(|field| conversation(text, field));
    service.sessions.change(id, |session| {
        session.state = session.state.after(event, tells_turns);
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
pub fn conversation(text: &str, field: &str) -> Option<String> {
    let event: Value = serde_json::from_str(text).ok()?;
    let id = field
        .split('.')
        .try_fold(&event, |value, name| value.get(name))?;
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
        let of = |text: &str, field: &str| conversation(text, field);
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
