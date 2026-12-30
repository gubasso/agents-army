//! The ids of what waits for the user with no question: a prompt, an unsent text, and
//! failures. The program makes each of these items itself.
//!
//! Such an item begins with no number. It gets the number in one change with its file and
//! its version in the history. So the look for a lost number finds each number that an item
//! had, also after its end. While the last number is lost, the item waits for it.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::sleep;

use super::Service;
use super::items::{self, Drawn, NewVersion};
use super::numbers::{Numbers, look_again};
use super::records::write_number;
use super::sessions::Sessions;
use crate::adapters::clock;
use crate::adapters::state::{Change, StateError};
use crate::domain::id::number_of;
use crate::domain::item::Item;
use crate::domain::party::Party;

/// The folder of the state with the last number.
pub const FOLDER: &str = "waits";

const LETTER: char = 'w';

const LOOK_AT_THE_ENDS: Duration = Duration::from_secs(1);

/// The pause after a change that the disk refused.
const AFTER_A_FAILURE: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub struct Waits {
    pub numbers: Numbers,
    /// The numbers whose file stands beside the ones of the other items.
    files: RefCell<BTreeSet<u64>>,
    /// An item needs a number that no record tells.
    need: Notify,
}

impl Waits {
    pub fn load(sessions: &Sessions) -> Result<Self, StateError> {
        let names = sessions.names_in(items::FOLDER)?.into_iter();
        let numbers = names.filter_map(|name| number_of(LETTER, name.strip_suffix(".md")?));
        let files: BTreeSet<u64> = numbers.collect();
        Ok(Self {
            numbers: Numbers::new(LETTER, FOLDER, files.last().copied().unwrap_or(0)),
            files: RefCell::new(files),
            need: Notify::new(),
        })
    }
}

/// Who holds an item. The memory of the service takes its number after the change.
#[derive(Clone, Copy, Debug)]
pub enum Holder {
    /// The state holds the record of a session, and nothing else does.
    Session,
    ByHand,
    Failures,
}

/// An item with its number, and what else changes with it.
pub struct Numbered {
    pub item: Item,
    pub holder: Holder,
    pub changes: Vec<Change>,
}

/// Give each item that has no number its own one, and each new title to its file. Without a
/// last number, the look for it starts, and gives them after that.
pub fn number_each(service: &Service) {
    match try_to_number(service) {
        Ok(true) => {}
        Ok(false) => service.waits.need.notify_one(),
        Err(error) => {
            tracing::error!("an item waits for its number: {error}");
            service.waits.need.notify_one();
        }
    }
}

/// Whether each item has a number now.
fn try_to_number(service: &Service) -> Result<bool, StateError> {
    // An earlier failure can take the title of an item. The history keeps both titles.
    while let Some((item, changes)) = service.failures.retitled()? {
        let drawn = keep_the_file(service, &item, "an earlier failure", changes)?;
        service.failures.take_the_title();
        service.items.take(drawn);
    }
    let numbers = &service.waits.numbers;
    let mut is_known = false;
    loop {
        raise_the_last(service)?;
        let number = numbers.last() + 1;
        let session = service.sessions.number_one(number)?;
        let by_hand = || service.by_hand.numbered(number);
        let failure = || service.failures.numbered(number);
        let Some(next) = session
            .or_else(by_hand)
            .map_or_else(failure, |one| Ok(Some(one)))?
        else {
            return Ok(true);
        };
        // Most calls find nothing to do, and read no record.
        if !is_known && !numbers.is_known(&service.sessions) {
            return Ok(false);
        }
        is_known = true;
        if numbers.last() >= number {
            continue;
        }
        keep(service, number, next)?;
    }
}

/// The last number is no lower than the one of an item that waits, whatever the record says.
fn raise_the_last(service: &Service) -> Result<(), StateError> {
    if let Some(number) = in_use(service)?.last() {
        service.waits.numbers.raise(*number);
    }
    Ok(())
}

fn keep(service: &Service, number: u64, next: Numbered) -> Result<(), StateError> {
    let Numbered {
        item,
        holder,
        mut changes,
    } = next;
    changes.push(write_number(FOLDER, number));
    let drawn = keep_the_file(service, &item, "a new item", changes)?;
    service.waits.numbers.raise(number);
    service.waits.files.borrow_mut().insert(number);
    match holder {
        Holder::Session => {}
        Holder::ByHand => service.by_hand.take_the_number(number),
        Holder::Failures => service.failures.take_the_number(number),
    }
    service.items.take(drawn);
    Ok(())
}

/// Write the file of an item in one change with others. This is the only place that gives
/// such an item to the history.
fn keep_the_file(
    service: &Service,
    item: &Item,
    what: &str,
    mut changes: Vec<Change>,
) -> Result<Drawn, StateError> {
    let drawn = service.items.draw_up(NewVersion {
        content: Some(format!("# {}: {}\n", item.id, item.title)),
        what: format!("{}: {what}", item.id),
        ..of_the_program(item.id.clone())
    })?;
    changes.extend(drawn.changes.iter().cloned());
    service.sessions.commit(&changes)?;
    Ok(drawn)
}

fn of_the_program(id: String) -> NewVersion {
    NewVersion {
        id,
        content: None,
        by: Party::program().name,
        at: clock::now(),
        what: String::new(),
    }
}

/// The number of each item that waits now.
fn in_use(service: &Service) -> Result<BTreeSet<u64>, StateError> {
    let mut all: BTreeSet<u64> = service.by_hand.numbers().into_iter().collect();
    all.extend(service.failures.numbers());
    for session in service.sessions.all()? {
        all.extend(session.wait.and_then(|wait| wait.number));
        all.extend(session.draft.and_then(|draft| draft.number));
    }
    Ok(all)
}

/// Take the file of each item that ended away. The history keeps its versions.
fn remove_the_ended(service: &Service) -> Result<(), StateError> {
    if service.waits.files.borrow().is_empty() {
        return Ok(());
    }
    let in_use = in_use(service)?;
    let ended: Vec<u64> = (service.waits.files.borrow().difference(&in_use).copied()).collect();
    for number in ended {
        let id = format!("{LETTER}{number}");
        let drawn = service.items.draw_up(NewVersion {
            what: format!("{id}: the end of the item"),
            ..of_the_program(id)
        })?;
        service.sessions.commit(&drawn.changes)?;
        service.waits.files.borrow_mut().remove(&number);
        service.items.take(drawn);
    }
    Ok(())
}

/// Look for a lost number at the start, and again while an item waits for one.
pub async fn find_the_number(service: Rc<Service>) {
    let own = &service.waits;
    let still_waits = async || {
        // The next step tells an error of the state.
        let _ = raise_the_last(&service);
        own.numbers.find(&service).await;
        let numbered = try_to_number(&service);
        if let Err(error) = &numbered {
            tracing::error!("an item waits for its number: {error}");
        }
        !matches!(numbered, Ok(true))
    };
    look_again(still_waits, &own.need, &own.numbers.is_back).await;
}

/// Follow the items to their ends. An agent by hand can end with no change of the state,
/// and the questions to the agents at a prompt find that.
pub async fn watch_the_ends(service: Rc<Service>) {
    loop {
        sleep(LOOK_AT_THE_ENDS).await;
        if let Err(error) = remove_the_ended(&service) {
            tracing::error!("the file of an item that ended stays: {error}");
            sleep(AFTER_A_FAILURE).await;
        }
    }
}
