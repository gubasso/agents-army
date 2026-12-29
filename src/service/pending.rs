//! What waits for the user now.

use super::Service;
use super::people::People;
use super::sessions::failed;
use crate::domain::item::{Item, ItemBox, in_order};
use crate::domain::question::Question;
use crate::protocol::{Answer, Reply};

/// Every item, the oldest one first. Each kind of work adds its own ones.
pub fn list(service: &Service) -> Answer {
    let people = People::look(service);
    let people = people.map_err(|error| failed("The items were not shown.", &error))?;
    Ok(Reply::Items(all(service, &people)))
}

/// How many items the user did not work on yet.
pub fn count(service: &Service, people: &People) -> usize {
    let all = all(service, people);
    all.iter()
        .filter(|item| item.r#box == ItemBox::Inbox)
        .count()
}

fn all(service: &Service, people: &People) -> Vec<Item> {
    let mut items = Vec::new();
    for one in &people.sessions {
        let name = one.name.as_str();
        let wait = one.wait.as_ref();
        items.extend(wait.map(|wait| Item::stuck(name, &one.agent, wait)));
        items.extend(one.draft.as_ref().map(|draft| Item::draft(name, draft)));
    }
    for one in &people.by_hand {
        let name = one.name.as_str();
        let wait = one.wait.as_ref();
        items.extend(wait.map(|wait| Item::stuck(name, &one.agent, wait)));
        items.extend(one.draft.as_ref().map(|draft| Item::draft(name, draft)));
    }
    let questions = service.questions.all();
    let asker = |question: &Question| people.now(&question.asker).name;
    items.extend(
        questions
            .values()
            .map(|one| Item::decision(one, &asker(one))),
    );
    in_order(items)
}
