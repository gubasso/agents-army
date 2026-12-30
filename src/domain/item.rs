//! What waits for the user. Each kind of work gives its items in this form, and
//! the list has one order.

use serde::{Deserialize, Serialize};

use super::failure::{Failed, OneFailure};
use super::question::Question;
use super::text::visible;
use super::wait::{Draft, Wait, WaitKind};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: ItemKind,
    pub r#box: ItemBox,
    /// The session that waits, or `None` where the program itself asks.
    pub session: Option<String>,
    /// One line that says what the item is.
    pub title: String,
    /// What the user has to know at first sight.
    pub mark: Option<String>,
    /// When it began to wait, in UTC and in whole seconds.
    pub since: String,
    /// When a failure came the last time. Every other item has none.
    pub last: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Decision,
    Stuck,
}

impl ItemKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Decision => "decision",
            Self::Stuck => "stuck",
        }
    }
}

/// The part of the list where the item stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemBox {
    Inbox,
    /// The user answered, and the session works on it.
    Sent,
}

/// The title of an item for an unsent text. No output of a command holds the text.
const UNSENT: &str = "draft: unsent text in the input line";

impl Item {
    /// The item of a session that waits, or `None` before it has a number.
    pub fn stuck(session: &str, agent: &str, wait: &Wait) -> Option<Self> {
        let number = wait.number?;
        let text = match wait.kind {
            // The agent takes new settings only at a start.
            WaitKind::Events => format!(
                "agents-army agent settings {agent}, and then agents-army restart {session}"
            ),
            _ => session.to_owned(),
        };
        Some(Self {
            id: format!("w{number}"),
            kind: ItemKind::Stuck,
            r#box: ItemBox::Inbox,
            session: Some(session.to_owned()),
            title: visible(&format!("{}: {text}", wait.kind.name())),
            mark: None,
            since: wait.since.clone(),
            last: None,
        })
    }

    /// The item of a session whose input line holds a text that stops a message, or `None`
    /// before it has a number.
    pub fn draft(session: &str, draft: &Draft) -> Option<Self> {
        let number = draft.number?;
        Some(Self {
            id: format!("w{number}"),
            kind: ItemKind::Stuck,
            r#box: ItemBox::Inbox,
            session: Some(session.to_owned()),
            title: UNSENT.to_owned(),
            mark: None,
            since: draft.since.clone(),
            last: None,
        })
    }

    /// The item of one or more failures, or `None` before it has a number. `session` is the
    /// present name.
    pub fn failure(session: Option<String>, failed: &Failed) -> Option<Self> {
        let number = failed.number?;
        let OneFailure { command, error, .. } = &failed.first;
        let command = if command.is_empty() {
            String::new()
        } else {
            format!("{command}: ")
        };
        Some(Self {
            id: format!("w{number}"),
            kind: ItemKind::Stuck,
            r#box: ItemBox::Inbox,
            session,
            title: visible(&format!("failure: {command}{error}")),
            mark: None,
            since: failed.first.at.clone(),
            last: Some(failed.last.at.clone()),
        })
    }

    /// The item of a question. `asker` is its present name.
    pub fn decision(question: &Question, asker: &str) -> Self {
        Self {
            id: question.id(),
            kind: ItemKind::Decision,
            r#box: if question.decision.is_some() {
                ItemBox::Sent
            } else {
                ItemBox::Inbox
            },
            session: Some(asker.to_owned()),
            title: visible(&question.content.question),
            mark: None,
            since: question.at.clone(),
            last: None,
        }
    }

    /// The letters and the number of the id, so that 10 comes after 9.
    fn id_in_parts(&self) -> (&str, u64) {
        let start = self.id.find(|sign: char| sign.is_ascii_digit());
        let (letters, number) = self.id.split_at(start.unwrap_or(self.id.len()));
        (letters, number.parse().unwrap_or(u64::MAX))
    }
}

/// The items from the oldest to the newest.
pub fn in_order(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by(|one, other| {
        let key = |item: &Item| item.since.clone();
        let by_time = key(one).cmp(&key(other));
        by_time.then_with(|| one.id_in_parts().cmp(&other.id_in_parts()))
    });
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(number: u64, kind: WaitKind, since: &str) -> Wait {
        Wait {
            number: Some(number),
            kind,
            since: since.to_owned(),
            process: None,
        }
    }

    // VERIFIES inbox:one-place-for-everything
    #[test]
    fn a_wait_names_its_kind_and_its_text() {
        let title = |kind| {
            Item::stuck("one", "ro\nbin", &wait(3, kind, ""))
                .unwrap()
                .title
        };
        assert_eq!(title(WaitKind::Dialog), "dialog: one");
        let settings = "events: agents-army agent settings ro\\nbin, \
            and then agents-army restart one";
        assert_eq!(title(WaitKind::Events), settings);
    }

    // VERIFIES inbox:go-to-a-stuck-session
    #[test]
    fn a_draft_has_a_fixed_title() {
        let draft = Draft {
            number: Some(4),
            since: String::new(),
        };
        let item = Item::draft("one", &draft).unwrap();
        assert_eq!(
            (&*item.id, &*item.title),
            ("w4", "draft: unsent text in the input line")
        );
        assert_eq!(item.kind, ItemKind::Stuck);
    }

    // VERIFIES inbox:one-place-for-everything
    #[test]
    fn the_oldest_item_comes_first() {
        let item = |number, since| {
            Item::stuck("one", "robin", &wait(number, WaitKind::Menu, since)).unwrap()
        };
        let (early, late) = ("2026-12-28T09:12:00Z", "2026-12-28T09:12:01Z");
        let items = in_order(vec![item(1, late), item(10, early), item(9, early)]);
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["w9", "w10", "w1"]);
    }
}
