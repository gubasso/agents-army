//! The output of `message`, `answer`, and `assign`.

use serde::Serialize;

use super::table::{Cell, facts, is_for_a_person, table};
use crate::domain::message::Status;
use crate::domain::text::visible;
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

/// Print one message in full. `local` gives a time the form for a person.
pub fn show(message: &ShownMessage, local: fn(&str) -> String) -> Result<(), Failure> {
    let what = if message.is_an_answer {
        "Answered"
    } else {
        "Sent"
    };
    let (heading, at) = (visible(&message.heading), local(&message.at));
    let text = &message.text;
    let end = if text.ends_with('\n') { "" } else { "\n" };
    super::text(&format!("{heading}\n{what} on {at}.\n{text}{end}"))
}
