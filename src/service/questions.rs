//! The questions to the user, and the way of each answer.

use super::items::{NewVersion, must_have_git};
use super::messages::{caller_of, note};
use super::people::People;
use super::sessions::{failed, unknown};
use super::{Caller, Service};
use crate::adapters::clock;
use crate::adapters::state::StateError;
use crate::domain::message::{Form, Message};
use crate::domain::party::{Party, PartyId};
use crate::domain::question::{Action, Content, NoQuestion, Note, Question, WantedAction};
use crate::domain::rank::Rank;
use crate::domain::text::visible;
use crate::protocol::{Answer, Asked, Exit, Failure, Reply, Sent};

const NOT_ASKED: &str = "No question was asked.";
const NOT_ANSWERED: &str = "The question was not answered.";
const NOT_ASSIGNED: &str = "Nobody got the question.";

/// `ask`.
pub fn ask(service: &Service, caller: &Caller, pid: Option<u32>, wanted: Asked) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_ASKED, &error))?;
    let asker = caller_of(service, &people, caller, pid, NOT_ASKED)?;
    if asker.id == PartyId::User {
        let why = "only a session asks, because the answer goes to it";
        return Err(Failure::new(
            Exit::Failed,
            "questions/no-session",
            NOT_ASKED,
            why,
        ));
    }
    let (content, action) = match wanted {
        Asked::Question(content) => (content, None),
        Asked::Authorization { action, reason } => {
            let action = action_of(&people, &action)?;
            let reason: Vec<&str> = reason.iter().map(String::as_str).collect();
            (action.content(&asker, &reason), Some(action))
        }
    };
    content.check().map_err(|error| wrong(&content, &error))?;
    must_have_git(NOT_ASKED)?;
    let question = Question {
        number: service.questions.new_number(),
        asker,
        content,
        action,
        at: clock::now(),
        decision: None,
        helpers: Vec::new(),
        notes: Vec::new(),
    };
    let id = question.id();
    let (by, at) = (question.asker.name.clone(), question.at.clone());
    keep(service, question, None, (by, at, "a new question"))
        .map_err(|error| failed(NOT_ASKED, &error))?;
    Ok(Reply::Asked(id))
}

fn wrong(content: &Content, error: &NoQuestion) -> Failure {
    let next = match error {
        NoQuestion::NoText => "Write the question in one line.".to_owned(),
        NoQuestion::NoContext => {
            "Give what the user needs to know with `--context`. They read it without your \
             conversation."
                .to_owned()
        }
        NoQuestion::LongQuestion | NoQuestion::LongOption(_) => {
            "Write one line, and put the rest into `--context`.".to_owned()
        }
        NoQuestion::TooFewOptions => {
            "Give each option with `--option`, or add `--open`.".to_owned()
        }
        NoQuestion::NoSuchOption(_) => {
            format!("Use a number from 1 to {}.", content.options.len().max(1))
        }
        NoQuestion::EmptyOption(_) | NoQuestion::Nul => "Correct the text.".to_owned(),
    };
    Failure::new(
        Exit::WrongUse,
        "questions/incomplete",
        NOT_ASKED,
        error.to_string(),
    )
    .next(next)
}

/// The action with the sessions that its names mean now.
fn action_of(people: &People, wanted: &WantedAction) -> Result<Action, Failure> {
    let find = |name: &str| {
        let found = people.find(name);
        found.ok_or_else(|| unknown(name, &people.names(), NOT_ASKED))
    };
    let session = find(&wanted.session)?;
    let superior = match &wanted.superior {
        Some(name) => match people.find_with_the_user(name) {
            Some(superior) => superior,
            None => find(name)?,
        },
        // A superior that is gone leaves the session to the user.
        None => people
            .direct_superior(&session.id)
            .unwrap_or_else(Party::user),
    };
    Ok(Action {
        verb: wanted.verb,
        session,
        rank: wanted.rank,
        superior,
    })
}

/// Write a question, its file, and a message about it as one change.
fn keep(
    service: &Service,
    question: Question,
    message: Option<Message>,
    (by, at, what): (String, String, &str),
) -> Result<(), StateError> {
    let drawn = service.items.draw_up(NewVersion {
        id: question.id(),
        content: question.file(),
        by,
        at,
        what: format!("{}: {what}", question.id()),
    })?;
    let mut changes = service.questions.change(question.number, &question)?;
    changes.extend(drawn.changes.iter().cloned());
    match message {
        Some(message) => service
            .messages
            .send_with(&service.sessions, message, changes)?,
        None => service.sessions.commit(&changes)?,
    }
    service.questions.set(question.number, question);
    service.items.take(drawn);
    Ok(())
}

