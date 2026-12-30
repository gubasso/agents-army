//! The output of `message`, `answer`, and `assign`.

use serde::Serialize;

use super::table::{Cell, facts, is_for_a_person, table};
use crate::domain::message::Status;
use crate::domain::text::{lines_of, visible};
use crate::protocol::{Answered, Failure, ListedMessage, ShownMessage};

/// Say what is on its way, and why it does not arrive at once.
pub fn sent(what: &str, note: Option<&str>) -> Result<(), Failure> {
    let note = note.map_or_else(String::new, |note| format!("{}\n", visible(note)));
    super::text(&format!("{}\n{note}", visible(what)))
}

/// Tell the answer that goes to the session that asked.
pub fn answered(answered: &Answered, local: fn(&str) -> String) -> Result<(), Failure> {
    let Answered {
        sent,
        question,
        decision,
    } = answered;
    if is_for_a_person() {
        let to = format!("The answer to {} goes to `{}`.", sent.id, sent.to);
        self::sent(&to, sent.note.as_deref())?;
        return super::text(&table(&[
            vec![Cell::plain("question"), Cell::plain(question)],
            vec![Cell::plain("answer"), Cell::plain(&decision.text)],
            vec![Cell::plain("answered"), Cell::plain(&local(&decision.at))],
        ]));
    }
    let text = facts(&[
        ("id", &sent.id),
        ("question", question),
        ("answer", &decision.text),
        ("answered_at", &decision.at),
    ]);
    let note = sent.note.as_deref();
    let note = note.map_or_else(String::new, |note| format!("{}\n", visible(note)));
    super::text(&(text + &note))
}

/// Print one line for each message, with its id first. `local` gives a time the
/// form for a person.
pub fn list(
    messages: &[ListedMessage],
    as_json: bool,
    local: fn(&str) -> String,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        messages: &'a [ListedMessage],
    }
    if as_json {
        return super::json(&Object { messages });
    }
    let rows = messages.iter().map(|message| {
        let is_there = if message.delivered {
            "delivered"
        } else {
            "waits"
        };
        vec![
            Cell::plain(&message.id),
            Cell::plain(&message.from),
            Cell::plain(&message.to),
            Cell::plain(&local(&message.at)),
            Cell::plain(message.state.map_or("-", Status::name)),
            Cell::plain(is_there),
            Cell::plain(&message.first_line),
        ]
    });
    super::text(&table(&rows.collect::<Vec<_>>()))
}

/// Print one message in full.
pub fn show(message: &ShownMessage) -> Result<(), Failure> {
    let text = lines_of(&message.text);
    super::text(&format!("{}\n{text}", visible(&message.heading)))
}
