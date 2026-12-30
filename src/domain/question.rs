//! A question to the user: what it holds, which answers fit, and its texts.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::enabled::is_id;
use super::own_conversation::Holder;
use super::party::{Party, PartyId};
use super::rank::Rank;
use super::session::SessionId;
use super::text::{in_a_shell, lines_of, marked, visible};

/// The two options of an authorization.
const YES_OR_NO: [&str; 2] = ["yes", "no"];

/// The headings of the file, below the one with the question.
const HEADINGS: [&str; 4] = ["## Context", "## Options", "## Notes", "## Messages"];

/// What the asker wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Content {
    pub question: String,
    pub context: String,
    pub options: Vec<String>,
    /// The number of an option, from 1.
    pub recommended: Option<usize>,
    /// Whether a text of the user is an answer too.
    pub is_open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoQuestion {
    #[error("the question holds no text")]
    NoText,
    #[error("the question has no context")]
    NoContext,
    #[error("the question has more than one line")]
    LongQuestion,
    #[error("option {0} has more than one line")]
    LongOption(usize),
    #[error("option {0} holds no text")]
    EmptyOption(usize),
    #[error("the question has fewer than two options, and it is not open")]
    TooFewOptions,
    #[error("the question has no option {0}, which `--recommend` names")]
    NoSuchOption(usize),
    #[error("the question holds a NUL character")]
    Nul,
}

impl Content {
    pub fn check(&self) -> Result<(), NoQuestion> {
        let has_lines = |text: &str| text.contains(['\n', '\r']);
        let texts = [&self.question, &self.context];
        if texts
            .into_iter()
            .chain(&self.options)
            .any(|text| text.contains('\0'))
        {
            return Err(NoQuestion::Nul);
        }
        if self.question.trim().is_empty() {
            return Err(NoQuestion::NoText);
        }
        if has_lines(&self.question) {
            return Err(NoQuestion::LongQuestion);
        }
        if self.context.trim().is_empty() {
            return Err(NoQuestion::NoContext);
        }
        for (option, number) in self.options.iter().zip(1..) {
            if option.trim().is_empty() {
                return Err(NoQuestion::EmptyOption(number));
            }
            if has_lines(option) {
                return Err(NoQuestion::LongOption(number));
            }
        }
        if self.options.len() < 2 && !self.is_open {
            return Err(NoQuestion::TooFewOptions);
        }
        match self.recommended {
            Some(number) if !(1..=self.options.len()).contains(&number) => {
                Err(NoQuestion::NoSuchOption(number))
            }
            _ => Ok(()),
        }
    }

    /// The options, each with its number. `shown` gives such a line its form.
    fn options(&self, shown: fn(&str) -> String) -> String {
        let mut text = String::new();
        for (option, number) in self.options.iter().zip(1..) {
            let mark = if self.recommended == Some(number) {
                " (recommended)"
            } else {
                ""
            };
            let _ = writeln!(text, "{}", shown(&format!("{number}. {option}{mark}")));
        }
        if self.is_open {
            if !text.is_empty() {
                text.push('\n');
            }
            text += "The question is open, so a text is an answer too.\n";
        }
        text
    }
}

/// What an authorization permits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verb {
    Retire,
    Restart,
    Adopt,
    Promote,
    Move,
}

impl Verb {
    const ALL: [Self; 5] = [
        Self::Retire,
        Self::Restart,
        Self::Adopt,
        Self::Promote,
        Self::Move,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Retire => "retire",
            Self::Restart => "restart",
            Self::Adopt => "adopt",
            Self::Promote => "promote",
            Self::Move => "move",
        }
    }
}

/// The words after `--authorize`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WantedAction {
    pub verb: Verb,
    pub session: String,
    pub rank: Option<Rank>,
    /// The new superior, or `None` where the action keeps the present one.
    pub superior: Option<String>,
    /// The id of the agent, where an adoption names one.
    pub agent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoAction {
    #[error(
        "it takes `retire <session>`, `restart <session>`, \
         `adopt <session> <rank> <superior> [<agent>]`, `promote <session> <rank> <superior>`, or \
         `move <session> <superior>`"
    )]
    Form,
    #[error("`{0}` is no id of an agent, which has 1 to 64 characters of `a-z`, `0-9`, and `-`")]
    Agent(String),
}

