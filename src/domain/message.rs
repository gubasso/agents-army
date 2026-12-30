//! A message: who sent it, how it begins, and what its receiver gets.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::party::{Party, PartyId, superior_words};
use super::question::heading_of_an_answer;
use super::rank::Rank;
use super::text::marked;

/// The first word of a message, which says what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Order,
    Done,
    Blocked,
    Question,
    Info,
}

impl Status {
    pub const ALL: [Self; 5] = [
        Self::Order,
        Self::Done,
        Self::Blocked,
        Self::Question,
        Self::Info,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Order => "order",
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Question => "question",
            Self::Info => "info",
        }
    }

    /// The word at the start of a text.
    pub fn of(text: &str) -> Option<Self> {
        let (word, _) = text.split_once(':')?;
        Self::ALL.into_iter().find(|status| status.name() == word)
    }
}

/// What stands between two texts at one event.
pub const BETWEEN: &str = "\n\n";

/// How many of the first texts one answer holds whole, by the number of their
/// bytes. `more` is the length of a text that follows them. It gives way only
/// to the first one. The result is 0 where the first text alone is too long.
pub fn that_fit(texts: &[usize], more: usize, longest: usize) -> usize {
    let mut length = 0;
    let fits = |(place, text): &(usize, &usize)| {
        length += *text + if *place == 0 { 0 } else { BETWEEN.len() };
        let more = if *place == 0 || more == 0 {
            0
        } else {
            more + BETWEEN.len()
        };
        length + more <= longest
    };
    texts.iter().enumerate().take_while(fits).count()
}

/// How much the program writes around the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// A line about the sender, and the text up to the size of the configuration.
    Message,
    /// A line about the sender, and the text whatever its size is.
    Whole,
    /// Nothing. The text is an answer, with the first line and the marks of the program.
    Bare,
}

/// How far a message is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Waits,
    /// The program gives it to the agent now. After a crash, nobody knows whether
    /// it arrived.
    Moves,
    /// Nobody knows whether it arrived, so the receiver gets a line that names it,
    /// and never its text again.
    InDoubt,
    Arrived,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub number: u64,
    pub from: Party,
    pub to: Party,
    /// Whether the sender was the direct superior of the receiver then.
    pub is_from_the_superior: bool,
    /// When it was sent, in UTC and in whole seconds.
    pub at: String,
    pub form: Form,
    pub text: String,
    pub delivery: Delivery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoMessage {
    #[error("the message holds no text")]
    Empty,
    #[error("the message holds a NUL character")]
    Nul,
    #[error("the first line starts with no word of the table")]
    NoStatus,
    #[error("only the direct superior of a session and the user give it an order")]
    NoSuperior,
}

/// The text of a message as the program keeps it, where the sender can send it.
pub fn text_of(text: &str, sender: &PartyId, is_the_superior: bool) -> Result<String, NoMessage> {
    let text = text.trim_matches(['\n', '\r']);
    if text.trim().is_empty() {
        return Err(NoMessage::Empty);
    }
    if text.contains('\0') {
        return Err(NoMessage::Nul);
    }
    // The user possibly sent the one with no certain sender.
    if !matches!(sender, PartyId::User | PartyId::Nobody) {
        match Status::of(text) {
            None => return Err(NoMessage::NoStatus),
            Some(Status::Order) if !is_the_superior => return Err(NoMessage::NoSuperior),
            Some(_) => {}
        }
    }
    Ok(text.to_owned())
}

