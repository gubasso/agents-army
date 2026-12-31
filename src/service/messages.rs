//! The messages: each one is a record of the state until and after it arrived.
//!
//! A message waits, moves, and arrives. It moves only after the disk has that
//! word. After a crash or a hand-over with no known end, it is in doubt, and then
//! its receiver gets a line that names it in place of its text. So no message goes
//! away without a word, and no text arrives two times.

mod delivery;
mod waiting;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::Value;
use tokio::sync::Notify;

use super::inside::run_by_nobody;
use super::numbers::{Numbers, look_again};
use super::people::{NoCaller, People};
use super::records::Records;
use super::soldiers::{Soldiers, failed, unknown};
use super::{Caller, Given, Service, focus};
use crate::adapters::clock;
use crate::adapters::state::{Change, StateError};
use crate::config::profile::agent::Agent;
use crate::config::{Configuration, Key};
use crate::domain::id::number_of;
use crate::domain::message::{
    BETWEEN, Delivery, Form, Message, NoMessage, Reader, Status, text_of, that_fit,
};
use crate::domain::party::{Party, PartyId};
use crate::domain::soldier::Event;
use crate::domain::text::visible;
use crate::protocol::{Answer, Exit, Failure, ListedMessage, Reply, Sent, ShownMessage};

pub use delivery::{note, watch};
pub use waiting::{set_the_turn, wait};

/// The folder of the state with the messages of the program that wait for a number.
pub const WITHOUT_A_NUMBER: &str = "messages-without-a-number";

const NOT_SENT: &str = "The message was not sent.";
const NOT_SHOWN: &str = "The messages were not shown.";

/// The value of `messages.inline` where the configuration cannot be read.
const INLINE: usize = 4000;

/// The messages that a caller or an agent gets now, each one with its state before.
pub type Handed = Vec<(u64, Delivery)>;

pub struct Messages {
    records: Records<Message>,
    without_a_number: Records<Message>,
    /// A message waits for a number.
    one_waits: Notify,
    /// Who gets a message through a command now.
    busy: RefCell<BTreeSet<PartyId>>,
    /// When the next try can start, after one that ended without a hand-over.
    pauses: RefCell<BTreeMap<PartyId, delivery::Pause>>,
    /// How many events of each agent arrived since the start of the service.
    events: RefCell<BTreeMap<PartyId, u64>>,
    /// The newest `message wait` of each soldier, by its number.
    waits: RefCell<BTreeMap<PartyId, u64>>,
    last_wait: Cell<u64>,
    wake: Notify,
    stops: Cell<bool>,
}

impl Messages {
    pub fn load(soldiers: &Soldiers) -> Result<Self, StateError> {
        let records = Records::<Message>::of_a_letter(soldiers, "messages", 'm')?;
        let cut: Vec<Message> = records
            .all()
            .values()
            .filter(|message| message.delivery == Delivery::Moves)
            .cloned()
            .collect();
        for mut message in cut {
            message.delivery = Delivery::InDoubt;
            records.save(soldiers, message.number, message)?;
        }
        Ok(Self {
            records,
            without_a_number: Records::load(soldiers, WITHOUT_A_NUMBER)?,
            one_waits: Notify::new(),
            busy: RefCell::default(),
            pauses: RefCell::default(),
            events: RefCell::default(),
            waits: RefCell::default(),
            last_wait: Cell::default(),
            wake: Notify::new(),
            stops: Cell::new(false),
        })
    }

    /// The numbers of the messages.
    pub const fn numbers(&self) -> &Numbers {
        &self.records.numbers
    }

    /// A message that no change holds yet, and that has no number.
    pub fn draw_up(from: Party, to: Party, form: Form, text: String) -> Message {
        Message {
            number: 0,
            from,
            to,
            is_from_the_superior: false,
            at: clock::now(),
            form,
            text,
            delivery: Delivery::Waits,
        }
    }

    /// The number of the next message.
    pub const fn next_number(&self) -> u64 {
        self.records.new_number()
    }

    /// Make the change of a new message together with others, take it, and tell its id.
    /// The caller made sure that a number is there.
    pub fn send_now(
        &self,
        soldiers: &Soldiers,
        mut message: Message,
        mut changes: Vec<Change>,
    ) -> Result<String, StateError> {
        message.number = self.records.new_number();
        let id = message.id();
        changes.extend(self.records.change(message.number, &message)?);
        soldiers.commit(&changes)?;
        self.records.set(message.number, message);
        self.wake.notify_one();
        Ok(id)
    }

