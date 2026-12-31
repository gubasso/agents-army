//! The questions to the user, and the way of each answer.

use super::config::must_be_right;
use super::focus::{self, Target};
use super::items::{NewVersion, must_have_git};
use super::messages::{Messages, caller_of, note};
use super::people::People;
use super::soldiers::{failed, unknown};
use super::tasks::{self, Drawn, NotDrawn};
use super::{Caller, Service};
use crate::adapters::clock;
use crate::adapters::state::{Change, StateError};
use crate::domain::id::number_of;
use crate::domain::message::{Form, Message};
use crate::domain::own_conversation::Holder;
use crate::domain::owner_by_hand::Owner;
use crate::domain::party::{Party, PartyId};
use crate::domain::question::{
    Action, AdoptedAgent, Content, NoQuestion, Note, Question, Verb, WantedAction,
};
use crate::domain::rank::Rank;
use crate::domain::soldier::Soldier;
use crate::domain::text::{in_a_shell, visible};
use crate::protocol::{Answer, Answered, Asked, Exit, Failure, Reply, Sent};

const NOT_ASKED: &str = "No question was asked.";
const NOT_ANSWERED: &str = "The question was not answered.";
/// The code of an error about several agents that fit.
const NO_CHOICE: &str = "agents/no-choice";
const NOT_ASSIGNED: &str = "Nobody got the question.";

/// `ask`.
pub async fn ask(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    wanted: Asked,
    task: Option<&str>,
) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_ASKED, &error))?;
    let asker = caller_of(service, &people, caller, pid, NOT_ASKED)?;
    if asker.id == PartyId::User {
        let why = "only a soldier asks, because the answer goes to it";
        return Err(Failure::new(
            Exit::Failed,
            "questions/no-soldier",
            NOT_ASKED,
            why,
        ));
    }
    if asker.rank.is_none() {
        let name = &asker.name;
        let why = format!("`{name}` has no rank, and only a soldier with a rank asks");
        let failure = Failure::new(Exit::Failed, "questions/no-rank", NOT_ASKED, why);
        return Err(failure.next(format!(
            "Ask the user to run `agents-army adopt {name}`, which gives it a rank."
        )));
    }
    let (content, action) = match wanted {
        Asked::Question(content) => (content, None),
        Asked::Authorization { action, reason } => {
            let (action, others) = action_of(service, &people, &action)?;
            let reason: Vec<&str> = reason.iter().map(String::as_str).collect();
            (action.content(&asker, &others, &reason), Some(action))
        }
    };
    content.check().map_err(|error| wrong(&content, &error))?;
    must_have_git(NOT_ASKED)?;
    service
        .questions
        .numbers
        .must_find(service, NOT_ASKED)
        .await?;
    // Nothing waits from here to the record of the question.
    let people = People::look(service).map_err(|error| failed(NOT_ASKED, &error))?;
    let number = service.questions.new_number();
    let turn = || {
        let waiting = task.map(|task| tasks::wait_for(service, &people, &asker, task, number));
        let (task, drawn) = waiting.transpose()?.unzip();
        let question = Question {
            number,
            asker: asker.clone(),
            content: content.clone(),
            action: action.clone(),
            task,
            at: clock::now(),
            decision: None,
            helpers: Vec::new(),
            notes: Vec::new(),
        };
        let id = question.id();
        let (by, at) = (question.asker.name.clone(), question.at.clone());
        let Drawn { changes, gone } = drawn.unwrap_or_default();
        let done = keep_with(service, question, None, (by, at, "a new question"), changes);
        Ok(done.map(|()| Reply::Asked { id, gone }))
    };
    match tasks::with_the_last_text(NOT_ASKED, turn) {
        Ok(reply) => Ok(reply),
        Err(NotDrawn::Problems(problems)) => Ok(Reply::TaskProblems(problems)),
        Err(NotDrawn::Refused(mut failure)) => {
            NOT_ASKED.clone_into(&mut failure.what);
            Err(*failure)
        }
    }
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

/// The action with the soldiers that its names mean now, and the name of each other
/// soldier that has or had the conversation of an adoption.
fn action_of(
    service: &Service,
    people: &People,
    wanted: &WantedAction,
) -> Result<(Action, Vec<Holder>), Failure> {
    let find = |name: &str| {
        let found = people.find(name);
        found.ok_or_else(|| unknown(name, &people.names(), NOT_ASKED))
    };
    let soldier = find(&wanted.soldier)?;
    let superior = match &wanted.superior {
        Some(name) => match people.find_with_the_user(name) {
            Some(superior) => superior,
            None => find(name)?,
        },
        // A superior that is gone leaves the soldier to the user.
        None => people
            .direct_superior(&soldier.id)
            .unwrap_or_else(Party::user),
    };
    // Outside the chain, a promotion does the same as an adoption.
    let is_outside = matches!(soldier.id, PartyId::ByHand(_));
    let (agent, others) = match wanted.verb {
        Verb::Adopt => adopted(service, people, &soldier, wanted.agent.as_deref())?,
        Verb::Promote if is_outside => {
            let adopted = adopted(service, people, &soldier, None);
            adopted.map_err(|failure| match failure.code.as_ref() {
                NO_CHOICE => failure.next(format!(
                    "Ask for an adoption, and give one of these ids: `adopt {} <rank> <superior> \
                     <agent>`.",
                    soldier.name
                )),
                _ => failure,
            })?
        }
        _ => (None, Vec::new()),
    };
    let action = Action {
        agent,
        verb: wanted.verb,
        soldier,
        rank: wanted.rank,
        superior,
    };
    Ok((action, others))
}

