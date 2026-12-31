//! The commands that change a task file.

use std::path::Path;

use super::no_tasks;
use crate::cli::domains::DomainCommand;
use crate::cli::tasks::{AddTaskArgs, ChangedOwnerArgs, EditTaskArgs};
use crate::cli::tracks::TrackCommand;
use crate::commands::{client, messages, soldiers};
use crate::domain::task::Outcome;
use crate::domain::task::change::{DomainFields, TaskChange, TaskFields, TrackFields};
use crate::domain::task::problem::List;
use crate::protocol::{Exit, Failure, Reply, Request};
use crate::ui;

const NOT_CHANGED: &str = "The task file was not changed.";

pub fn domain(command: DomainCommand) -> Result<Exit, Failure> {
    match command {
        DomainCommand::Add { id, summary, owner } => {
            let summary = Some(summary);
            let fields = DomainFields { summary };
            send(TaskChange::AddDomain { id, fields }, owner, "was added")
        }
        DomainCommand::Edit { id, summary, owner } => {
            let fields = DomainFields { summary };
            send(TaskChange::EditDomain { id, fields }, owner, HAS_THEM)
        }
        DomainCommand::Remove { id, owner } => remove(List::Domains, id, owner),
    }
}

pub fn track(command: TrackCommand) -> Result<Exit, Failure> {
    match command {
        TrackCommand::Add {
            id,
            summary,
            branch,
            dir,
            domain,
            owner,
        } => {
            let fields = TrackFields {
                domain,
                summary: Some(summary),
                branch,
                dir: Some(full(&dir)?),
            };
            send(TaskChange::AddTrack { id, fields }, owner, "was added")
        }
        TrackCommand::Edit {
            id,
            summary,
            branch,
            dir,
            domain,
            owner,
        } => {
            let fields = TrackFields {
                domain,
                summary,
                branch,
                dir: dir.as_deref().map(full).transpose()?,
            };
            send(TaskChange::EditTrack { id, fields }, owner, HAS_THEM)
        }
        TrackCommand::Remove { id, owner } => remove(List::Tracks, id, owner),
    }
}

pub fn add(args: AddTaskArgs) -> Result<Exit, Failure> {
    let [order, done_when, note] = texts([Some(args.order), Some(args.done_when), args.note])?;
    let fields = TaskFields {
        track: args.track,
        domain: args.domain,
        branch: args.branch,
        agent: args.agent,
        summary: Some(args.summary),
        order,
        done_when,
        depends_on: Some(args.depends_on),
        touches: Some(args.touches),
        waits_for: Some(args.waits_for),
        note,
    };
    let id = args.id;
    send(TaskChange::AddTask { id, fields }, args.owner, "was added")
}

pub fn edit(args: EditTaskArgs) -> Result<Exit, Failure> {
    let [order, done_when, note] = texts([args.order, args.done_when, args.note])?;
    let fields = TaskFields {
        track: args.track,
        domain: args.domain,
        branch: args.branch,
        agent: args.agent,
        summary: args.summary,
        order,
        done_when,
        depends_on: list(args.depends_on, "--depends-on")?,
        touches: list(args.touches, "--touches")?,
        waits_for: list(args.waits_for, "--waits-for")?,
        note,
    };
    let id = args.id;
    send(TaskChange::EditTask { id, fields }, args.owner, HAS_THEM)
}

pub fn remove(list: List, id: String, owner: ChangedOwnerArgs) -> Result<Exit, Failure> {
    send(TaskChange::Remove { list, id }, owner, "was removed")
}

pub fn close(
    id: String,
    outcome: Outcome,
    successor: Option<String>,
    owner: ChangedOwnerArgs,
) -> Result<Exit, Failure> {
    if successor.is_some() && outcome != Outcome::Reshaped {
        let why = format!(
            "a task that closes as `{}` has no successor",
            outcome.name()
        );
        return Err(wrong_use(why).next("Give `--outcome reshaped` with `--successor`."));
    }
    let done = format!("is closed as `{}`", outcome.name());
    let change = TaskChange::Close {
        id,
        outcome,
        successor,
    };
    send(change, owner, &done)
}

const HAS_THEM: &str = "has the new values";

/// Ask for a change, and say what is done.
fn send(change: TaskChange, owner: ChangedOwnerArgs, done: &str) -> Result<Exit, Failure> {
    let (list, id) = change.entry();
    let done = format!("The {} `{id}` {done}.\n", list.one());
    let socket = client::socket_of_the_caller(NOT_CHANGED)?;
    let owner = owner.owner;
    let request = Request::ChangeTasks { owner, change };
    match client::call(&socket, &request, None, NOT_CHANGED)? {
        Reply::TasksChanged(gone) => {
            ui::tasks::warn_of(&gone);
            ui::text(&done)?;
            Ok(Exit::Done)
        }
        reply => Err(no_tasks(reply, NOT_CHANGED)),
    }
}

fn wrong_use(why: String) -> Failure {
    Failure::new(Exit::WrongUse, "program/wrong-use", NOT_CHANGED, why)
}

/// The options of a task that take a text of several lines, as an argument or from stdin.
const TEXTS: [&str; 3] = ["--order", "--done-when", "--note"];

/// The texts of these options. Stdin holds the text of one of them at most.
fn texts(mut given: [Option<String>; 3]) -> Result<[Option<String>; 3], Failure> {
    let both = TEXTS.iter().zip(&mut given);
    let mut from_stdin = both.filter(|(_, text)| text.as_deref() == Some("-"));
    let Some((option, text)) = from_stdin.next() else {
        return Ok(given);
    };
    if let Some((other, _)) = from_stdin.next() {
        let why = format!("`{option}` and `{other}` are both `-`, and stdin holds one text");
        return Err(wrong_use(why).next("Give one of the two as an argument."));
    }
    let read = messages::text_of("-".to_owned(), NOT_CHANGED)?;
    if read.is_empty() {
        return Err(wrong_use(format!("stdin holds no text for `{option}`")));
    }
    *text = Some(read);
    Ok(given)
}

/// The new list of an option, or `None` where nobody gave the option.
fn list<T>(given: Vec<Option<T>>, option: &str) -> Result<Option<Vec<T>>, Failure> {
    let count = given.len();
    let values: Vec<T> = given.into_iter().flatten().collect();
    match (count, values.len()) {
        (0, _) => Ok(None),
        (1, _) => Ok(Some(values)),
        (count, there) if count == there => Ok(Some(values)),
        _ => {
            let why = format!("`{option}` has an empty value beside another one");
            Err(wrong_use(why).next("Give the empty value alone, which leaves the list empty."))
        }
    }
}

/// The full path of a folder. One below `~` stays as it is, as in the file.
fn full(dir: &str) -> Result<String, Failure> {
    if dir == "~" {
        return Ok("~/".to_owned());
    }
    if dir.starts_with("~/") {
        return Ok(dir.to_owned());
    }
    let dir = Path::new(dir);
    let full = if dir.is_absolute() {
        dir.to_owned()
    } else {
        soldiers::current_folder(NOT_CHANGED)?.join(dir)
    };
    // A `.` in the middle names no other folder.
    let full = full.components().collect::<std::path::PathBuf>();
    soldiers::text_of(&full, NOT_CHANGED)
}
