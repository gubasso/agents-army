//! Whether a conversation that an event names is the own one of its soldier.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::process::ProcessId;
use super::soldier::Soldier;

/// The last conversation that the events of an agent gave, where it is not the own one of its
/// soldier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stray {
    pub conversation: String,
    /// The agent, where one is known. The word counts until its end.
    pub process: Option<ProcessId>,
}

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
    /// The soldier with this name has it or had it.
    Of(String),
    /// An agent that the user started by hand has it or had it.
    OfAnAgent {
        agent: Holder,
        /// Whether it runs with this conversation now.
        is_in_it: bool,
    },
    Old,
    Unsure,
}

/// Another one that has or had a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// A soldier, or an agent of the user that still runs.
    Named(String),
    /// An agent that the user started by hand, which ended. Another one can have its name
    /// now.
    Ended,
}

impl fmt::Display for Holder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => write!(f, "`{name}`"),
            Self::Ended => f.write_str("an agent that you started by hand, which ended"),
        }
    }
}

/// Look whether this conversation is the own one of a soldier, before the event that
/// names it counts. `by_hand` gives an agent of the user that has or had it, and `made`
/// looks at the file. Each one looks only where it decides.
pub fn check(
    soldier: &Soldier,
    soldiers: &[Soldier],
    conversation: &str,
    by_hand: impl FnOnce() -> Option<NotOwn>,
    made: impl FnOnce() -> Made,
) -> Result<(), NotOwn> {
    let had = |one: &Soldier| one.conversations.iter().any(|own| own == conversation);
    // The user can go on with it by hand, and it stays the one of the soldier.
    if had(soldier) {
        return Ok(());
    }
    if let Some(other) = soldiers.iter().find(|one| had(one)) {
        return Err(NotOwn::Of(other.name.to_string()));
    }
    if let Some(why) = by_hand() {
        return Err(why);
    }
    // The first event of a process gives the conversation that it started.
    let started_one = !soldier.run.has_events && soldier.conversation.is_none();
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

    use super::super::run::Run;
    use super::super::soldier::State;
    use super::*;

    fn soldier(name: &str, conversations: &[&str]) -> Soldier {
        let mut run = Run::in_the_state(State::Idle);
        run.has_events = !conversations.is_empty();
        serde_json::from_value(json!({
            "id": name, "name": name, "rank": "worker", "superior": "user",
            "agent": "robin", "profile": "robin", "run": run, "dir": "/shop",
            "project": null, "scope": null, "generation": 1,
            "conversation": conversations.last(), "conversations": conversations,
            "tab": null, "is_given_up": false,
            "instructions": { "order": null, "rules": [] },
        }))
        .unwrap()
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[test]
    fn only_a_new_file_that_no_soldier_had_is_the_own_one() {
        let soldiers = [
            soldier("one", &["a-1", "a-2"]),
            soldier("two", &["b-1", "b-2"]),
        ];
        let one = |id: &str, made: Made| check(&soldiers[0], &soldiers, id, || None, || made);
        // Each one that the soldier had counts, also an old one.
        for id in ["a-1", "a-2"] {
            assert_eq!(one(id, Made::BeforeTheStart), Ok(()));
        }
        // The one of another soldier does not, also an earlier one.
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
        let soldiers = [soldier("one", &[]), soldier("two", &["b"])];
        let first = |id: &str, made: Made| check(&soldiers[0], &soldiers, id, || None, || made);
        assert_eq!(first("c", Made::Unknown), Ok(()));
        assert_eq!(first("c", Made::BeforeTheStart), Err(NotOwn::Old));
        assert_eq!(first("b", Made::Unknown), Err(NotOwn::Of("two".to_owned())));
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[test]
    fn the_one_of_an_agent_of_the_user_is_not_free() {
        let soldiers = [soldier("one", &["b", "a"]), soldier("two", &[])];
        let why = NotOwn::OfAnAgent {
            agent: Holder::Named("agent-shop".to_owned()),
            is_in_it: true,
        };
        let agent = || Some(why.clone());
        let of = |own: usize, id: &str| {
            check(&soldiers[own], &soldiers, id, agent, || Made::AfterTheStart)
        };
        let refused = Err(why.clone());
        assert_eq!(of(0, "c"), refused);
        assert_eq!(of(1, "c"), refused);
        // The user can go on with one of a soldier, and it stays there.
        for id in ["a", "b"] {
            assert_eq!(of(0, id), Ok(()));
        }
    }
}