/// The agent that an adoption of this soldier starts. The program takes one by
/// itself only where no other one is possible.
fn adopted(
    service: &Service,
    people: &People,
    soldier: &Party,
    wanted: Option<&str>,
) -> Result<(Option<AdoptedAgent>, Vec<Holder>), Failure> {
    let name = &soldier.name;
    let receiver = people.receiver(&soldier.id);
    let target = receiver.map(|receiver| receiver.target);
    let target = target.ok_or_else(|| unknown(name, &people.names(), NOT_ASKED))?;
    let configuration = focus::configuration_of(service, target)?;
    let refused = |exit, code: &str, why| Failure::new(exit, code, NOT_ASKED, why);
    let enabled = configuration.agents().filter(|_| !configuration.is_closed);
    let enabled = enabled.ok_or_else(|| {
        let why = "a mistake in the configuration hides the enabled agents".to_owned();
        let hidden = refused(Exit::Configuration, "agents/mistake", why);
        let mistake = must_be_right(&configuration, NOT_ASKED).err();
        mistake.unwrap_or_else(|| hidden.next("Run `agents-army doctor config`."))
    })?;
    let (choices, profiles, dir) = match target {
        Target::Soldier(own) => {
            let own_one = enabled.iter().filter(|one| one.id == own.agent);
            (own_one.collect(), vec![own.profile.clone()], &own.dir)
        }
        Target::ByHand(own) => (own.choices(&enabled), own.profiles.clone(), &own.dir),
    };
    let own = match (wanted, &choices[..]) {
        (Some(id), all) => all.iter().find(|one| one.id == id),
        // Only here is it sure which command starts the agent again.
        (None, [one]) if profiles.len() == 1 => Some(one),
        (None, _) => None,
    };
    if let Some(own) = own {
        let agent = AdoptedAgent {
            id: own.id.clone(),
            command: own.command.clone(),
            dir: dir.display().to_string(),
        };
        return Ok((
            Some(agent),
            others_of(service, people, target, own.profile()),
        ));
    }
    if choices.is_empty() {
        let profiles = profiles.join("`, `");
        let why =
            format!("`{name}` has the profile `{profiles}`, and no agent of `agents.list` fits");
        let failure = refused(Exit::Failed, "agents/no-entry", why);
        return Err(failure.next("Add an entry with this profile to `agents.list`."));
    }
    let all = choices.iter().map(|one| {
        let command = visible(&in_a_shell(&one.command));
        format!("`{}` with the command `{command}`", one.id)
    });
    let all = all.collect::<Vec<_>>().join(", ");
    let why = wanted.map_or_else(
        || format!("nobody knows which agent `{name}` is. These fit: {all}"),
        |id| format!("`{}` does not fit `{name}`. These fit: {all}", visible(id)),
    );
    let failure = refused(Exit::Failed, NO_CHOICE, why);
    Err(failure.next("Give one of these ids as the last word of the action."))
}

/// Each other soldier or agent that has or had the conversation of this one.
fn others_of(service: &Service, people: &People, target: Target<'_>, profile: &str) -> Vec<Holder> {
    let conversation = match target {
        Target::Soldier(own) => own.conversation.clone(),
        Target::ByHand(own) => service.owners_by_hand.present(own.id, profile),
    };
    let Some(conversation) = conversation else {
        return Vec::new();
    };
    let is_the_target = |one: &Soldier| matches!(target, Target::Soldier(own) if own.id == one.id);
    let had = |one: &&Soldier| !is_the_target(one) && one.conversations.contains(&conversation);
    let soldiers = people.soldiers.iter().filter(had);
    let soldiers = soldiers.map(|one| Holder::Named(one.name.to_string()));
    let own = match target {
        Target::Soldier(_) => None,
        Target::ByHand(own) => Some(own.id),
    };
    let counts = |one: &Owner| one.had(&conversation);
    let by_hand = service.by_hand.holders(service, own, counts);
    let mut others: Vec<_> = soldiers
        .chain(by_hand.into_iter().map(|one| one.0))
        .collect();
    // The agents that ended have no names, so one of them stands for each.
    others.dedup();
    others
}

