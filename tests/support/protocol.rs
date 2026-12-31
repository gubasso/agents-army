//! The messages between a fake program and the test that started it.
//!
//! Each fake program connects to `world.sock` in the folder of the test and
//! sends one line of JSON for each message. The test answers in the same way.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The part that a fake program plays. The file `roles/<program>` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Agent,
    Cage,
    Command,
    Desktop,
    Editor,
    /// The program that runs a script, such as `node`. The last line of the
    /// script names what it plays.
    Interpreter,
    Sudo,
    Systemctl,
    SystemdRun,
    Terminal,
    /// The program behind one session, where each session has a program of its own.
    Session,
}

/// How a program was started.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub role: Role,
    pub name: String,
    pub pid: i32,
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub dir: PathBuf,
}

/// A message of a fake program to the test.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToWorld {
    Hello(Box<Hello>),
    /// The one question of a program that only asks and ends.
    Call {
        stdin: String,
    },
    /// The state of an agent changed.
    Agent(AgentState),
    /// An agent showed a desktop notification.
    Notified,
    Done {
        id: u64,
        result: Value,
    },
}

/// A message of the test to a fake program.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToFake {
    Welcome(Plan),
    Answer(Answer),
    Do { id: u64, order: Order },
}

/// A program that `systemd-run` gives to systemd.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Unit {
    pub name: Option<String>,
    pub argv: Vec<String>,
    pub dir: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    /// The process that lends its three streams.
    pub streams_of: Option<i32>,
    /// Whether the caller waits for the end.
    pub wait: bool,
    pub kill_mode: Option<String>,
}

/// What a program prints, and how it ends.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Answer {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// What a program does by itself, before the first order.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Plan {
    /// Print this and end at once.
    pub end_at_once: Option<Answer>,
    /// A turn of the agent goes on until the test ends it.
    pub long_turns: bool,
    /// The agent does not read the message of a notice.
    pub leaves_notices: bool,
    /// The agent asks the user before its first event, and goes on after a yes.
    pub asks_at_the_start: Option<Wait>,
    /// The plugin of the agent holds each text back, and the agent gets none.
    pub holds_texts: bool,
    /// After the key Esc, the agent refuses each text of its plugin until the user
    /// types something. The plugin then sends one notice of each text in another
    /// way, and this tells whether the agent takes it.
    pub second_way: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentState {
    pub conversation: String,
    pub doing: Doing,
    /// How many turns ended.
    pub turns: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    Starting,
    Idle,
    Working,
    WaitingForTheUser,
}

/// The wait of an agent for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wait {
    Permission,
    Dialog,
    Menu,
}

impl Wait {
    /// The word of the agent for this wait. Only its profile tells the kind.
    #[must_use]
    pub const fn own_word(self) -> &'static str {
        match self {
            Self::Permission => "tool_approval",
            Self::Dialog => "trust_question",
            Self::Menu => "choice",
        }
    }
}

/// One thing that a test makes a fake program do.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Run a program as a child, with the environment and the folder of this one.
    Run {
        argv: Vec<String>,
        stdin: String,
    },
    /// Print to stdout and to stderr.
    Print {
        stdout: String,
        stderr: String,
    },
    /// Read stdin to its end.
    ReadStdin,
    /// Ask on the terminal and read one line.
    AskOnTheTerminal {
        prompt: String,
        hidden: bool,
    },
    /// Replace the text on the screen of an editor.
    Draw {
        text: String,
    },
    End {
        code: i32,
    },
    /// Start a program on this terminal, and go on. The result is its process.
    Start {
        argv: Vec<String>,
        dir: PathBuf,
        env: BTreeMap<String, String>,
        terminal: PathBuf,
    },

    // The orders of an agent.
    StartTurn {
        text: String,
    },
    EndTurn,
    /// Write a text to the user. Several parts stand in one entry as a list.
    Say {
        parts: Vec<String>,
    },
    Deliver {
        text: String,
    },
    WaitForTheUser {
        kind: Wait,
    },
    /// Each field of the event with its path. The agent writes to the first one.
    EditFile {
        paths: Vec<(String, PathBuf)>,
        content: String,
    },
    OpenMenu,
    /// The running tool calls ended, and the turn goes on.
    Step,
    HoldTexts {
        on: bool,
    },
    StopPlugin,
    RefuseTextsAfterAStop {
        notices: bool,
    },
    /// Open this conversation, or a new one. No event tells it, but the title does.
    OpenConversation {
        id: Option<String>,
    },
    Compact,
    SetContextTokens {
        tokens: u64,
    },
    LongTurns {
        on: bool,
    },
    LeaveNotices {
        on: bool,
    },
    /// At the next message, run this command before the turn ends.
    OnNextMessage {
        argv: Vec<String>,
    },
    SetTitle {
        text: String,
    },
}
