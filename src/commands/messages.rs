//! `message`, `ask`, `answer`, and `assign`.

use std::io;

use super::client;
use crate::adapters::{clock, files};
use crate::cli::messages::{AnswerArgs, AskArgs, AssignArgs, MessageArgs, MessageCommand};
use crate::domain::question::Content;
use crate::protocol::{Asked, Exit, Failure, Reply, Request, Sent};
use crate::ui;

const NOT_SENT: &str = "The message was not sent.";
const NOT_SHOWN: &str = "The messages were not shown.";
const NOT_ASKED: &str = "No question was asked.";
const NOT_ANSWERED: &str = "The question was not answered.";
const NOT_ASSIGNED: &str = "Nobody got the question.";

fn call(request: &Request, what: &str) -> Result<Reply, Failure> {
    let socket = client::socket_of_the_caller(what)?;
    client::call(&socket, request, None, what)
}

/// The text of an argument, or of stdin for `-`. The command reads it with the
/// access of its caller.
pub fn text_of(argument: String, what: &str) -> Result<String, Failure> {
    if argument != "-" {
        return Ok(argument);
    }
    let failed = |why: String| Failure::new(Exit::Failed, "program/stdin", what, why);
    let text = files::read_up_to(io::stdin().lock(), files::BY_HAND);
    let text = text.map_err(|error| failed(format!("stdin cannot be read: {error}")))?;
    String::from_utf8(text).map_err(|_| failed("stdin holds no UTF-8 text".to_owned()))
}

pub fn message(args: MessageArgs) -> Result<Exit, Failure> {
    match args.command {
        Some(MessageCommand::Show { id }) => show(id),
        Some(MessageCommand::List { json }) => list(json),
        Some(MessageCommand::Wait { exit_code }) => super::wait::run(exit_code),
        None => send(
            args.session.unwrap_or_default(),
            args.text.unwrap_or_default(),
        ),
    }
}

fn send(to: String, text: String) -> Result<Exit, Failure> {
    let text = text_of(text, NOT_SENT)?;
    match call(&Request::Message { to, text }, NOT_SENT)? {
        Reply::Sent(sent) => {
            let what = format!("The message {} goes to `{}`.", sent.id, sent.to);
            tell(&what, &sent)
        }
        _ => Err(client::wrong_answer(NOT_SENT)),
    }
}

fn tell(what: &str, sent: &Sent) -> Result<Exit, Failure> {
    ui::messages::sent(what, sent.note.as_deref())?;
    Ok(Exit::Done)
}

fn list(as_json: bool) -> Result<Exit, Failure> {
    match call(&Request::Messages, NOT_SHOWN)? {
        Reply::Messages(messages) => {
            ui::messages::list(&messages, as_json, clock::local)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}

fn show(id: String) -> Result<Exit, Failure> {
    match call(&Request::ShowMessage { id }, NOT_SHOWN)? {
        Reply::Message(message) => {
            ui::messages::show(&message, clock::local)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}

pub fn ask(args: AskArgs) -> Result<Exit, Failure> {
    let context = args.context.map(|text| text_of(text, NOT_ASKED));
    let context = context.transpose()?;
    let asked = match args.authorize {
        Some(action) => Asked::Authorization {
            action,
            reason: args.question.into_iter().chain(context).collect(),
        },
        None => Asked::Question(Content {
            question: args.question.unwrap_or_default(),
            context: context.unwrap_or_default(),
            options: args.options,
            recommended: args.recommend,
            is_open: args.open,
        }),
    };
    let task = args.task;
    match call(&Request::Question { asked, task }, NOT_ASKED)? {
        Reply::Asked { id, gone } => {
            ui::tasks::warn_of(&gone);
            ui::text(&format!("id={id}\n"))?;
            Ok(Exit::Done)
        }
        reply => Err(super::tasks::no_tasks(reply, NOT_ASKED)),
    }
}

pub fn answer(args: AnswerArgs) -> Result<Exit, Failure> {
    let (id, text) = (args.id, text_of(args.answer, NOT_ANSWERED)?);
    match call(&Request::Answer { id, text }, NOT_ANSWERED)? {
        Reply::Answered(answered) => {
            ui::messages::answered(&answered, clock::local)?;
            Ok(Exit::Done)
        }
        Reply::AnsweredBefore(first) => {
            let at = clock::local(&first.at);
            let why = format!("it has the answer `{}` since {at}", first.text);
            Err(Failure::new(
                Exit::Failed,
                "questions/answered",
                NOT_ANSWERED,
                why,
            ))
        }
        _ => Err(client::wrong_answer(NOT_ANSWERED)),
    }
}

pub fn assign(args: AssignArgs) -> Result<Exit, Failure> {
    let (id, aide) = (args.id, args.aide);
    match call(&Request::Assign { id, aide }, NOT_ASSIGNED)? {
        Reply::Assigned(sent) => {
            let what = format!("The question {} goes to `{}`.", sent.id, sent.to);
            tell(&what, &sent)
        }
        _ => Err(client::wrong_answer(NOT_ASSIGNED)),
    }
}
