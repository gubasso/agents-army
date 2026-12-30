//! Whether a conversation that an event names is the own one of its session.

use super::session::Session;

/// When the file of a conversation was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// After the start of the agent, or not yet.
    AfterTheStart,
    BeforeTheStart,
    /// Nobody can tell.
    Unknown,
}

/// Why a conversation is not the own one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotOwn {
    /// The session with this name has it or had it.
    Of(String),
    Old,
    Unsure,
}

/// Look whether this conversation is the own one of a session, before the event that
/// names it counts. `made` looks at the file, and only where that decides.
pub fn check(
    session: &Session,
    sessions: &[Session],
    conversation: &str,
    made: impl FnOnce() -> Made,
) -> Result<(), NotOwn> {
    let had = |one: &Session| one.conversations.iter().any(|own| own == conversation);
    if had(session) {
        return Ok(());
    }
    if let Some(other) = sessions.iter().find(|one| had(one)) {
        return Err(NotOwn::Of(other.name.to_string()));
    }
    // The first event of a process gives the conversation that it started.
    let started_one = !session.has_events && session.conversation.is_none();
    match made() {
        Made::AfterTheStart => Ok(()),
        Made::Unknown if started_one => Ok(()),
        Made::Unknown => Err(NotOwn::Unsure),
        Made::BeforeTheStart => Err(NotOwn::Old),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn session(name: &str, conversations: &[&str]) -> Session {
        serde_json::from_value(json!({
            "id": name, "name": name, "rank": "worker", "superior": "user",
            "agent": "robin", "profile": "robin", "state": "idle", "dir": "/shop",
            "project": null, "scope": null, "generation": 1,
            "conversation": conversations.last(), "conversations": conversations,
            "tab": null, "has_events": !conversations.is_empty(), "is_given_up": false,
            "instructions": { "order": null, "rules": [] },
        }))
        .unwrap()
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[test]
    fn only_a_new_file_that_no_session_had_is_the_own_one() {
        let sessions = [
            session("one", &["a-1", "a-2"]),
            session("two", &["b-1", "b-2"]),
        ];
        let one = |id: &str, made: Made| check(&sessions[0], &sessions, id, || made);
        // Each one that the session had counts, also an old one.
        for id in ["a-1", "a-2"] {
            assert_eq!(one(id, Made::BeforeTheStart), Ok(()));
        }
        // The one of another session does not, also an earlier one.
        for id in ["b-1", "b-2"] {
            let other = Err(NotOwn::Of("two".to_owned()));
            assert_eq!(one(id, Made::AfterTheStart), other);
        }
        assert_eq!(one("c", Made::AfterTheStart), Ok(()));
        assert_eq!(one("c", Made::BeforeTheStart), Err(NotOwn::Old));
        assert_eq!(one("c", Made::Unknown), Err(NotOwn::Unsure));
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[test]
    fn the_first_event_gives_a_conversation_of_unknown_age() {
        let sessions = [session("one", &[]), session("two", &["b"])];
        let first = |id: &str, made: Made| check(&sessions[0], &sessions, id, || made);
        assert_eq!(first("c", Made::Unknown), Ok(()));
        assert_eq!(first("c", Made::BeforeTheStart), Err(NotOwn::Old));
        assert_eq!(first("b", Made::Unknown), Err(NotOwn::Of("two".to_owned())));
    }
}