    /// The same for a message of the program, which waits on the disk while nobody knows
    /// the last number.
    pub fn send_with(
        &self,
        soldiers: &Soldiers,
        message: Message,
        mut changes: Vec<Change>,
    ) -> Result<(), StateError> {
        if self.records.numbers.is_known(soldiers) {
            return self.send_now(soldiers, message, changes).map(drop);
        }
        let place = self.without_a_number.new_number();
        changes.extend(self.without_a_number.change(place, &message)?);
        soldiers.commit(&changes)?;
        self.without_a_number.set(place, message);
        self.one_waits.notify_one();
        Ok(())
    }

    /// Give each message that waits for a number its own one.
    fn number_each(&self, soldiers: &Soldiers) -> Result<(), StateError> {
        let all = self.without_a_number.all().clone();
        for (place, message) in all {
            let removal = self.without_a_number.removal(place);
            self.send_now(soldiers, message, vec![removal])?;
            self.without_a_number.drop_one(place);
        }
        Ok(())
    }

    /// Give each message another state. The memory takes it also where the disk
    /// refuses it, so that nothing arrives two times.
    fn set_delivery(&self, soldiers: &Soldiers, all: &[(u64, Delivery)]) -> Result<(), StateError> {
        let mut changes = Vec::new();
        let mut messages = Vec::new();
        for (number, delivery) in all {
            let Some(mut message) = self.records.all().get(number).cloned() else {
                continue;
            };
            message.delivery = *delivery;
            changes.extend(self.records.change(*number, &message)?);
            messages.push(message);
        }
        let done = soldiers.commit(&changes);
        for message in messages {
            self.records.set(message.number, message);
        }
        done
    }

    /// Say that these messages move now. After an error, none of them moves.
    fn start(&self, soldiers: &Soldiers, numbers: &[u64]) -> Option<Handed> {
        let all = self.records.all();
        let handed = numbers.iter().filter_map(|number| {
            let message = all.get(number)?;
            Some((*number, message.delivery))
        });
        let handed: Handed = handed.collect();
        drop(all);
        let moves: Handed = handed.iter().map(|one| (one.0, Delivery::Moves)).collect();
        if let Err(error) = self.set_delivery(soldiers, &moves) {
            tracing::error!("a message waits: {error}");
            self.end(soldiers, &handed, End::Not);
            return None;
        }
        Some(handed)
    }

    /// Say how a hand-over ended.
    pub fn end(&self, soldiers: &Soldiers, handed: &[(u64, Delivery)], end: End) {
        if handed.is_empty() {
            return;
        }
        let all: Handed = handed
            .iter()
            .map(|(number, before)| match end {
                End::Arrived => (*number, Delivery::Arrived),
                End::Not => (*number, *before),
                End::Unknown => (*number, Delivery::InDoubt),
            })
            .collect();
        if let Err(error) = self.set_delivery(soldiers, &all) {
            tracing::error!("the state of a message was not kept: {error}");
        }
        self.wake.notify_one();
    }

    /// The numbers of the messages that a receiver did not get, in their order.
    fn waiting(&self, to: &PartyId) -> Vec<u64> {
        let all = self.records.all();
        let own = all.values().filter(|one| one.to.id == *to && waits(one));
        own.map(|message| message.number).collect()
    }

    /// Whether some message is with an agent or a caller, and its end is not known.
    pub fn moves(&self) -> bool {
        let all = self.records.all();
        all.values().any(|one| one.delivery == Delivery::Moves)
    }

    /// Start no other hand-over.
    pub fn stop(&self, soldiers: &Soldiers) {
        self.stops.set(true);
        soldiers.tell_a_change();
    }

    /// Count an event. The next hand-over looks again at the agent.
    pub fn count_the_event(&self, from: &PartyId) {
        *self.events.borrow_mut().entry(from.clone()).or_default() += 1;
        self.pauses.borrow_mut().remove(from);
        self.wake.notify_one();
    }