/// Write a question, its file, and a message about it as one change.
fn keep(
    service: &Service,
    question: Question,
    message: Option<Message>,
    version: (String, String, &str),
) -> Result<(), StateError> {
    keep_with(service, question, message, version, Vec::new())
}

/// The same, together with other changes.
fn keep_with(
    service: &Service,
    question: Question,
    message: Option<Message>,
    (by, at, what): (String, String, &str),
    mut changes: Vec<Change>,
) -> Result<(), StateError> {
    let drawn = service.items.draw_up(NewVersion {
        id: question.id(),
        content: Some(question.file()),
        by,
        at,
        what: format!("{}: {what}", question.id()),
    })?;
    changes.extend(service.questions.change(question.number, &question)?);
    changes.extend(drawn.changes.iter().cloned());
    match message {
        Some(message) => service
            .messages
            .send_with(&service.soldiers, message, changes)?,
        None => service.soldiers.commit(&changes)?,
    }
    service.questions.set(question.number, question);
    service.items.take(drawn);
    Ok(())
}

/// The question with an id.
fn find(service: &Service, id: &str, what: &str) -> Result<Question, Failure> {
    let number = number_of('d', id);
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
    let look = || {
        let people = People::look(service).map_err(|error| failed(NOT_ANSWERED, &error))?;
        let user = caller_of(service, &people, caller, pid, NOT_ANSWERED)?;
        if user.id != PartyId::User {
            let why = "only the user answers a question";
            return Err(
                Failure::new(Exit::Failed, "service/only-the-user", NOT_ANSWERED, why)
                    .next("Wait for the answer. It comes to the soldier that asked."),
            );
        }
        Ok((people, user, find(service, id, NOT_ANSWERED)?))
    };
    let decide = |question: &Question| {
        question.decide(text, &clock::now()).map_err(|error| {
            let why = error.to_string();
            Failure::new(Exit::Failed, "questions/no-answer", NOT_ANSWERED, why)
                .next("Give one of its numbers, or the text for an open question.")
        })
    };
    // An answer that nobody takes needs no number for its message.
    let (.., question) = look()?;
    if let Some(first) = question.decision {
        return Ok(Reply::AnsweredBefore(first));
    }
    decide(&question)?;
    let numbers = service.messages.numbers();
    numbers.must_find(service, NOT_ANSWERED).await?;
    // Another answer can come in that time.
    let (people, user, mut question) = look()?;
    if let Some(first) = question.decision {
        return Ok(Reply::AnsweredBefore(first));
    }
    let decision = decide(&question)?;
    let at = decision.at.clone();
    let asker = people.now(&question.asker);
    let mut message = Messages::draw_up(
        user.clone(),
        asker.clone(),
        Form::Bare,
        question.answer(&decision),
    );
    message.at.clone_from(&at);
    question.notes.push(Note {
        by: user.name.clone(),
        at: at.clone(),
        text: format!("answer: {}", decision.text),
    });
    question.decision = Some(decision.clone());
    let text = question.content.question.clone();
    keep(
        service,
        question,
        Some(message),
        (user.name, at, "the answer of the user"),
    )
    .map_err(|error| failed(NOT_ANSWERED, &error))?;
    tasks::tell_the_owners(service);
    let note = note(service, &people, &asker);
    Ok(Reply::Answered(Answered {
        sent: Sent {
            id: id.to_owned(),
            to: asker.name,
            note,
        },
        question: text,
        decision,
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
    let look = || {
        let people = People::look(service).map_err(|error| failed(NOT_ASSIGNED, &error))?;
        let by = caller_of(service, &people, caller, pid, NOT_ASSIGNED)?;
        let question = find(service, id, NOT_ASSIGNED)?;
        let aide = people
            .find(aide)
            .ok_or_else(|| unknown(aide, &people.names(), NOT_ASSIGNED))?;
        let name = &aide.name;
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
        Ok((people, by, question, aide))
    };
    // A refusal needs no number for its message, and the look for one can take a while.
    look()?;
    let numbers = service.messages.numbers();
    numbers.must_find(service, NOT_ASSIGNED).await?;
    let (people, by, mut question, aide) = look()?;
    let at = clock::now();
    question.give_to(aide.clone(), by.clone(), &at);
    let text = question.for_a_helper(&people.now(&question.asker).name);
    let from = Party::program();
    let message = Messages::draw_up(from, aide.clone(), Form::Whole, text);
    keep(
        service,
        question,
        Some(message),
        (by.name, at, "an aide has it"),
    )
    .map_err(|error| failed(NOT_ASSIGNED, &error))?;
    let note = note(service, &people, &aide);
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
            Messages::draw_up(program, by, Form::Message, text)
        });
        let version = (Party::program().name, at, "its aide did not start");
        if let Err(error) = keep(service, question, news, version) {
            tracing::error!("`{}` keeps {id}: {error}", aide.name);
        }
    }
}