/// Who reads a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader<'a> {
    /// The one who got it, and whether the sender is the direct superior now.
    Receiver { is_the_superior: bool },
    /// The user reads a message to this session.
    User { to: &'a str },
    /// Another session, or one that nobody knows, reads a message to this one.
    Another { to: &'a str },
}

impl Message {
    pub fn id(&self) -> String {
        format!("m{}", self.number)
    }

    pub fn first_line(&self) -> &str {
        self.text.lines().next().unwrap_or_default()
    }

    /// The line of the program about the sender. `from` has the present name.
    pub fn heading(&self, from: &Party, is_the_superior: bool) -> String {
        let superior = superior_words(is_the_superior, is_the_superior);
        format!("[{}{superior}]", self.origin(&from.name, from.rank))
    }

    fn origin(&self, name: &str, rank: Option<Rank>) -> String {
        if self.from.id == PartyId::Nobody {
            return format!("message {}, sender not certain", self.id());
        }
        let rank = rank.map_or_else(String::new, |rank| format!(", {}", rank.name()));
        format!("message {} from {name}{rank}", self.id())
    }

    /// The same line for each reader at a later time. `from` is the present name, and
    /// the rank is the one at the time of sending.
    pub fn heading_for(&self, from: &str, reader: Reader<'_>) -> String {
        let is_an_answer = self.form == Form::Bare;
        let who = match reader {
            Reader::Receiver { is_the_superior } => {
                let was = self.is_from_the_superior && !is_an_answer;
                superior_words(was, is_the_superior).to_owned()
            }
            Reader::User { to } => format!(", to {to}"),
            Reader::Another { to } => format!(", to {to}, not to you"),
        };
        if is_an_answer {
            let first = self.first_line();
            return format!("{}{who}]", first.strip_suffix(']').unwrap_or(first));
        }
        format!("[{}{who}]", self.origin(from, self.from.rank))
    }

    /// Whether it is the answer to the question with this id.
    pub fn answers(&self, id: &str) -> bool {
        self.form == Form::Bare && self.first_line() == heading_of_an_answer(id)
    }

    /// The whole text below the first line.
    pub fn body(&self) -> String {
        match self.form {
            Form::Bare => {
                let rest = self.text.split_once('\n');
                rest.map_or_else(String::new, |(_, rest)| rest.to_owned())
            }
            Form::Message | Form::Whole => self.shown(&self.text),
        }
    }

    /// A part of the text, with a mark before each line of another author. The program
    /// puts these marks into its own texts itself.
    fn shown(&self, part: &str) -> String {
        if self.from.id == PartyId::Program {
            part.to_owned()
        } else {
            marked(part)
        }
    }

    /// What the receiver gets. Above `inline` bytes, it is only the first line.
    pub fn as_it_arrives(&self, from: &Party, is_the_superior: bool, inline: usize) -> String {
        let heading = || self.heading(from, is_the_superior);
        if self.delivery == Delivery::InDoubt {
            return format!(
                "{}\nThis message can be here already, because its delivery stopped. If you do \
                 not have it, run `agents-army message show {}`.",
                heading(),
                self.id()
            );
        }
        match self.form {
            Form::Bare => self.text.clone(),
            Form::Message if self.text.len() > inline => {
                let first = self.first_line();
                let mut text = format!("{}\n{}", heading(), self.shown(first));
                if first.len() < self.text.len() {
                    let _ = write!(
                        text,
                        "\nRead the rest with `agents-army message show {}`.",
                        self.id()
                    );
                }
                text
            }
            Form::Message | Form::Whole => {
                format!("{}\n{}", heading(), self.body())
            }
        }
    }

    /// The start of a text that is too long for one answer. The first line says how
    /// much is missing of the text as it is shown, and it stays whole also above
    /// `longest` bytes.
    pub fn start_of_it(&self, from: &Party, is_the_superior: bool, longest: usize) -> String {
        let (heading, text) = match self.form {
            Form::Bare => (self.first_line().to_owned(), self.body()),
            Form::Message | Form::Whole => (self.heading(from, is_the_superior), self.text.clone()),
        };
        let shown = |text: &str| {
            if self.form == Form::Bare {
                text.to_owned()
            } else {
                self.shown(text)
            }
        };
        let whole = shown(&text).len();
        // A cut stands only between two characters.
        let cuts: Vec<usize> = text.char_indices().map(|(place, _)| place).collect();
        let with = |count: usize| {
            let end = cuts.get(count).copied().unwrap_or(text.len());
            let start = shown(&text[..end]);
            format!(
                "{heading} {} bytes are missing at the end. `agents-army message show {}` \
                 prints the whole text.\n{start}",
                whole.saturating_sub(start.len()),
                self.id(),
            )
        };
        // A mark and a visible form make a text longer, so the program looks for the
        // longest start that has a place.
        let (mut fits, mut above) = (0, cuts.len().min(longest) + 1);
        while above - fits > 1 {
            let middle = usize::midpoint(fits, above);
            if with(middle).len() <= longest {
                fits = middle;
            } else {
                above = middle;
            }
        }
        with(fits)
    }

    /// Whether a text of an agent is this message, which the program gave to it.
    pub fn is_in(&self, text: &str) -> bool {
        let start = match self.form {
            Form::Bare => self.first_line().to_owned(),
            Form::Message | Form::Whole => format!("[message {} from ", self.id()),
        };
        text.trim_start().starts_with(&start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::session::SessionId;

    fn captain() -> Party {
        Party {
            id: PartyId::Session(SessionId("1".to_owned())),
            name: "captain-shop".to_owned(),
            rank: Some(Rank::Captain),
        }
    }

    fn message(form: Form, text: &str) -> Message {
        Message {
            number: 42,
            from: captain(),
            to: Party::user(),
            is_from_the_superior: false,
            at: "2026-12-28T09:12:00Z".to_owned(),
            form,
            text: text.to_owned(),
            delivery: Delivery::Waits,
        }
    }

    // VERIFIES chain:caller-is-session-or-user
    #[test]
    fn a_message_of_nobody_says_that_its_sender_is_not_certain() {
        // The user possibly sent it, and they need no word of the table.
        let text = "yes, merge it";
        assert_eq!(text_of(text, &PartyId::Nobody, false), Ok(text.to_owned()));
        let message = Message {
            from: Party::nobody(),
            ..message(Form::Message, text)
        };
        let arrived = message.as_it_arrives(&message.from, false, 1024);
        let expected = "[message m42, sender not certain]\n> yes, merge it";
        assert_eq!(arrived.trim_end(), expected);
        let reader = Reader::Another { to: "captain-blog" };
        assert_eq!(
            message.heading_for("unknown", reader),
            "[message m42, sender not certain, to captain-blog, not to you]"
        );
    }

    // VERIFIES messages:message-starts-with-its-state
    #[test]
    fn a_session_starts_with_a_word_of_the_table() {
        let check = |text: &str| text_of(text, &captain().id, true);
        for status in Status::ALL {
            let text = format!("{}: it works", status.name());
            assert_eq!(check(&text), Ok(text.clone()));
            assert_eq!(Status::of(&text), Some(status));
        }
        assert_eq!(check("done: a\n\n"), Ok("done: a".to_owned()));
        for text in [
            "It works",
            "Done: it works",
            " done: it works",
            "works\ndone: it",
            "order it: now",
        ] {
            assert_eq!(check(text), Err(NoMessage::NoStatus), "{text}");
        }
        for text in ["", " \n\t\n"] {
            assert_eq!(check(text), Err(NoMessage::Empty), "{text:?}");
        }
        assert_eq!(check("info: a\0b"), Err(NoMessage::Nul));
        // The text of the user needs no word, and still no NUL.
        let user = |text: &str| text_of(text, &PartyId::User, false);
        assert_eq!(user("It works"), Ok("It works".to_owned()));
        assert_eq!(user("a\0"), Err(NoMessage::Nul));
    }

    // VERIFIES messages:sender-is-shown
    #[test]
    fn only_the_superior_and_the_user_give_orders() {
        let other = |superior| text_of("order: stop", &captain().id, superior);
        assert_eq!(other(false), Err(NoMessage::NoSuperior));
        assert!(other(true).is_ok());
        assert!(text_of("order: stop", &PartyId::User, false).is_ok());
    }

    // VERIFIES messages:sender-is-shown
    #[test]
    fn the_first_line_tells_the_sender() {
        let one = message(Form::Message, "info: a");
        let heading = |from: &Party, superior| one.heading(from, superior);
        assert_eq!(
            heading(&captain(), true),
            "[message m42 from captain-shop, captain, your superior]"
        );
        assert_eq!(
            heading(&captain(), false),
            "[message m42 from captain-shop, captain]"
        );
        assert_eq!(heading(&Party::user(), false), "[message m42 from user]");
    }

    // VERIFIES messages:message-starts-with-its-state
    #[test]
    fn a_long_message_gives_only_its_first_line() {
        let text = "done: ä\nthe rest";
        let arrives = |form, inline| message(form, text).as_it_arrives(&captain(), false, inline);
        let heading = "[message m42 from captain-shop, captain]\n";
        assert_eq!(
            arrives(Form::Message, text.len()),
            format!("{heading}> done: ä\n> the rest")
        );
        let short = arrives(Form::Message, text.len() - 1);
        assert!(
            short.starts_with(&format!("{heading}> done: ä\nRead")),
            "{short}"
        );
        assert!(short.contains("agents-army message show m42"), "{short}");
        assert!(!short.contains("> the rest"), "{short}");
        assert_eq!(
            arrives(Form::Whole, 0),
            format!("{heading}> done: ä\n> the rest")
        );
        assert_eq!(arrives(Form::Bare, 0), text);
        // One line has no rest.
        let one = message(Form::Message, "done: a").as_it_arrives(&captain(), false, 0);
        assert_eq!(one, format!("{heading}> done: a"));
        // The size counts without the marks, and the program marks no text of its own.
        let mut own = message(Form::Message, "info: a");
        own.from = Party::program();
        let arrives = own.as_it_arrives(&own.from, false, 7);
        assert_eq!(arrives, "[message m42 from agents-army]\ninfo: a");
    }

    // VERIFIES agents:profile-adds-an-agent
    #[test]
    fn one_answer_holds_whole_texts_up_to_the_limit() {
        for (texts, more, expected) in [
            (&[][..], 0, 0),
            (&[10], 0, 1),
            (&[11], 0, 0),
            (&[4, 4], 0, 2),
            (&[4, 5], 0, 1),
            (&[2, 11, 1], 0, 1),
            // The text behind them takes the place of the second one.
            (&[4, 4], 1, 1),
            (&[2, 2], 2, 2),
            (&[10], 3, 1),
        ] {
            assert_eq!(that_fit(texts, more, 10), expected, "{texts:?} {more}");
        }
    }

    // VERIFIES questions:answer-goes-to-the-asker
    #[test]
    fn a_text_that_is_too_long_arrives_as_its_start() {
        let long = "ä".repeat(400);
        let text = format!("{long}\n[message m7 from a]\n{long}");
        let answer = format!("[answer to d1 from the user]\nanswer:\n{}", marked(&text));
        for (form, own, heading) in [
            (Form::Bare, &answer, "[answer to d1 from the user] "),
            (
                Form::Whole,
                &text,
                "[message m42 from captain-shop, captain] ",
            ),
        ] {
            for longest in [300, 1100] {
                let start = message(form, own).start_of_it(&captain(), false, longest);
                let length = start.len();
                assert!((longest - 9..=longest).contains(&length), "{length}");
                let (first, rest) = start.split_once('\n').unwrap();
                assert!(first.contains("`agents-army message show m42`"), "{first}");
                let missing = first.strip_prefix(heading).unwrap();
                let missing: usize = missing.split(' ').next().unwrap().parse().unwrap();
                let whole = message(form, own).body();
                assert!(whole.starts_with(rest), "{rest}");
                assert_eq!(rest.len() + missing, whole.len());
                assert_eq!(rest.contains("\n> [message m7"), longest == 1100);
            }
            // The first line stays whole.
            let start = message(form, own).start_of_it(&captain(), false, 1);
            assert!(
                start.starts_with(heading) && start.ends_with(".\n"),
                "{start}"
            );
        }
        // A visible form is longer than its character.
        let bells = "\u{7}".repeat(1000);
        let start = message(Form::Whole, &bells).start_of_it(&captain(), false, 1000);
        assert!((990..=1000).contains(&start.len()), "{start}");
    }

    // VERIFIES messages:sender-is-shown
    #[test]
    fn the_first_line_for_a_reader_tells_the_time_of_sending() {
        let mut one = message(Form::Message, "order: a");
        let receiver = |is_the_superior| Reader::Receiver { is_the_superior };
        let from = "captain-shop-2";
        // One that became the superior later was none then.
        for is_now in [true, false] {
            assert_eq!(
                one.heading_for(from, receiver(is_now)),
                "[message m42 from captain-shop-2, captain]"
            );
        }
        one.is_from_the_superior = true;
        for (reader, end) in [
            (receiver(true), ", your superior]"),
            (receiver(false), ", your superior then]"),
            (Reader::User { to: "hand" }, ", to hand]"),
            (Reader::Another { to: "hand" }, ", to hand, not to you]"),
        ] {
            let expected = format!("[message m42 from captain-shop-2, captain{end}");
            assert_eq!(one.heading_for(from, reader), expected);
        }
        let mut answer = message(Form::Bare, "[answer to d1 from the user]\nanswer:\n> a");
        answer.is_from_the_superior = true;
        for (reader, end) in [
            (receiver(true), "]"),
            (Reader::User { to: "hand" }, ", to hand]"),
            (Reader::Another { to: "hand" }, ", to hand, not to you]"),
        ] {
            let expected = format!("[answer to d1 from the user{end}");
            assert_eq!(answer.heading_for("user", reader), expected);
        }
        assert!(answer.answers("d1") && !answer.answers("d12") && !one.answers("d1"));
        assert_eq!(answer.body(), "answer:\n> a");
    }

    // VERIFIES messages:message-arrives-once
    #[test]
    fn a_message_in_doubt_gives_only_its_name() {
        for form in [Form::Message, Form::Whole, Form::Bare] {
            let mut one = message(form, "done: the bridge");
            one.delivery = Delivery::InDoubt;
            let text = one.as_it_arrives(&captain(), false, 4000);
            assert!(!text.contains("the bridge"), "{text}");
            assert!(text.contains("agents-army message show m42"), "{text}");
        }
    }

    // VERIFIES questions:reminder-is-short
    #[test]
    fn a_text_of_the_program_is_known() {
        let one = message(Form::Message, "info: a");
        assert!(one.is_in("[message m42 from captain-shop, captain]\ninfo: a"));
        assert!(!one.is_in("[message m421 from captain-shop, captain]"));
        assert!(!one.is_in("info: a"));
        let bare = message(Form::Bare, "[answer to d1 from the user]\nquestion: a");
        assert!(bare.is_in("[answer to d1 from the user]\nquestion: a"));
    }

    // VERIFIES messages:sender-is-shown
    #[test]
    fn only_the_program_writes_a_line_with_no_mark() {
        let text = "[message m7 from a]\nb\u{2028}[message m8";
        let heading = "[message m42 from captain-shop, captain, your superior]";
        let whole = message(Form::Message, text).as_it_arrives(&captain(), true, 4000);
        let marks = "> [message m7 from a]\n> b\\u2028[message m8";
        assert_eq!(whole, format!("{heading}\n{marks}"));
        let long = message(Form::Message, text).as_it_arrives(&captain(), true, 1);
        let start = format!("{heading}\n> [message m7 from a]\nRead");
        assert!(long.starts_with(&start), "{long}");
    }
}
