//! The requests of a command, and the answers of the service.
//!
//! A connection carries one request and one answer. Each of them is one line of
//! JSON. Only after the text of a [`Request::Wait`], the caller sends a second line.

use std::io::{self, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::adapters::environment::Variables;
use crate::adapters::files::Source;
use crate::config::profile::agent::Settings;
use crate::config::{Context, Problem, Reading};
use crate::domain::check::{HostCheck, HostLook};
use crate::domain::item::Item;
use crate::domain::message::Status;
use crate::domain::question::{Content, Decision, WantedAction};
use crate::domain::rank::Rank;
use crate::domain::rule::Rule;
use crate::domain::soldier::{Event, Instructions, SoldierId, State};
use crate::domain::task::change::TaskChange;
use crate::domain::task::ready::{Filter, ListedDomain, ListedTask, ReadyTasks};

/// What a command asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// The configuration in one context.
    Config { context: Context, ask: Ask },
    /// A soldier for an order.
    Open(Order),
    /// The place of a soldier, and for the user its tab in front.
    Focus { name: String },
    /// The caller could not become the agent of a soldier that opened with
    /// `--here`.
    NotStarted { id: SoldierId },
    /// The process of a new tab becomes the agent of this soldier only where its
    /// opening still counts.
    Start { id: SoldierId },
    /// The soldiers, or the ones of the project that holds this folder.
    List { live: bool, dir: Option<String> },
    /// The agent profiles.
    Agents,
    /// The checks of `doctor` that look at the host.
    Look(HostLook),
    /// The settings that an agent needs.
    Settings { agent: String },
    /// The soldier that calls.
    Me,
    /// The items that wait for the user.
    Pending,
    /// A command of the caller failed, and it has no terminal for its error.
    Failed { command: String, error: String },
    /// The rules of a rank in one context.
    Rules { rank: Rank, context: Context },
    /// A message from the caller. The text is there, and no path.
    Message { to: String, text: String },
    /// The messages that the caller sent or got.
    Messages,
    /// One message in full.
    ShowMessage { id: String },
    /// A question of the caller to the user.
    Question {
        asked: Asked,
        /// The task that waits for the answer.
        task: Option<String>,
    },
    /// The answer of the user.
    Answer { id: String, text: String },
    /// An aide gets a question.
    Assign { id: String, aide: String },
    /// The next text for the agent of the soldier. The answer comes when it is
    /// there, and then the caller says with a [`Receipt`] whether it printed it.
    Wait,
    /// The agent of the soldier reports something, in its own words.
    Event { kind: Event, text: String },
    /// The task file of the caller, or of the soldier with this name.
    Tasks {
        owner: Option<String>,
        view: TaskView,
    },
    /// A change of the same file.
    ChangeTasks {
        owner: Option<String>,
        change: TaskChange,
    },
    /// What only the service knows about itself.
    Health,
    /// What the service sees on the host, for `doctor`.
    Host,
    /// The files of the state that nobody can read. The look can take minutes.
    Files,
}

impl Request {
    /// Whether the service gives a new id for it.
    pub const fn needs_an_id(&self) -> bool {
        matches!(
            self,
            Self::Open(_)
                | Self::Message { .. }
                | Self::Question { .. }
                | Self::Answer { .. }
                | Self::Assign { .. }
        )
    }

    /// Whether the answer depends on who calls. A message arrives from anybody, and a
    /// waiting command of nobody ends at once. The report of a failure changes only the
    /// list of the failures, and `doctor` works for each caller.
    pub const fn depends_on_the_caller(&self) -> bool {
        match self {
            Self::Open(_)
            | Self::Focus { .. }
            | Self::NotStarted { .. }
            | Self::List { .. }
            | Self::Me
            | Self::Pending
            | Self::Messages
            | Self::ShowMessage { .. }
            | Self::Question { .. }
            | Self::Answer { .. }
            | Self::Assign { .. }
            | Self::Event { .. }
            | Self::Tasks { .. }
            | Self::ChangeTasks { .. } => true,
            Self::Config { .. }
            | Self::Start { .. }
            | Self::Agents
            | Self::Look(_)
            | Self::Settings { .. }
            | Self::Failed { .. }
            | Self::Rules { .. }
            | Self::Message { .. }
            | Self::Wait
            | Self::Health
            | Self::Host
            | Self::Files => false,
        }
    }