    /// How many events of this agent arrived.
    pub fn events_of(&self, id: &PartyId) -> u64 {
        self.events.borrow().get(id).copied().unwrap_or_default()
    }

    /// Whether an agent reports a text that the program gave to it.
    pub fn is_a_text_of_the_program(&self, to: &PartyId, report: &Value) -> bool {
        let all = self.records.all();
        let own: Vec<&Message> = all.values().filter(|one| one.to.id == *to).collect();
        let is_one = |text: &str| own.iter().any(|message| message.is_in(text));
        holds_a_text(report, &is_one)
    }
}

/// How a hand-over ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Arrived,
    /// The receiver did not get it.
    Not,
    Unknown,
}

const fn waits(message: &Message) -> bool {
    matches!(message.delivery, Delivery::Waits | Delivery::InDoubt)
}

fn holds_a_text(value: &Value, is_one: &dyn Fn(&str) -> bool) -> bool {
    match value {
        Value::String(text) => is_one(text),
        Value::Array(all) => all.iter().any(|one| holds_a_text(one, is_one)),
        Value::Object(all) => all.values().any(|one| holds_a_text(one, is_one)),
        _ => false,
    }
}

/// The texts of the waiting messages that the answer to an event can carry. `more` is
/// the length of a text that follows them.
pub fn for_an_event(
    service: &Service,
    people: &People,
    to: &PartyId,
    profile: &Agent,
    event: Event,
    more: usize,
) -> (Vec<String>, Handed) {
    let messages = &service.messages;
    let is_busy = messages.busy.borrow().contains(to);
    // Without a way, the answers of the profile carry only the texts of the program itself.
    let carries_one = profile.way(true).is_some() && profile.answer(event, "").is_some();
    if is_busy || messages.stops.get() || !carries_one {
        return Default::default();
    }
    let mut numbers = messages.waiting(to);
    if numbers.is_empty() {
        return Default::default();
    }
    let longest = profile.longest_answer();
    let texts = texts_up_to(service, people, to, &mut numbers, (more, longest));
    let handed = messages.start(&service.soldiers, &numbers);
    handed.map_or_else(Default::default, |handed| (texts, handed))
}

/// The texts that have a place in one answer of `longest` bytes. The other numbers go,
/// and their messages wait. A single text that is too long comes as its start.
fn texts_up_to(
    service: &Service,
    people: &People,
    to: &PartyId,
    numbers: &mut Vec<u64>,
    (more, longest): (usize, Option<usize>),
) -> Vec<String> {
    let mut texts = texts(service, people, to, numbers);
    let (Some(longest), Some(first)) = (longest, numbers.first().copied()) else {
        return texts;
    };
    let lengths: Vec<usize> = texts.iter().map(String::len).collect();
    let whole = that_fit(&lengths, more, longest);
    texts.truncate(whole);
    numbers.truncate(whole.max(1));
    if whole == 0 {
        texts.extend(start_of(service, people, to, first, (more, longest)));
    }
    texts
}

/// What a receiver gets of each message.
fn texts(service: &Service, people: &People, to: &PartyId, numbers: &[u64]) -> Vec<String> {
    let configuration = people
        .receiver(to)
        .and_then(|receiver| focus::configuration_of(service, receiver.target).ok());
    let inline = configuration.as_ref().and_then(inline_of).unwrap_or(INLINE);
    let all = service.messages.records.all();
    let messages = numbers.iter().filter_map(|number| all.get(number));
    let text = |message: &Message| {
        let from = people.now(&message.from);
        let is_the_superior = people.is_the_superior(&from.id, to);
        message.as_it_arrives(&from, is_the_superior, inline)
    };
    messages.map(text).collect()
}

/// The start of a message that is too long for one answer.
fn start_of(
    service: &Service,
    people: &People,
    to: &PartyId,
    number: u64,
    (more, longest): (usize, usize),
) -> Option<String> {
    let all = service.messages.records.all();
    let message = all.get(&number)?;
    let from = people.now(&message.from);
    let is_the_superior = people.is_the_superior(&from.id, to);
    let more = if more == 0 { 0 } else { more + BETWEEN.len() };
    let longest = longest.saturating_sub(more);
    Some(message.start_of_it(&from, is_the_superior, longest))
}

