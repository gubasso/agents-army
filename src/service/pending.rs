//! What waits for the user now.

use super::messages::caller_of;
use super::people::People;
use super::soldiers::failed;
use super::{Caller, Service};
use crate::domain::failure::Group;
use crate::domain::item::{Item, ItemBox, in_order};
use crate::domain::party::PartyId;
use crate::domain::question::Question;
use crate::domain::rank::Rank;
use crate::domain::soldier::{Soldier, is_below};
use crate::protocol::{Answer, Reply};

const NOT_SHOWN: &str = "The items were not shown.";

/// An item, with who it belongs to.
struct Waiting {
    item: Item,
    /// The soldier of the item, or `None` where the program itself asks.
    of: Option<PartyId>,
    /// The aides that got it.
    helpers: Vec<PartyId>,
}

/// The items, the oldest one first: every one for the user, and for a soldier the ones
/// that its reminder counts.
pub fn list(service: &Service, caller: &Caller, pid: Option<u32>) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_SHOWN, &error))?;
    let reader = caller_of(service, &people, caller, pid, NOT_SHOWN)?.id;
    let all = all(service, &people).into_iter();
    let items = if reader == PartyId::User {
        all.map(|one| one.item).collect()
    } else {
        all.filter(|one| counts_for(one, &reader, &people.soldiers))
            .map(|one| one.item)
            .collect()
    };
    Ok(Reply::Items(in_order(items)))
}

/// How many items the reminder of this soldier or this agent counts.
pub fn count(service: &Service, people: &People, reader: &PartyId) -> usize {
    let all = all(service, people);
    all.iter()
        .filter(|one| counts_for(one, reader, &people.soldiers))
        .count()
}

/// Whether the reminder of the reader counts this item. The user did not work on it
/// yet. The general has every one, and each other soldier has its own ones, the ones of
/// the soldiers below it, and the questions that it got as an aide.
fn counts_for(one: &Waiting, reader: &PartyId, soldiers: &[Soldier]) -> bool {
    let find = |id: &PartyId| {
        let PartyId::Soldier(id) = id else {
            return None;
        };
        soldiers.iter().find(|soldier| soldier.id == *id)
    };
    let above = find(reader);
    let is_the_general = above.is_some_and(|above| above.rank == Rank::General);
    let is_below = || {
        let soldier = one.of.as_ref().and_then(find);
        soldier.zip(above).is_some_and(|(soldier, above)| {
            // The soldier itself is not below it.
            is_below(soldiers, soldier, &above.id)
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
    for one in &people.soldiers {
        let name = one.name.as_str();
        let stuck = one
            .wait
            .as_ref()
            .and_then(|wait| Item::stuck(name, &one.agent, wait));
        if let Some(item) = stuck {
            add(item, PartyId::Soldier(one.id.clone()), Vec::new());
        }
    }
    for one in &people.by_hand {
        let name = one.name.as_str();
        let stuck = one
            .wait
            .as_ref()
            .and_then(|wait| Item::stuck(name, &one.agent, wait));
        if let Some(item) = stuck {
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
            Group::OfASoldier(id) => Some(PartyId::Soldier(id.clone())),
            Group::OfNoSoldier | Group::Same { .. } => None,
        };
        let now = of.as_ref().map(|of| {
            let soldier = people.soldier(of);
            soldier.map_or_else(|| one.last.caller.clone(), |one| one.name.to_string())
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
    use crate::domain::run::Run;
    use crate::domain::soldier::{SoldierId, State};

    fn soldier(id: &str, rank: &str, superior: &str) -> Soldier {
        let superior = match superior {
            "user" => serde_json::json!("user"),
            id => serde_json::json!({ "soldier": id }),
        };
        serde_json::from_value(serde_json::json!({
            "id": id, "name": format!("s-{id}"), "rank": rank, "superior": superior,
            "agent": "robin", "profile": "robin", "run": Run::in_the_state(State::Idle), "dir": "/shop",
            "project": null, "scope": null, "generation": 1, "conversation": null,
            "conversations": [], "tab": null, "is_given_up": false,
            "instructions": { "order": null, "rules": [] },
        }))
        .unwrap()
    }

    fn party(id: &str) -> PartyId {
        PartyId::Soldier(SoldierId(id.to_owned()))
    }

    fn item(of: Option<&str>, helpers: &[&str]) -> Waiting {
        Waiting {
            item: Item {
                id: "d1".to_owned(),
                kind: ItemKind::Decision,
                r#box: ItemBox::Inbox,
                soldier: of.map(str::to_owned),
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
    fn a_soldier_counts_what_it_can_work_on() {
        let soldiers = [
            soldier("general", "general", "user"),
            soldier("captain", "captain", "general"),
            soldier("lieutenant", "lieutenant", "captain"),
            soldier("worker", "worker", "lieutenant"),
            soldier("aide", "aide", "captain"),
            soldier("other", "captain", "user"),
        ];
        let readers = |one: &Waiting| -> Vec<&str> {
            let ids = soldiers.iter().map(|soldier| soldier.id.0.as_str());
            ids.filter(|id| counts_for(one, &party(id), &soldiers))
                .collect()
        };
        let of_the_worker = ["general", "captain", "lieutenant", "worker"];
        assert_eq!(readers(&item(Some("worker"), &[])), of_the_worker);
        let with_an_aide = item(Some("captain"), &["aide", "gone"]);
        assert_eq!(readers(&with_an_aide), ["general", "captain", "aide"]);
        assert_eq!(readers(&item(Some("other"), &[])), ["general", "other"]);
        // The soldier is gone, or the program itself reports.
        assert_eq!(readers(&item(Some("gone"), &[])), ["general"]);
        assert_eq!(readers(&item(None, &[])), ["general"]);
        let mut answered = item(Some("worker"), &["aide"]);
        answered.item.r#box = ItemBox::Sent;
        assert_eq!(readers(&answered), [] as [&str; 0]);
    }
}