    /// Whether a second try after a lost answer does no work twice.
    pub const fn can_run_twice(&self) -> bool {
        matches!(
            self,
            Self::Config { .. }
                | Self::List { .. }
                | Self::Agents
                | Self::Look(_)
                | Self::Settings { .. }
                | Self::Me
                | Self::Start { .. }
                | Self::Pending
                | Self::Rules { .. }
                | Self::Tasks { .. }
                | Self::Health
                | Self::Host
                | Self::Files
        )
    }
}

/// What a caller wants to see of a task file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskView {
    /// The domains, and the tasks that fit.
    List(Filter),
    Ready,
    /// Each problem.
    Problems,
}

/// The soldier that a caller wants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    /// Only the user can leave it out.
    pub rank: Option<Rank>,
    /// The full path of the folder that the caller gave.
    pub dir: Option<String>,
    /// The folder of the caller.
    pub from: String,
    pub name: Option<String>,
    pub brief: Option<GivenBrief>,
    pub scope: Option<String>,
    /// The name of the superior, or `user`. Only the user can give it.
    pub superior: Option<String>,
    pub agent: Option<String>,
    pub desktop: Option<String>,
    pub is_new: bool,
    /// Whether the agent runs in the terminal of the caller.
    pub is_here: bool,
    /// Whether the user gave no command, which shows the general that runs.
    pub is_bare: bool,
}

/// What a soldier asks the user for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asked {
    Question(Content),
    /// The program writes the question, and the texts of the caller are the reason.
    Authorization {
        action: WantedAction,
        reason: Vec<String>,
    },
}

/// A brief that the command read with the access of its caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenBrief {
    pub text: String,
    /// The file, or `None` for stdin.
    pub file: Option<Source>,
}

/// A question about the configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// The value in use of each key.
    List,
    /// The value of one key.
    Get { key: String, all_levels: bool },
    /// The values that can be read, with each mistake.
    Check,
}

/// The end of a request.
pub type Answer = Result<Reply, Failure>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// The first line for a [`Request::Wait`] that goes on. Its text comes later.
    Waits,
    Config(Configured),
    Opened(Opened),
    /// A soldier gave no command, and gets the help.
    Help,
    Place(ShownPlace),
    Soldiers(Vec<Listed>),
    Agents(Vec<ListedAgent>),
    HostChecks(Vec<HostCheck>),
    Rules(ShownRules),
    Settings(Settings),
    Me(Box<Me>),
    Items(Vec<Item>),
    Sent(Sent),
    Messages(Vec<ListedMessage>),
    Message(ShownMessage),
    Asked {
        /// The id of the new question.
        id: String,
        /// The comments that the task file lost.
        gone: Vec<FileProblem>,
    },
    Answered(Answered),
    /// The first answer, which counts.
    AnsweredBefore(Decision),
    Assigned(Sent),
    /// The answer to an event, for the agent.
    ForTheAgent(String),
    /// The same, where a part of the event does not count, with the reason.
    Warned {
        text: Option<String>,
        warning: String,
    },
    Tasks(ListedTasks),
    Ready(ShownReady),
    /// The problems of a task file, also where the caller wants its tasks.
    TaskProblems(Vec<FileProblem>),
    /// The end of a check. A warning is no problem.
    CheckedTasks {
        problems: Vec<FileProblem>,
        warnings: Vec<FileProblem>,
    },
    /// The task file has the change, and it lost these comments.
    TasksChanged(Vec<FileProblem>),
    Health(Health),
    Host(Host),
    Files(StateFiles),
    Nothing,
}

/// The tasks of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedTasks {
    pub domains: Vec<ListedDomain>,
    pub tasks: Vec<ListedTask>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownReady {
    pub tasks: ReadyTasks,
    pub warnings: Vec<String>,
}