impl WantedAction {
    pub fn parse(text: &str) -> Result<Self, NoAction> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let (verb, words) = words.split_first().ok_or(NoAction::Form)?;
        let mut all = Verb::ALL.into_iter();
        let verb = all.find(|one| one.name() == *verb).ok_or(NoAction::Form)?;
        let (words, agent) = match (verb, words) {
            (Verb::Adopt, [words @ .., agent]) if words.len() == 3 => (words, Some(agent)),
            _ => (words, None),
        };
        if let Some(id) = agent.filter(|id| !is_id(id)) {
            return Err(NoAction::Agent(visible(id)));
        }
        let (session, rank, superior) = match (verb, words) {
            (Verb::Retire | Verb::Restart, [session]) => (session, None, None),
            (Verb::Adopt | Verb::Promote, [session, rank, superior]) => {
                let rank = Rank::parse(rank).ok_or(NoAction::Form)?;
                (session, Some(rank), Some(superior))
            }
            (Verb::Move, [session, superior]) => (session, None, Some(superior)),
            _ => return Err(NoAction::Form),
        };
        Ok(Self {
            verb,
            session: (*session).to_owned(),
            rank,
            superior: superior.map(|name| (*name).to_owned()),
            agent: agent.map(|id| (*id).to_owned()),
        })
    }
}

/// The agent that an adoption starts again. It permits no other one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdoptedAgent {
    /// The id in `agents.list`.
    pub id: String,
    pub command: Vec<String>,
    pub dir: String,
}

/// The one action that an authorization is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub verb: Verb,
    pub session: Party,
    pub rank: Option<Rank>,
    /// The new superior, or the present one where the action keeps it.
    pub superior: Party,
    /// What an adoption starts. A promotion of an agent outside the chain is one too.
    pub agent: Option<AdoptedAgent>,
}

impl Action {
    /// The question about this action. `others` holds each other one that has or had
    /// the conversation of an adoption, and `reason` holds the texts of the asker.
    pub fn content(&self, asker: &Party, others: &[Holder], reason: &[&str]) -> Content {
        let (verb, session) = (self.verb.name(), &self.session.name);
        let superior = &self.superior.name;
        let rank = self.rank.map_or_default(Rank::name);
        let agent = self.agent.as_ref().map_or_else(String::new, |agent| {
            let mut words = format!(" with the agent `{}`", agent.id);
            if let Some(last) = others.last() {
                let names: Vec<String> = others.iter().map(ToString::to_string).collect();
                let names = names.join(", ");
                let end = if *last == Holder::Ended { "," } else { "" };
                let _ = write!(words, ", in the conversation that {names}{end} has or had");
            }
            words
        });
        let how = match self.verb {
            Verb::Retire | Verb::Restart => format!(", which stands under `{superior}`"),
            Verb::Adopt => format!(" as `{rank}` under `{superior}`{agent}"),
            Verb::Promote => format!(" to `{rank}` under `{superior}`{agent}"),
            Verb::Move => format!(" to the superior `{superior}`"),
        };
        let mut context = format!(
            "`{}` asks for an authorization. A yes permits this action one time: {verb} \
             `{session}`{how}.",
            asker.name
        );
        if let Some(agent) = &self.agent {
            let _ = write!(
                context,
                " It starts the agent `{}` in the folder `{}` with the command `{}`.",
                agent.id,
                visible(&agent.dir),
                visible(&in_a_shell(&agent.command))
            );
        }
        for text in reason {
            let _ = write!(context, "\n\n{text}");
        }
        Content {
            question: format!("Can `{}` {verb} `{session}`{how}?", asker.name),
            context,
            options: YES_OR_NO.map(str::to_owned).to_vec(),
            recommended: None,
            is_open: false,
        }
    }
}

/// The answer of the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    /// The number of the option, or `None` for a text.
    pub option: Option<usize>,
    /// The option with its number, or the text.
    pub text: String,
    pub at: String,
}

/// One entry below `## Messages`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The name of its author at that time.
    pub by: String,
    pub at: String,
    pub text: String,
}

/// An aide that got the item, and who gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Helper {
    pub aide: Party,
    pub by: Party,
}

/// The task that waits for the answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingTask {
    /// Whose task file it is in.
    pub owner: SessionId,
    pub id: String,
    /// Whether the owner still has to hear that the task is ready.
    pub is_owed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub number: u64,
    pub asker: Party,
    pub content: Content,
    /// What an authorization permits.
    pub action: Option<Action>,
    pub task: Option<WaitingTask>,
    /// When it was asked, in UTC and in whole seconds.
    pub at: String,
    pub decision: Option<Decision>,
    pub helpers: Vec<Helper>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoAnswer {
    #[error("the answer holds no text")]
    Empty,
    #[error("the question takes only {0}")]
    NoOption(String),
}

/// The first line of the answer to a question.
pub fn heading_of_an_answer(id: &str) -> String {
    format!("[answer to {id} from the user]")
}