fn inline_of(configuration: &Configuration) -> Option<usize> {
    let key = Key::of(&["messages", "inline"]);
    let value = configuration.value(&key).value?;
    value.as_u64()?.try_into().ok()
}

/// Look for a lost number at the start, and again while a message waits for one.
pub async fn find_the_numbers(service: Rc<Service>) {
    let messages = &service.messages;
    let still_waits = async || {
        if messages.numbers().find(&service).await
            && let Err(error) = messages.number_each(&service.soldiers)
        {
            tracing::error!("a message waits for its number: {error}");
        }
        !messages.without_a_number.all().is_empty()
    };
    look_again(
        still_waits,
        &messages.one_waits,
        &messages.numbers().is_back,
    )
    .await;
}

/// `message <soldier> <text>`.
pub async fn send(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    to: &str,
    text: &str,
) -> Answer {
    service
        .messages
        .numbers()
        .must_find(service, NOT_SENT)
        .await?;
    let people = People::look(service).map_err(|error| failed(NOT_SENT, &error))?;
    let from = match people.caller(service, caller, pid) {
        // Only a message arrives also from nobody.
        Err(NoCaller::Unclear(_)) => Party::nobody(),
        caller => known(caller, NOT_SENT)?,
    };
    let to = people
        .find(to)
        .ok_or_else(|| unknown(to, &people.names(), NOT_SENT))?;
    let is_the_superior = people.is_the_superior(&from.id, &to.id);
    let text = text_of(text, &from.id, is_the_superior).map_err(not_sent)?;
    let messages = &service.messages;
    let mut message = Messages::draw_up(from, to.clone(), Form::Message, text);
    message.is_from_the_superior = is_the_superior;
    let id = messages
        .send_now(&service.soldiers, message, Vec::new())
        .map_err(|error| failed(NOT_SENT, &error))?;
    let note = note(service, &people, &to);
    Ok(Reply::Sent(Sent {
        id,
        to: to.name,
        note,
    }))
}

/// The one who calls, which can be a soldier that is gone.
pub fn caller_of(
    service: &Service,
    people: &People,
    caller: &Caller,
    pid: Option<u32>,
    what: &str,
) -> Result<Party, Failure> {
    known(people.caller(service, caller, pid), what)
}

/// The one who calls, where this service knows them.
pub fn known(caller: Result<Party, NoCaller>, what: &str) -> Result<Party, Failure> {
    caller.map_err(|cause| unknown_caller(cause, what))
}

/// The failure of a call where nobody knows who calls.
pub fn unknown_caller(cause: NoCaller, what: &str) -> Failure {
    match cause {
        NoCaller::Unknown => {
            let why = "the service knows no soldier of the calling agent";
            Failure::new(Exit::Failed, "service/unknown-soldier", what, why)
                .next("Ask the user to run the command in a terminal outside the agent.")
        }
        NoCaller::Unclear(cause) => run_by_nobody(&cause, what),
    }
}

fn not_sent(error: NoMessage) -> Failure {
    let refused = |exit, code: &str| Failure::new(exit, code, NOT_SENT, error.to_string());
    match error {
        NoMessage::NoStatus => {
            let words = Status::ALL.map(|word| format!("`{}:`", word.name()));
            refused(Exit::WrongUse, "messages/no-state")
                .next(format!("Start the text with one of {}.", words.join(", ")))
        }
        NoMessage::NoSuperior => refused(Exit::Failed, "messages/no-superior")
            .next("Send it as `question:` or `info:`, or ask the superior of that soldier."),
        NoMessage::Empty | NoMessage::Nul => {
            refused(Exit::WrongUse, "messages/no-text").next("Correct the text.")
        }
    }
}

/// `message list`: each message that the caller sent or got. The caller has each
/// waiting one after that.
pub fn list(service: &Service, caller: &Caller, pid: Option<u32>) -> Result<Given, Failure> {
    let people = People::look(service).map_err(|error| failed(NOT_SHOWN, &error))?;
    let own = caller_of(service, &people, caller, pid, NOT_SHOWN)?.id;
    let all = service.messages.records.all();
    let listed = all
        .values()
        .filter(|one| one.from.id == own || one.to.id == own)
        .map(|message| ListedMessage {
            id: message.id(),
            from: people.now(&message.from).name,
            to: people.now(&message.to).name,
            at: message.at.clone(),
            state: Status::of(&message.text),
            first_line: message.first_line().to_owned(),
            delivered: message.delivery == Delivery::Arrived,
        });
    let reply = Reply::Messages(listed.collect());
    drop(all);
    let numbers = service.messages.waiting(&own);
    Ok(read_by_the_caller(service, reply, &numbers))
}