/// A line of a file that a person can edit, and what is with it, with its fields in their order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileProblem {
    pub file: String,
    /// `None` for a problem of the whole file.
    pub line: Option<usize>,
    pub text: String,
}

/// What the service tells `doctor`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub version: String,
    /// The names of the soldiers whose socket is not open.
    pub closed: Vec<String>,
    /// Whether the user wants notifications, or the mistake that hides it.
    pub notifies: Result<bool, String>,
    pub lost: Vec<LostNumber>,
}

/// The last number of a letter that the program does not know now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostNumber {
    pub letter: char,
    /// The file that holds the number.
    pub record: String,
    /// The highest number that the program found, or `None` before the end of a look.
    pub highest: Option<u64>,
    /// The place that nobody can use, and why. `None` while the program looks.
    pub closed: Option<(String, String)>,
}

/// What a look at the host found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    pub unit: Unit,
    pub desktop: Desktop,
}

/// The unit of the service, with the path of its file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    Installed(String),
    Missing(String),
    /// Nobody can read it, for this cause.
    Closed(String, String),
    /// Nobody knows its folder.
    NoFolder,
}

/// What a look for the service of the desktop notification found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Desktop {
    ShowsNotifications,
    /// No service shows a notification. The value tells whether the systemd of the
    /// user holds a desktop, or why nobody knows it.
    Silent(Result<bool, String>),
    /// Why the session bus tells nothing.
    NoBus(String),
}

/// What a look at each file of the state found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateFiles {
    pub damaged: Vec<Damaged>,
    /// What the look cannot tell.
    pub unknown: Vec<Unknown>,
}

/// A part of the state that nobody has to put back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unknown {
    pub place: String,
    pub text: String,
    pub next: String,
}

/// A file of the state that stops its own part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Damaged {
    /// The path, with the line where one is known.
    pub place: String,
    /// The owner, where it is a task file that a person can repair.
    pub owner: Option<String>,
}

/// What is on its way to a soldier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// The id of the message or of the question.
    pub id: String,
    /// The name of the receiver.
    pub to: String,
    /// Why it does not arrive at once.
    pub note: Option<String>,
}

/// The answer of the user, on its way to the soldier that asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    pub sent: Sent,
    pub question: String,
    pub decision: Decision,
}

/// A message of `message list`, with its fields in their order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedMessage {
    pub id: String,
    pub from: String,
    pub to: String,
    pub at: String,
    pub state: Option<Status>,
    pub first_line: String,
    pub delivered: bool,
}

/// One message in full.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownMessage {
    pub heading: String,
    /// When it was sent, or when the user answered.
    pub at: String,
    pub is_an_answer: bool,
    /// The text below the first line, with its marks.
    pub text: String,
}

/// The soldier that takes the order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub name: String,
    pub dir: String,
    /// The folder of the caller, where the soldier works in another one.
    pub instead_of: Option<String>,
    /// Whether it ran before.
    pub was_there: bool,
    pub start: Option<Start>,
    /// The conversation of its agent, where the agent told it already.
    pub conversation: Option<String>,
    /// The desktop of its session, where one is known.
    pub desktop: Option<String>,
    /// What the caller has to know about a soldier that opened.
    pub warnings: Vec<String>,
}

/// The tab of a soldier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownPlace {
    pub name: String,
    /// The name of the terminal profile.
    pub terminal: String,
    pub session: String,
    pub tab: String,
    /// The desktop of the session, where one is known.
    pub desktop: Option<String>,
    pub in_front: bool,
    /// The mistakes of the configuration that did not stop the command.
    pub warnings: Vec<String>,
}

/// The program that the caller becomes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub id: SoldierId,
    /// The program and its arguments.
    pub command: Vec<String>,
    pub env: Variables,
    /// The names of the variables that the agent takes from the terminal of the caller.
    pub of_the_terminal: Vec<String>,
}