impl Question {
    pub fn id(&self) -> String {
        format!("d{}", self.number)
    }

    /// The answer that a text of the user is.
    pub fn decide(&self, text: &str, at: &str) -> Result<Decision, NoAnswer> {
        let text = text.trim();
        let options = &self.content.options;
        let numbered = |number: usize| format!("{number}, {}", options[number - 1]);
        let number = text.parse::<usize>().ok();
        let number = number.filter(|number| (1..=options.len()).contains(number));
        let shown = match number {
            Some(number) => numbered(number),
            None if text.is_empty() => return Err(NoAnswer::Empty),
            None if self.content.is_open => text.to_owned(),
            None => {
                let all = (1..=options.len()).map(|number| format!("`{}`", numbered(number)));
                return Err(NoAnswer::NoOption(all.collect::<Vec<_>>().join(" or ")));
            }
        };
        Ok(Decision {
            option: number,
            text: shown,
            at: at.to_owned(),
        })
    }

    /// What the asker gets.
    pub fn answer(&self, decision: &Decision) -> String {
        format!(
            "{}\nquestion:\n{}\nanswer:\n{}",
            heading_of_an_answer(&self.id()),
            marked(&self.content.question),
            marked(&decision.text)
        )
    }

    /// Add an aide, with a note for the reader of the item.
    pub fn give_to(&mut self, aide: Party, by: Party, at: &str) {
        self.notes.push(Note {
            by: by.name.clone(),
            at: at.to_owned(),
            text: given_to(&aide),
        });
        self.helpers.push(Helper { aide, by });
    }

    /// Take the item from an aide that never started, and give who gave it.
    pub fn take_from(&mut self, aide: &PartyId, at: &str) -> Option<Party> {
        let mut helpers = self.helpers.iter();
        let place = helpers.position(|helper| helper.aide.id == *aide)?;
        let Helper { aide, by } = self.helpers.remove(place);
        // An earlier aide can have the same name.
        let given = given_to(&aide);
        let note = self.notes.iter_mut().rfind(|note| note.text == given);
        if let Some(note) = note {
            *note = Note {
                by: Party::program().name,
                at: at.to_owned(),
                text: "The aide did not start, so it does not have the question.".to_owned(),
            };
        }
        Some(by)
    }

    /// The whole item for an aide. `asker` is the present name.
    pub fn for_a_helper(&self, asker: &str) -> String {
        let content = &self.content;
        format!(
            "The question {} of `{asker}` is with you now. The user answers it with \
             `agents-army answer {}`, and the answer goes to `{asker}`.\n\n{}",
            self.id(),
            self.id(),
            [
                format!("# {}\n\n{}", self.id(), marked(&content.question)),
                format!("{}\n\n{}", HEADINGS[0], marked(content.context.trim_end())),
                format!("{}\n\n{}", HEADINGS[1], content.options(marked).trim_end()),
            ]
            .join("\n\n")
        )
    }

    /// The file of the item. The user can edit it.
    pub fn file(&self) -> String {
        let mut text = format!("# {}: {}\n", self.id(), visible(&self.content.question));
        let context = under_a_heading(&self.content.context);
        let messages: Vec<String> = self.notes.iter().map(Note::entry).collect();
        let parts = [
            context,
            self.content.options(visible),
            String::new(),
            messages.join("\n"),
        ];
        for (heading, part) in HEADINGS.into_iter().zip(parts) {
            let _ = write!(text, "\n{heading}\n");
            if !part.is_empty() {
                let _ = write!(text, "\n{part}");
            }
        }
        text
    }
}

fn given_to(aide: &Party) -> String {
    format!("`{}` has the question now.", aide.name)
}

impl Note {
    fn entry(&self) -> String {
        let text = under_a_heading(&self.text);
        format!("### {}, {}\n\n{text}", self.by, self.at)
    }
}