/// The question with an id.
fn find(service: &Service, id: &str, what: &str) -> Result<Question, Failure> {
    let number = id.strip_prefix('d').and_then(|id| id.parse::<u64>().ok());
    let found = number.and_then(|number| service.questions.all().get(&number).cloned());
    found.ok_or_else(|| {
        let why = format!("no question has the id `{}`", visible(id));
        Failure::new(Exit::Failed, "questions/unknown", what, why)
            .next("Run `agents-army pending`, which shows each question that waits.")
    })
}

/// `answer`.
pub async fn answer(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    id: &str,
    text: &str,
) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_ANSWERED, &error))?;
    let user = caller_of(service, &people, caller, pid, NOT_ANSWERED)?;
    if user.id != PartyId::User {
        let why = "only the user answers a question";
        return Err(
            Failure::new(Exit::Failed, "service/only-the-user", NOT_ANSWERED, why)
                .next("Wait for the answer. It comes to the session that asked."),
        );
    }
    let mut question = find(service, id, NOT_ANSWERED)?;
    if let Some(first) = question.decision {
        return Ok(Reply::AnsweredBefore(first));
    }
    let at = clock::now();
    let decision = question.decide(text, &at).map_err(|error| {
        let why = error.to_string();
        Failure::new(Exit::Failed, "questions/no-answer", NOT_ANSWERED, why)
            .next("Give one of its numbers, or the text for an open question.")
    })?;
    let asker = people.now(&question.asker);
    let message = service.messages.draw_up(
        user.clone(),
        asker.clone(),
        Form::Bare,
        question.answer(&decision),
    );
    question.notes.push(Note {
        by: user.name.clone(),
        at: at.clone(),
        text: format!("answer: {}", decision.text),
    });
    question.decision = Some(decision);
    keep(
        service,
        question,
        Some(message),
        (user.name, at, "the answer of the user"),
    )
    .map_err(|error| failed(NOT_ANSWERED, &error))?;
    let note = note(service, &people, &asker).await;
    Ok(Reply::Answered(Sent {
        id: id.to_owned(),
        to: asker.name,
        note,
    }))
}

/// `assign`: give the whole item to an aide.
pub async fn assign(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    id: &str,
    aide: &str,
) -> Answer {
    let refused = |why: String| Failure::new(Exit::Failed, "questions/refused", NOT_ASSIGNED, why);
    let people = People::look(service).map_err(|error| failed(NOT_ASSIGNED, &error))?;
    let by = caller_of(service, &people, caller, pid, NOT_ASSIGNED)?;
    let mut question = find(service, id, NOT_ASSIGNED)?;
    let aide = people
        .find(aide)
        .ok_or_else(|| unknown(aide, &people.names(), NOT_ASSIGNED))?;
    let name = &aide.name;
    if by.id != PartyId::User && !people.is_the_superior(&by.id, &aide.id) {
        let why = format!("only the user and the superior of `{name}` give it a question");
        return Err(refused(why));
    }
    if aide.rank != Some(Rank::Aide) {
        let why = format!("`{name}` is no aide, and only an aide takes over a question");
        return Err(refused(why).next("Open an aide for it with `agents-army open aide`."));
    }
    if question.decision.is_some() {
        return Err(refused(format!(
            "the user answered `{}` already",
            question.id()
        )));
    }
    if question.helpers.iter().any(|one| one.aide.id == aide.id) {
        return Err(refused(format!("`{name}` has `{}` already", question.id())));
    }
    let at = clock::now();
    question.give_to(aide.clone(), by.clone(), &at);
    let text = question.for_a_helper(&people.now(&question.asker).name);
    let from = Party::program();
    let message = service
        .messages
        .draw_up(from, aide.clone(), Form::Whole, text);
    keep(
        service,
        question,
        Some(message),
        (by.name, at, "an aide has it"),
    )
    .map_err(|error| failed(NOT_ASSIGNED, &error))?;
    let note = note(service, &people, &aide).await;
    Ok(Reply::Assigned(Sent {
        id: id.to_owned(),
        to: aide.name,
        note,
    }))
}

/// Take each question from an aide that never started, and tell who gave it.
pub fn take_back(service: &Service, aide: &Party) {
    let all: Vec<Question> = service.questions.all().values().cloned().collect();
    for mut question in all {
        let at = clock::now();
        let Some(by) = question.take_from(&aide.id, &at) else {
            continue;
        };
        let id = question.id();
        let text = format!(
            "info: `{}` did not start, so it does not have the question {id}.",
            aide.name
        );
        // The user gets no message, and reads it in the item.
        let news = (by.id != PartyId::User).then(|| {
            let program = Party::program();
            service.messages.draw_up(program, by, Form::Message, text)
        });
        let version = (Party::program().name, at, "its aide did not start");
        if let Err(error) = keep(service, question, news, version) {
            tracing::error!("`{}` keeps {id}: {error}", aide.name);
        }
    }
}
