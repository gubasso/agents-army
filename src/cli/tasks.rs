//! The command line of `task`, and what `domain` and `track` share with it.

use clap::builder::{NonEmptyStringValueParser, PossibleValuesParser, TypedValueParser};
use clap::{Args, Subcommand};

use crate::domain::task::{Entry, NoEntry, Outcome, Status, is_slug};

fn status() -> impl TypedValueParser<Value = Status> {
    PossibleValuesParser::new(Status::ALL.map(Status::name))
        .try_map(|text| Status::parse(&text).ok_or("no status"))
}

fn outcome() -> impl TypedValueParser<Value = Outcome> {
    PossibleValuesParser::new(Outcome::ALL.map(Outcome::name))
        .try_map(|text| Outcome::parse(&text).ok_or("no outcome"))
}

pub fn id(text: &str) -> Result<String, &'static str> {
    if is_slug(text) {
        Ok(text.to_owned())
    } else {
        Err("an id has lowercase words with dashes")
    }
}

/// An id, or an empty text that takes the field away.
pub fn id_or_nothing(text: &str) -> Result<String, &'static str> {
    if text.is_empty() {
        Ok(String::new())
    } else {
        id(text)
    }
}

/// A text with at least one character and no line end.
pub fn one_line(text: &str) -> Result<String, &'static str> {
    if text.is_empty() {
        Err("the text is empty")
    } else if text.contains(['\n', '\r']) {
        Err("the text has more than one line")
    } else {
        Ok(text.to_owned())
    }
}

/// An id of a list, or `None` for an empty text.
fn id_of_a_list(text: &str) -> Result<Option<String>, &'static str> {
    id_or_nothing(text).map(|id| Some(id).filter(|id| !id.is_empty()))
}

fn entry_of_a_list(text: &str) -> Result<Option<Entry>, NoEntry> {
    if text.is_empty() {
        Ok(None)
    } else {
        Entry::parse(text).map(Some)
    }
}

#[expect(clippy::unnecessary_wraps, reason = "clap takes only this form")]
fn path_of_a_list(text: &str) -> Result<Option<String>, NoEntry> {
    Ok(Some(text.to_owned()).filter(|path| !path.is_empty()))
}

#[derive(Debug, Args)]
pub struct OwnerArgs {
    /// The soldier whose task file it is. By default, it is the caller. A soldier can
    /// read only its own file and the one of a soldier below it.
    #[arg(long, value_name = "SOLDIER", value_parser = NonEmptyStringValueParser::new())]
    pub owner: Option<String>,
}

/// The owner for a command that changes the file.
#[derive(Debug, Args)]
pub struct ChangedOwnerArgs {
    /// The soldier whose task file changes. By default, it is the caller. Only the
    /// user can name another one.
    #[arg(long, value_name = "SOLDIER", value_parser = NonEmptyStringValueParser::new())]
    pub owner: Option<String>,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the task is in the file
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner

Stdin holds one text, so one of `--order`, `--done-when`, and `--note` can be `-`. Other
soldiers can see the summary, and each of the other two, while the command runs.")]
pub struct AddTaskArgs {
    /// The new id, in lowercase words with dashes.
    #[arg(value_parser = id)]
    pub id: String,
    /// The track that holds the task.
    #[arg(long, value_name = "ID", value_parser = id)]
    pub track: Option<String>,
    /// The domain of the task. By default, it is the one of its track.
    #[arg(long, value_name = "ID", value_parser = id)]
    pub domain: Option<String>,
    /// What the task is, in one line. Other soldiers can see it while the command runs.
    #[arg(long, value_name = "TEXT", value_parser = one_line, allow_hyphen_values = true)]
    pub summary: String,
    /// What the worker does, or `-` for stdin. Other soldiers can see an argument while
    /// the command runs.
    #[arg(
        long,
        value_name = "TEXT",
        value_parser = NonEmptyStringValueParser::new(),
        allow_hyphen_values = true
    )]
    pub order: String,
    /// The condition that you check at the end, or `-` for stdin. Other soldiers can see
    /// an argument while the command runs.
    #[arg(
        long,
        value_name = "TEXT",
        value_parser = NonEmptyStringValueParser::new(),
        allow_hyphen_values = true
    )]
    pub done_when: String,
    /// A task that comes first. Give it once or more.
    #[arg(long, value_name = "ID", value_parser = id)]
    pub depends_on: Vec<String>,
    /// A file that the task changes, from the root of the project. Give it once or
    /// more.
    #[arg(long, value_name = "PATH", value_parser = NonEmptyStringValueParser::new())]
    pub touches: Vec<String>,
    /// What the task waits for: `decision:<id>`, `script:<id>`, or `reboot`. Give it
    /// once or more.
    #[arg(long, value_name = "ENTRY", value_parser = Entry::parse)]
    pub waits_for: Vec<Entry>,
    /// The id of the agent of the worker. By default, it is the one of the rank.
    #[arg(long, value_name = "ID", value_parser = NonEmptyStringValueParser::new())]
    pub agent: Option<String>,
    /// The branch of the task. By default, it is the one of its track.
    #[arg(long, value_name = "NAME", value_parser = NonEmptyStringValueParser::new())]
    pub branch: Option<String>,
    /// How to handle the task, or `-` for stdin. Other soldiers can see an argument
    /// while the command runs.
    #[arg(
        long,
        value_name = "TEXT",
        value_parser = NonEmptyStringValueParser::new(),
        allow_hyphen_values = true
    )]
    pub note: Option<String>,
    #[command(flatten)]
    pub owner: ChangedOwnerArgs,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the task has the new values
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner

Stdin holds one text, so one of `--order`, `--done-when`, and `--note` can be `-`. Other
soldiers can see each other text while the command runs.")]
pub struct EditTaskArgs {
    /// The id of the task.
    #[arg(value_parser = id)]
    pub id: String,
    /// The track that holds the task. An empty value takes it away.
    #[arg(long, value_name = "ID", value_parser = id_or_nothing)]
    pub track: Option<String>,
    /// The domain of the task. An empty value takes it away, and then the one of the
    /// track counts.
    #[arg(long, value_name = "ID", value_parser = id_or_nothing)]
    pub domain: Option<String>,
    /// What the task is, in one line. Other soldiers can see it while the command runs.
    #[arg(long, value_name = "TEXT", value_parser = one_line, allow_hyphen_values = true)]
    pub summary: Option<String>,
    /// What the worker does, or `-` for stdin. Other soldiers can see an argument while
    /// the command runs.
    #[arg(
        long,
        value_name = "TEXT",
        value_parser = NonEmptyStringValueParser::new(),
        allow_hyphen_values = true
    )]
    pub order: Option<String>,
    /// The condition that you check at the end, or `-` for stdin. Other soldiers can see
    /// an argument while the command runs.
    #[arg(
        long,
        value_name = "TEXT",
        value_parser = NonEmptyStringValueParser::new(),
        allow_hyphen_values = true
    )]
    pub done_when: Option<String>,
    /// A task that comes first. The given ones replace the whole list, and an empty
    /// value leaves it empty.
    #[arg(long, value_name = "ID", value_parser = id_of_a_list)]
    pub depends_on: Vec<Option<String>>,
    /// A file that the task changes, from the root of the project. The given ones
    /// replace the whole list, and an empty value leaves it empty.
    #[arg(long, value_name = "PATH", value_parser = path_of_a_list)]
    pub touches: Vec<Option<String>>,
    /// What the task waits for: `decision:<id>`, `script:<id>`, or `reboot`. The given
    /// ones replace the whole list, and an empty value leaves it empty.
    #[arg(long, value_name = "ENTRY", value_parser = entry_of_a_list)]
    pub waits_for: Vec<Option<Entry>>,
    /// The id of the agent of the worker. An empty value takes it away.
    #[arg(long, value_name = "ID")]
    pub agent: Option<String>,
    /// The branch of the task. An empty value takes it away.
    #[arg(long, value_name = "NAME")]
    pub branch: Option<String>,
    /// How to handle the task, or `-` for stdin. An empty value takes it away. Other
    /// soldiers can see an argument while the command runs.
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub note: Option<String>,
    #[command(flatten)]
    pub owner: ChangedOwnerArgs,
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// Add a task in `todo`.
    Add(AddTaskArgs),
    /// Change what you name of a task, and nothing else.
    Edit(EditTaskArgs),
    /// Remove a task in `todo` that no other task depends on.
    #[command(after_help = "\
Exit codes:
  0  the task is gone
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Remove {
        /// The id of the task.
        #[arg(value_parser = id)]
        id: String,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
    /// Close a task in `todo` that nobody does, as `cut` or as `reshaped`.
    #[command(after_help = "\
Exit codes:
  0  the task is closed
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Close {
        /// The id of the task.
        #[arg(value_parser = id)]
        id: String,
        /// How the task ends.
        #[arg(long, value_name = "OUTCOME", default_value = "done", value_parser = outcome())]
        outcome: Outcome,
        /// The task that replaces a `reshaped` one. Each task that depends on the
        /// closed one then depends on it.
        #[arg(
            long,
            value_name = "ID",
            value_parser = id,
            required_if_eq("outcome", "reshaped")
        )]
        successor: Option<String>,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
    /// Show each domain with the number of its open tasks, and then the tasks by
    /// status.
    #[command(after_help = "\
Exit codes:
  0  the tasks were shown
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    List {
        /// Show only the tasks with this status. Give it once or more.
        #[arg(long = "status", value_name = "STATUS", value_parser = status())]
        statuses: Vec<Status>,
        /// Show only the tasks of this track.
        #[arg(long, value_name = "ID", value_parser = id)]
        track: Option<String>,
        /// Show only the tasks of this domain.
        #[arg(long, value_name = "ID", value_parser = id)]
        domain: Option<String>,
        #[command(flatten)]
        owner: OwnerArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show the tasks that can start by track, and what each blocked one waits for.
    #[command(after_help = "\
Exit codes:
  0  the tasks were shown
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Ready {
        #[command(flatten)]
        owner: OwnerArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print each problem of the task file with its line.
    #[command(after_help = "\
Exit codes:
  0  the task file holds no problem
  1  the task file or its history holds a problem, or the command was refused or
     failed
  2  wrong use, or the caller owns no task file and named no owner")]
    Validate {
        #[command(flatten)]
        owner: OwnerArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}