/// A text for the file. A line in it that looks like a heading of the file gets a
/// sign before it, which Markdown does not show.
fn under_a_heading(text: &str) -> String {
    let lines = lines_of(text.trim_end());
    let lines = lines.lines().map(|line| {
        let is_heading = HEADINGS.contains(&line.trim_end());
        format!("{}{line}\n", if is_heading { "\\" } else { "" })
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::session::SessionId;

    fn party(name: &str) -> Party {
        Party {
            id: PartyId::Session(SessionId(name.to_owned())),
            name: name.to_owned(),
            rank: Some(Rank::Captain),
        }
    }

    fn content() -> Content {
        Content {
            question: "Which login method?".to_owned(),
            context: "The shop has two doors.\nBoth work.\n".to_owned(),
            options: vec!["password".to_owned(), "magic link".to_owned()],
            recommended: Some(2),
            is_open: false,
        }
    }

    fn question(content: Content) -> Question {
        Question {
            number: 12,
            asker: party("worker-shop"),
            content,
            action: None,
            task: None,
            at: "2026-12-28T09:12:00Z".to_owned(),
            decision: None,
            helpers: Vec::new(),
            notes: Vec::new(),
        }
    }

    // VERIFIES questions:question-carries-its-context
    #[test]
    fn each_part_of_a_question_is_there() {
        assert_eq!(content().check(), Ok(()));
        let with = |change: fn(&mut Content)| {
            let mut content = content();
            change(&mut content);
            content.check()
        };
        assert_eq!(
            with(|c| c.question = " ".to_owned()),
            Err(NoQuestion::NoText)
        );
        assert_eq!(
            with(|c| c.question = "a\nb".to_owned()),
            Err(NoQuestion::LongQuestion)
        );
        assert_eq!(
            with(|c| c.context = "\n".to_owned()),
            Err(NoQuestion::NoContext)
        );
        assert_eq!(with(|c| c.context.push('\0')), Err(NoQuestion::Nul));
        assert_eq!(
            with(|c| c.options[1] = "a\rb".to_owned()),
            Err(NoQuestion::LongOption(2))
        );
        assert_eq!(
            with(|c| c.options[0] = String::new()),
            Err(NoQuestion::EmptyOption(1))
        );
        for number in [0, 3] {
            let mut content = content();
            content.recommended = Some(number);
            assert_eq!(content.check(), Err(NoQuestion::NoSuchOption(number)));
        }
        let mut few = content();
        few.recommended = None;
        few.options.pop();
        assert_eq!(few.check(), Err(NoQuestion::TooFewOptions));
        few.is_open = true;
        assert_eq!(few.check(), Ok(()));
        few.options.clear();
        assert_eq!(few.check(), Ok(()));
    }

    // VERIFIES questions:answer-goes-to-the-asker
    #[test]
    fn the_answer_has_the_form_of_the_contract() {
        let question = question(content());
        let decision = question.decide(" 2\n", "now").unwrap();
        assert_eq!(decision.option, Some(2));
        let expected = "[answer to d12 from the user]\nquestion:\n> Which login method?\n\
                        answer:\n> 2, magic link";
        assert_eq!(question.answer(&decision), expected);
        for wrong in ["0", "3", "magic link", "-1"] {
            let error = question.decide(wrong, "now").unwrap_err();
            let expected = "`1, password` or `2, magic link`".to_owned();
            assert_eq!(error, NoAnswer::NoOption(expected), "{wrong}");
        }
    }

    // VERIFIES questions:only-the-user-answers
    #[test]
    fn an_open_question_takes_a_text() {
        let mut content = content();
        content.is_open = true;
        let mut question = question(content);
        let decide = |question: &Question, text: &str| question.decide(text, "now");
        let decision = decide(&question, "a heron\nat the pond").unwrap();
        assert_eq!(decision.text, "a heron\nat the pond");
        assert_eq!(decide(&question, "1").unwrap().option, Some(1));
        assert_eq!(decide(&question, " \n"), Err(NoAnswer::Empty));
        question.content.options.clear();
        question.content.recommended = None;
        let decision = decide(&question, "1").unwrap();
        assert_eq!((decision.option, &*decision.text), (None, "1"));
    }

    // VERIFIES questions:question-carries-its-context
    #[test]
    fn the_file_has_each_heading_in_its_order() {
        let mut question = question(content());
        question.content.context = "One.\n## Options\n\u{1b}[2J".to_owned();
        question.notes.push(Note {
            by: "user".to_owned(),
            at: "2026-12-28T09:13:00Z".to_owned(),
            text: "answer: 2, magic link".to_owned(),
        });
        let expected = "# d12: Which login method?\n\n\
                        ## Context\n\nOne.\n\\## Options\n\\u001b[2J\n\n\
                        ## Options\n\n1. password\n2. magic link (recommended)\n\n\
                        ## Notes\n\n\
                        ## Messages\n\n### user, 2026-12-28T09:13:00Z\n\nanswer: 2, magic link\n";
        assert_eq!(question.file(), expected);
    }

    // VERIFIES questions:helper-takes-a-question
    #[test]
    fn a_helper_gets_the_whole_item() {
        let text = question(content()).for_a_helper("worker-shop");
        for part in [
            "d12",
            "Which login method?",
            "\n> The shop has two doors.\n> Both work.\n",
            "\n> 1. password\n> 2. magic link (recommended)",
            "`worker-shop`",
        ] {
            assert!(text.contains(part), "no `{part}` in {text}");
        }
    }

    // VERIFIES questions:authorization-names-one-action
    #[test]
    fn only_the_forms_of_the_contract_are_an_action() {
        let parse = |text: &str| {
            let action = WantedAction::parse(text).ok()?;
            let agent = action.agent;
            let own = (action.verb, action.session, action.rank, action.superior);
            Some((own, agent))
        };
        let shop = || "captain-shop".to_owned();
        let superior = || Some("general".to_owned());
        for (text, expected) in [
            ("retire captain-shop", (Verb::Retire, shop(), None, None)),
            (
                " restart  captain-shop ",
                (Verb::Restart, shop(), None, None),
            ),
            (
                "adopt captain-shop captain general",
                (Verb::Adopt, shop(), Some(Rank::Captain), superior()),
            ),
            (
                "promote captain-shop lieutenant general",
                (Verb::Promote, shop(), Some(Rank::Lieutenant), superior()),
            ),
            (
                "move captain-shop general",
                (Verb::Move, shop(), None, superior()),
            ),
        ] {
            assert_eq!(parse(text), Some((expected, None)), "{text}");
        }
        let (_, agent) = parse("adopt captain-shop captain general claude").unwrap();
        assert_eq!(agent.as_deref(), Some("claude"));
        for text in [
            "",
            "retire",
            "retire captain-shop general",
            "praise captain-shop",
            "adopt captain-shop general",
            "adopt captain-shop king general",
            "adopt captain-shop king general claude",
            "adopt captain-shop captain general claude more",
            "promote captain-shop captain general claude",
            "move captain-shop",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    // VERIFIES questions:authorization-names-one-action
    #[test]
    fn an_authorization_names_its_action_and_offers_two_words() {
        let content = |verb, rank| {
            let action = Action {
                verb,
                session: party("captain-shop"),
                rank,
                superior: party("colonel-move"),
                agent: (verb == Verb::Adopt).then(|| AdoptedAgent {
                    id: "claude-safe".to_owned(),
                    command: vec!["env".to_owned(), "a b".to_owned()],
                    dir: "/work/shop".to_owned(),
                }),
            };
            let reason = ["Can it go?", "The shop is closed."];
            action.content(&party("general"), &[], &reason)
        };
        for (verb, rank, words) in [
            (Verb::Retire, None, "retire `captain-shop`"),
            (Verb::Restart, None, "restart `captain-shop`"),
            (
                Verb::Adopt,
                Some(Rank::Captain),
                "as `captain` under `colonel-move` with the agent `claude-safe`?",
            ),
            (
                Verb::Promote,
                Some(Rank::Lieutenant),
                "to `lieutenant` under",
            ),
            (Verb::Move, None, "move `captain-shop` to"),
        ] {
            let content = content(verb, rank);
            assert_eq!(content.check(), Ok(()));
            assert_eq!(content.options, ["yes", "no"]);
            for word in [words, "`captain-shop`", "`colonel-move`", verb.name()] {
                let question = &content.question;
                assert!(question.contains(word), "no `{word}` in {question}");
            }
            let reason = &content.context;
            let agent = "the agent `claude-safe` in the folder `/work/shop` with the command \
                         `env 'a b'`.";
            assert_eq!(reason.contains(agent), verb == Verb::Adopt, "{reason}");
            assert!(
                reason.ends_with("\n\nCan it go?\n\nThe shop is closed."),
                "{reason}"
            );
        }
    }

    // VERIFIES questions:authorization-names-one-action
    #[test]
    fn an_adoption_names_who_else_had_the_conversation() {
        for (verb, how) in [(Verb::Adopt, "as"), (Verb::Promote, "to")] {
            let action = Action {
                verb,
                session: party("agent-shop"),
                rank: Some(Rank::Worker),
                superior: party("general"),
                agent: Some(AdoptedAgent {
                    id: "claude".to_owned(),
                    command: vec!["claude".to_owned()],
                    dir: "/work/shop".to_owned(),
                }),
            };
            let others = ["captain-shop", "agent-shop-2"];
            let others = others.map(|name| Holder::Named(name.to_owned()));
            let content = action.content(&party("general"), &others, &[]);
            let words = format!(
                "{} `agent-shop` {how} `worker` under `general` with the agent `claude`, in the \
                 conversation that `captain-shop`, `agent-shop-2` has or had",
                verb.name()
            );
            for text in [&content.question, &content.context] {
                assert!(text.contains(&words), "{text}");
            }
        }
    }
}
