//! The wait of a session for the user.

use serde::{Deserialize, Serialize};

use super::process::ProcessId;
use super::session::Event;

/// Why a session waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WaitKind {
    Permission,
    Dialog,
    Menu,
    /// The agent does not tell the kind.
    Unknown,
    /// No event of the agent arrived.
    Events,
}

impl WaitKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Dialog => "dialog",
            Self::Menu => "menu",
            Self::Unknown => "unknown",
            Self::Events => "events",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wait {
    /// No other wait has it. It is `None` until the item of the wait gets one.
    pub number: Option<u64>,
    pub kind: WaitKind,
    /// When it began, in UTC and in whole seconds.
    pub since: String,
    /// The process whose end is the end of the agent, where one is known.
    pub process: Option<ProcessId>,
}

/// A text in the input line of a session that stops a message. The text itself
/// stands in no file and no output of a command, because anybody can keep those.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// No wait and no other draft has it. It is `None` until the item gets one.
    pub number: Option<u64>,
    /// When the program found it, in UTC and in whole seconds.
    pub since: String,
}

impl Wait {
    /// The wait after an event. `told` is the kind that the event tells, or a
    /// menu for a tool that opens one. Only another event than `needs_user` shows
    /// that the agent goes on.
    pub fn after(
        before: Option<&Self>,
        event: Event,
        told: Option<WaitKind>,
        new: impl FnOnce(WaitKind) -> Self,
    ) -> Option<Self> {
        match (event, before) {
            (Event::NeedsUser, Some(before)) if before.kind != WaitKind::Events => {
                // The tool said it already, and this event does not say it.
                let is_menu = before.kind == WaitKind::Menu;
                let or_else = if is_menu {
                    WaitKind::Menu
                } else {
                    WaitKind::Unknown
                };
                Some(Self {
                    kind: told.unwrap_or(or_else),
                    ..before.clone()
                })
            }
            (Event::NeedsUser, _) => Some(new(told.unwrap_or(WaitKind::Unknown))),
            (Event::Tool, _) => told.map(new),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind and the number after each event. A new wait has the number 2.
    fn after(
        before: Option<WaitKind>,
        event: Event,
        told: Option<WaitKind>,
    ) -> Option<(WaitKind, u64)> {
        let wait = |number| {
            move |kind| Wait {
                number: Some(number),
                kind,
                since: String::new(),
                process: None,
            }
        };
        let before = before.map(wait(1));
        let after = Wait::after(before.as_ref(), event, told, wait(2));
        after.map(|wait| (wait.kind, wait.number.unwrap()))
    }

    // VERIFIES agents:stuck-session-is-noticed
    #[test]
    fn the_event_tells_the_kind() {
        use WaitKind::{Dialog, Events, Menu, Permission, Unknown};
        for (before, told, expected) in [
            (None, Some(Permission), (Permission, 2)),
            (None, None, (Unknown, 2)),
            (Some(Permission), Some(Permission), (Permission, 1)),
            // The event after the tool changes a menu only with a kind of its own.
            (Some(Menu), None, (Menu, 1)),
            (Some(Menu), Some(Dialog), (Dialog, 1)),
            (Some(Permission), None, (Unknown, 1)),
            (Some(Events), Some(Dialog), (Dialog, 2)),
        ] {
            let found = after(before, Event::NeedsUser, told);
            assert_eq!(found, Some(expected), "{before:?} {told:?}");
        }
    }

    // VERIFIES agents:stuck-session-is-noticed
    #[test]
    fn each_other_event_ends_the_wait() {
        for event in Event::ALL {
            if event != Event::NeedsUser {
                assert_eq!(
                    after(Some(WaitKind::Dialog), event, None),
                    None,
                    "{event:?}"
                );
            }
        }
        let menu = after(None, Event::Tool, Some(WaitKind::Menu));
        assert_eq!(menu, Some((WaitKind::Menu, 2)));
    }
}
