//! The command lines of `message`, `ask`, `answer`, and `assign`.

use clap::{Args, Subcommand};

use crate::domain::question::WantedAction;

#[derive(Debug, Args)]
#[command(
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true,
    disable_help_subcommand = true,
    override_usage = "agents-army message <SESSION> <TEXT>\n       \
                      agents-army message show <ID>\n       \
                      agents-army message list [--json]\n       \
                      agents-army message wait [--exit-code <CODE>]",
    after_help = "\
Exit codes:
  0  the message is on its way, or it waits for its receiver
  1  no session has the name, or the command was refused or failed
  2  wrong use, or the text starts with no word of the list"
)]
pub struct MessageArgs {
    #[command(subcommand)]
    pub command: Option<MessageCommand>,
    /// The name of the receiver.
    #[arg(required = true)]
    pub session: Option<String>,
    /// The text, or `-` for stdin. For a session, it starts with `order:`, `done:`,
    /// `blocked:`, `question:`, or `info:`. Only the direct superior gives an order.
    /// Other sessions can see an argument while the command runs, but not stdin.
    #[arg(required = true, allow_hyphen_values = true)]
    pub text: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum MessageCommand {
    /// Print one message in full, also one of another session.
    #[command(after_help = "\
Exit codes:
  0  the message was shown
  1  no message has the id, the question has no answer yet, or the command failed
  2  wrong use")]
    Show {
        /// The id of the message, such as `m42`, or of an answered question, such as
        /// `d12`.
        id: String,
    },
    /// Show each message that you sent or got. You have each waiting one after it.
    #[command(after_help = "\
Exit codes:
  0  the messages were shown
  1  the command failed
  2  wrong use")]
    List {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Wait until a text is there for this session and no turn runs, and print it. It
    /// is for an agent that wakes up when a command in the background ends.
    #[command(after_help = "\
Exit codes:
  0  no text comes: a turn started, the session ended or has a new process, a newer
     `message wait` runs, or the caller is not the agent of a session
  1  the text was not printed
  2  wrong use
With a text, the command ends with the code of `--exit-code`.")]
    Wait {
        /// The exit code after a text, from 0 to 255.
        #[arg(long, value_name = "CODE", default_value_t = 0)]
        exit_code: u8,
    },
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the user has the question, and its id was printed
  1  the command was refused or failed
  2  wrong use, or a part of the question is missing

Only the context can come from stdin. Other sessions can see the question and each
option while the command runs, so put private details only into the context.")]
pub struct AskArgs {
    /// The question in one line. Other sessions can see it while the command runs.
    #[arg(required_unless_present = "authorize", allow_hyphen_values = true)]
    pub question: Option<String>,
    /// What the user needs to know, or `-` for stdin. They read it without your
    /// conversation. Other sessions can see an argument while the command runs, but
    /// not stdin.
    #[arg(
        long,
        value_name = "TEXT",
        required_unless_present = "authorize",
        allow_hyphen_values = true
    )]
    pub context: Option<String>,
    /// One possible answer in one line. Give it two times or more. Other sessions can
    /// see it while the command runs.
    #[arg(long = "option", value_name = "TEXT", allow_hyphen_values = true)]
    pub options: Vec<String>,
    /// The number of the option that you recommend.
    #[arg(long, value_name = "NUMBER")]
    pub recommend: Option<usize>,
    /// Take a text as the answer.
    #[arg(long)]
    pub open: bool,
    /// The task that waits for the answer. A worker names only its own task.
    #[arg(long, value_name = "ID")]
    pub task: Option<String>,
    /// Ask for one action: `retire <session>`, `restart <session>`,
    /// `adopt <session> <rank> <superior> [<agent>]`,
    /// `promote <session> <rank> <superior>`, or `move <session> <superior>`. The
    /// question and the context are then the reason.
    #[arg(
        long,
        value_name = "ACTION",
        value_parser = WantedAction::parse,
        conflicts_with_all = ["options", "recommend", "open"]
    )]
    pub authorize: Option<WantedAction>,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the answer is on its way to the session that asked
  1  the answer was refused, or the command failed
  2  wrong use")]
pub struct AnswerArgs {
    /// The id of the question, such as `d12`.
    pub id: String,
    /// The number of an option, or the text for an open question. `-` reads either one
    /// from stdin. Other sessions can see an argument while the command runs, but not
    /// stdin.
    #[arg(allow_hyphen_values = true)]
    pub answer: String,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the aide gets the question
  1  the command was refused or failed
  2  wrong use")]
pub struct AssignArgs {
    /// The id of the question, such as `d12`.
    pub id: String,
    /// The name of the aide.
    pub aide: String,
}