/// A soldier of `list`, with its fields in their order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    pub rank: Option<Rank>,
    pub superior: String,
    pub task: Option<String>,
    pub agent: String,
    /// The id of the conversation, once the agent told it.
    pub conversation: Option<String>,
    pub state: State,
    pub dir: String,
    pub scope: Option<String>,
    pub generation: u32,
    pub context_tokens: Option<u64>,
    pub chain: String,
    pub older_rules: bool,
}

/// An agent of `agent list`, or a profile that no agent has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedAgent {
    /// The id of the agent, or the name of the profile.
    pub name: String,
    /// What starts the agent, or `None` for a profile alone.
    pub command: Option<Vec<String>>,
    /// The arguments of the user for it.
    pub args: Vec<String>,
    pub profile: String,
    /// The file of the user, or `None` for a profile of the program.
    pub file: Option<String>,
    pub in_use: bool,
    pub cannot: Vec<String>,
    /// The mistakes, which the list tells beside its fields.
    pub problems: Vec<Problem>,
}

/// The soldier that called, with what its agent got last.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub soldier: Listed,
    /// The line with the scope of its first message. An agent with no rank has none.
    pub scope_line: Option<String>,
    /// The line above the order that names its author. An order of the program has none.
    pub author_line: Option<String>,
    /// An agent that the user started by hand got none.
    pub instructions: Option<Instructions>,
}

/// The rules of a rank.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownRules {
    pub rules: Vec<Rule>,
    /// The mistakes of the configuration that did not stop the command.
    pub warnings: Vec<String>,
}

/// Values of the configuration in one context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configured {
    /// The root of the project whose values count.
    pub project: Option<String>,
    pub values: Vec<Reading>,
    pub problems: Vec<Problem>,
    pub warnings: Vec<String>,
}

/// Why a command did not do its work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// A fixed name, such as `config/mistake`.
    pub code: Box<str>,
    pub what: String,
    pub why: String,
    pub next: Option<Box<str>>,
    /// Commands for the caller, each on a line of its own.
    pub commands: Box<[String]>,
    /// The mistakes of the configuration that did not cause the failure.
    pub warnings: Box<[String]>,
    pub exit: Exit,
}

/// What a caller did with a text that it waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Receipt {
    Printed,
    NotPrinted,
}

/// How a command ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exit {
    Done,
    /// The command refused or failed.
    Failed,
    WrongUse,
    /// The configuration holds a mistake.
    Configuration,
    /// The code that the caller of the command chose.
    Chosen(u8),
}

impl Exit {
    pub const fn code(self) -> u8 {
        match self {
            Self::Done => 0,
            Self::Failed => 1,
            Self::WrongUse => 2,
            Self::Configuration => 78,
            Self::Chosen(code) => code,
        }
    }
}

impl Failure {
    pub fn new(exit: Exit, code: &str, what: &str, why: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            what: what.to_owned(),
            why: why.into(),
            next: None,
            commands: Box::default(),
            warnings: Box::default(),
            exit,
        }
    }

    #[must_use]
    pub fn next(mut self, step: impl Into<String>) -> Self {
        self.next = Some(step.into().into());
        self
    }
}

/// Write a message as one line.
pub fn encode(message: &impl Serialize) -> serde_json::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    Ok(line)
}

/// As [`encode`], for a message that needs no copy in memory.
pub fn encode_into(mut out: &mut dyn Write, message: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut out, message)?;
    out.write_all(b"\n")
}

pub fn decode<T: DeserializeOwned>(line: &[u8]) -> serde_json::Result<T> {
    serde_json::from_slice(line)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn a_message_is_one_line_and_arrives_as_it_was(why in ".*", next in prop::option::of(".*")) {
            let mut failure = Failure::new(Exit::Failed, "a/b", "Nothing.", why);
            failure.next = next.map(Into::into);
            let sent: Answer = Err(failure);
            let line = encode(&sent).unwrap();
            prop_assert_eq!(line.iter().position(|byte| *byte == b'\n'), Some(line.len() - 1));
            prop_assert_eq!(decode::<Answer>(&line).unwrap(), sent);
        }
    }
}
