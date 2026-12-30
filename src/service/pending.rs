//! What waits for the user now.

use super::messages::caller_of;
use super::people::People;
use super::sessions::failed;
use super::{Caller, Service};
use crate::domain::failure::Group;
use crate::domain::item::{Item, ItemBox, in_order};
use crate::domain::party::PartyId;
use crate::domain::question::Question;
use crate::domain::rank::Rank;
use crate::domain::session::{Session, is_below};
use crate::protocol::{Answer, Reply};

const NOT_SHOWN: &str = "The items were not shown.";

/// An item, with who it belongs to.
struct Waiting {
    item: Item,
    /// The session of the item, or `None` where the program itself asks.
    of: Option<PartyId>,
    /// The aides that got it.
    helpers: Vec<PartyId>,
}

/// The items, the oldest one first: every one for the user, and for a session the ones
/// that its reminder counts.
pub fn list(service: &Service, caller: &Caller, pid: Option<u32>) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_SHOWN, &error))?;
    let reader = caller_of(service, &people, caller, pid, NOT_SHOWN)?.id;
    let all = all(service, &people).into_iter();
    let items = if reader == PartyId::User {
        all.map(|one| one.item).collect()
    } else {
        all.filter(|one| counts_for(one, &reader, &people.sessions))
            .map(|one| one.item)
            .collect()
    };
    Ok(Reply::Items(in_order(items)))
}

/// How many items the reminder of this session or this agent counts.
pub fn count(service: &Service, people: &People, reader: &PartyId) -> usize {
    let all = all(service, people);
    all.iter()
        .filter(|one| counts_for(one, reader, &people.sessions))
        .count()
}

/// Whether the reminder of the reader counts this item. The user did not work on it
/// yet. The general has every one, and each other session has its own ones, the ones of
/// the sessions below it, and the questions that it got as an aide.
fn counts_for(one: &Waiting, reader: &PartyId, sessions: &[Session]) -> bool {
    let find = |id: &PartyId| {
        let PartyId::Session(id) = id else {
            return None;
        };
        sessions.iter().find(|session| session.id == *id)
    };
    let above = find(reader);
    let is_the_general = above.is_some_and(|above| above.rank == Rank::General);
    let is_below = || {
        let session = one.of.as_ref().and_then(find);
        session.zip(above).is_some_and(|(session, above)| {
            // The session itself is not below it.
            is_below(sessions, session, &above.id)
        })
    };
    one.item.r#box == ItemBox::Inbox
        && (is_the_general
            || one.of.as_ref() == Some(reader)
            || one.helpers.contains(reader)
            || is_below())
}

fn all(service: &Service, people: &People) -> Vec<Waiting> {
    let mut all = Vec::new();
    let mut add = |item: Item, of: PartyId, helpers: Vec<PartyId>| {
        all.push(Waiting {
            item,
            of: Some(of),
            helpers,
        });
    };
    for one in &people.sessions {
        let name = one.name.as_str();
        let stuck = one
            .wait
            .as_ref()
            .and_then(|wait| Item::stuck(name, &one.agent, wait));
        let draft = one.draft.as_ref();
        let draft = draft.and_then(|draft| Item::draft(name, draft));
        for item in stuck.into_iter().chain(draft) {
            add(item, PartyId::Session(one.id.clone()), Vec::new());
        }
    }
    for one in &people.by_hand {
        let name = one.name.as_str();
        let stuck = one
            .wait
            .as_ref()
            .and_then(|wait| Item::stuck(name, &one.agent, wait));
        let draft = one.draft.as_ref();
        let draft = draft.and_then(|draft| Item::draft(name, draft));
        for item in stuck.into_iter().chain(draft) {
            add(item, PartyId::ByHand(one.id), Vec::new());
        }
    }
    let questions = service.questions.all();
    for one in questions.values() {
        let one: &Question = one;
        let item = Item::decision(one, &people.now(&one.asker).name);
        let helpers = one.helpers.iter().map(|helper| helper.aide.id.clone());
        add(item, one.asker.id.clone(), helpers.collect());
    }
    for one in service.failures.all() {
        let of = match &one.group {
            Group::OfASession(id) => Some(PartyId::Session(id.clone())),
            Group::OfNoSession | Group::Same { .. } => None,
        };
        let now = of.as_ref().map(|of| {
            let session = people.session(of);
            session.map_or_else(|| one.last.caller.clone(), |one| one.name.to_string())
        });
        all.extend(Item::failure(now, &one).map(|item| Waiting {
            item,
            of,
            helpers: Vec::new(),
        }));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::item::ItemKind;
    use crate::domain::session::SessionId;

    fn session(id: &str, rank: &str, superior: &str) -> Session {
        let superior = match superior {
            "user" => serde_json::json!("user"),
            id => serde_json::json!({ "session": id }),
        };
        serde_json::from_value(serde_json::json!({
            "id": id, "name": format!("s-{id}"), "rank": rank, "superior": superior,
            "agent": "robin", "profile": "robin", "state": "idle", "dir": "/shop",
            "project": null, "scope": null, "generation": 1, "conversation": null,
            "conversations": [], "tab": null, "has_events": false, "is_given_up": false,
            "instructions": { "order": null, "rules": [] },
        }))
        .unwrap()
    }

    fn party(id: &str) -> PartyId {
        PartyId::Session(SessionId(id.to_owned()))
    }

    fn item(of: Option<&str>, helpers: &[&str]) -> Waiting {
        Waiting {
            item: Item {
                id: "d1".to_owned(),
                kind: ItemKind::Decision,
                r#box: ItemBox::Inbox,
                session: of.map(str::to_owned),
                title: String::new(),
                mark: None,
                since: String::new(),
                last: None,
            },
            of: of.map(party),
            helpers: helpers.iter().map(|id| party(id)).collect(),
        }
    }

    // VERIFIES questions:reminder-is-short
    #[test]
    fn a_session_counts_what_it_can_work_on() {
        let sessions = [
            session("general", "general", "user"),
            session("captain", "captain", "general"),
            session("lieutenant", "lieutenant", "captain"),
            session("worker", "worker", "lieutenant"),
            session("aide", "aide", "captain"),
            session("other", "captain", "user"),
        ];
        let readers = |one: &Waiting| -> Vec<&str> {
            let ids = sessions.iter().map(|session| session.id.0.as_str());
            ids.filter(|id| counts_for(one, &party(id), &sessions))
                .collect()
        };
        let of_the_worker = ["general", "captain", "lieutenant", "worker"];
        assert_eq!(readers(&item(Some("worker"), &[])), of_the_worker);
        let with_an_aide = item(Some("captain"), &["aide", "gone"]);
        assert_eq!(readers(&with_an_aide), ["general", "captain", "aide"]);
        assert_eq!(readers(&item(Some("other"), &[])), ["general", "other"]);
        // The session is gone, or the program itself reports.
        assert_eq!(readers(&item(Some("gone"), &[])), ["general"]);
        assert_eq!(readers(&item(None, &[])), ["general"]);
        let mut answered = item(Some("worker"), &["aide"]);
        answered.item.r#box = ItemBox::Sent;
        assert_eq!(readers(&answered), [] as [&str; 0]);
    }
}