/// `message show <id>`: one message in full, by its id or by the id of the question that
/// it answers.
pub fn show(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    id: &str,
) -> Result<Given, Failure> {
    let people = People::look(service).map_err(|error| failed(NOT_SHOWN, &error))?;
    // Nobody knows the name of an agent that this service does not know.
    let reader = people
        .caller(service, caller, pid)
        .ok()
        .map(|reader| reader.id);
    let number = number_of('m', id);
    let all = service.messages.records.all();
    let message = number.map_or_else(
        || all.values().find(|message| message.answers(id)),
        |number| all.get(&number),
    );
    let message = message.ok_or_else(|| not_there(service, id))?;
    let to = people.now(&message.to).name;
    let is_the_receiver = reader.as_ref() == Some(&message.to.id);
    let role = match reader {
        _ if is_the_receiver => Reader::Receiver {
            is_the_superior: people.is_the_superior(&message.from.id, &message.to.id),
        },
        Some(PartyId::User) => Reader::User { to: &to },
        _ => Reader::Another { to: &to },
    };
    let reply = Reply::Message(ShownMessage {
        heading: message.heading_for(&people.now(&message.from).name, role),
        at: message.at.clone(),
        is_an_answer: message.form == Form::Bare,
        text: message.body(),
    });
    let read = (is_the_receiver && waits(message)).then_some(message.number);
    drop(all);
    Ok(read_by_the_caller(service, reply, read.as_slice()))
}

/// The refusal of an id that no message has.
fn not_there(service: &Service, id: &str) -> Failure {
    let number = number_of('d', id);
    if number.is_some_and(|number| service.questions.all().contains_key(&number)) {
        let why = format!("the question `{id}` has no answer yet");
        return Failure::new(Exit::Failed, "questions/no-answer", NOT_SHOWN, why)
            .next("Wait for the answer. It comes to the soldier that asked.");
    }
    let why = format!("no message has the id `{}`", visible(id));
    Failure::new(Exit::Failed, "messages/unknown", NOT_SHOWN, why)
        .next("Run `agents-army message list`, which shows each one that you sent or got.")
}

fn read_by_the_caller(service: &Service, reply: Reply, numbers: &[u64]) -> Given {
    let handed = if numbers.is_empty() {
        None
    } else {
        service.messages.start(&service.soldiers, numbers)
    };
    Given {
        reply,
        handed: handed.unwrap_or_default(),
    }
}

/// Forget the first message of a soldier that never ran, and tell each sender of
/// another one that nobody got it.
pub fn forget(service: &Service, soldier: &Party) {
    let messages = &service.messages;
    let all = messages.records.all();
    let own = all.values().filter(|one| one.to.id == soldier.id);
    let (first, others): (Vec<Message>, Vec<Message>) = own
        .cloned()
        .partition(|message| message.from.id == PartyId::Program);
    drop(all);
    let waiting = messages.without_a_number.all().clone();
    for (place, _) in waiting.iter().filter(|(_, one)| one.to.id == soldier.id) {
        let removed = messages.without_a_number.remove(&service.soldiers, *place);
        if let Err(error) = removed {
            tracing::error!("a message to `{}` stays: {error}", soldier.name);
        }
    }
    for message in first {
        if let Err(error) = messages.records.remove(&service.soldiers, message.number) {
            tracing::error!("a message of `{}` stays: {error}", soldier.name);
        }
    }
    for message in others.into_iter().filter(waits) {
        let text = format!(
            "info: `{}` did not start, so it did not get your message {}.",
            soldier.name,
            message.id()
        );
        let number = message.id();
        let news = Messages::draw_up(Party::program(), message.from, Form::Message, text);
        // The user sees the message in their list, and that it waits.
        if news.to.id != PartyId::User
            && let Err(error) = messages.send_with(&service.soldiers, news, Vec::new())
        {
            tracing::error!("the sender of {number} knows nothing: {error}");
        }
    }
}
