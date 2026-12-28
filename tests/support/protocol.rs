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
    Terminal,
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
    Compact,
    SetContextTokens {
        tokens: u64,
    },
    LongTurns {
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
