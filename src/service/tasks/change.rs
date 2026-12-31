//! The change of a task file. The file is replaced in one step, and only after the
//! program read its own result.

use std::collections::BTreeMap;

use super::news::{self, owed};
use super::owner::{self, Access};
use super::{Files, HISTORY, LIMIT, LIMIT_OF_THE_ENTRIES, Saved, TASKS};
use crate::adapters::clock;
use crate::adapters::state::{Change, StateError};
use crate::config::{nearest, place};
use crate::domain::party::{Party, PartyId};
use crate::domain::question::WaitingTask;
use crate::domain::soldier::SoldierId;
use crate::domain::task::change::{Changed, NoChange, TaskChange, TaskFields};
use crate::domain::task::history::{History, StatusChange};
use crate::domain::task::problem::List;
use crate::domain::task::read::read;
use crate::domain::task::restart::Reading;
use crate::domain::task::write::{NoText, Written, write};
use crate::domain::task::{Entry, Status, Task, TaskFile};
use crate::protocol::{Answer, Exit, Failure, FileProblem, Reply};
use crate::service::messages::caller_of;
use crate::service::people::People;
use crate::service::records;
use crate::service::soldiers::failed;
use crate::service::{Caller, Service};

const NOT_CHANGED: &str = "The task file was not changed.";

/// How often a change begins, where a person saves the file at the same moment.
const TRIES: usize = 5;

/// Why a file cannot get a change.
pub enum NotDrawn {
    /// The file or the change of it has them.
    Problems(Vec<FileProblem>),
    Refused(Box<Failure>),
}

impl From<Box<Failure>> for NotDrawn {
    fn from(failure: Box<Failure>) -> Self {
        Self::Refused(failure)
    }
}

impl From<Failure> for NotDrawn {
    fn from(failure: Failure) -> Self {
        Self::Refused(Box::new(failure))
    }
}

/// The changes of the state that bring a change into a task file. None are there where
/// the file holds the wanted values already.
#[derive(Debug, Default)]
pub struct Drawn {
    pub changes: Vec<Change>,
    /// The comments that go, with their lines before the change.
    pub gone: Vec<FileProblem>,
}

/// Change the file of the caller, or for the user the one of the soldier that they
/// name.
pub fn change(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    owner: Option<&str>,
    wanted: &TaskChange,
) -> Answer {
    let not_kept = |error| failed(NOT_CHANGED, &error);
    let people = People::look(service).map_err(not_kept)?;
    let caller = caller_of(service, &people, caller, pid, NOT_CHANGED)?;
    let owner = owner::find(
        service,
        &people,
        &caller,
        (owner, Access::Change),
        NOT_CHANGED,
    )?;
    let turn = || {
        let Drawn { mut changes, gone } =
            draw_up(service, &owner.id, |_| wanted.clone(), Writer::of(&caller))?;
        if changes.is_empty() {
            return Ok(Ok(gone));
        }
        // An earlier question belongs to an earlier task with this id.
        let settled = wanted
            .starts_or_ends()
            .map(|task| owed(service, &owner.id, task));
        let settled = news::settled(settled.unwrap_or_default());
        for question in &settled {
            let change = service.questions.change(question.number, question);
            changes.extend(change.map_err(not_kept)?);
        }
        let done = service.soldiers.commit(&changes);
        if done.is_ok() {
            for question in settled {
                service.questions.set(question.number, question);
            }
            super::tell_the_owners(service);
        }
        Ok(done.map(|()| gone))
    };
    match with_the_last_text(NOT_CHANGED, turn) {
        Ok(gone) => Ok(Reply::TasksChanged(gone)),
        Err(NotDrawn::Problems(problems)) => Ok(Reply::TaskProblems(problems)),
        Err(NotDrawn::Refused(failure)) => Err(*failure),
    }
}

/// Draw a change up and make it. Where somebody saved the file after the program read
/// it, the turn begins again with the new text.
pub fn with_the_last_text<T>(
    what: &str,
    mut turn: impl FnMut() -> Result<Result<T, StateError>, NotDrawn>,
) -> Result<T, NotDrawn> {
    let mut tries = 1;
    loop {
        match turn()? {
            Ok(done) => return Ok(done),
            Err(StateError::Changed(_)) if tries < TRIES => tries += 1,
            Err(StateError::Changed(file)) => {
                let file = file.display();
                let why = format!("`{file}` changed {TRIES} times while the program worked on it");
                let failure = Failure::new(Exit::Failed, "tasks/changed", what, why);
                let next = "Wait until nobody else saves the file, and run the command again.";
                return Err(failure.next(next).into());
            }
            Err(error) => return Err(failed(what, &error).into()),
        }
    }
}

/// Let a task wait for a new question of this asker. The caller commits the changes
/// together with the question.
pub fn wait_for(
    service: &Service,
    people: &People,
    asker: &Party,
    task: &str,
    number: u64,
) -> Result<(WaitingTask, Drawn), NotDrawn> {
    let owner = owner::of_a_named_task(service, people, asker, task)?;
    let entry = Entry::Decision(format!("d{number}"));
    let wanted = |file: &TaskFile| {
        let mut entries = file
            .task(task)
            .map_or_default(|task| task.waits_for.clone());
        if !entries.contains(&entry) {
            entries.push(entry.clone());
        }
        TaskChange::EditTask {
            id: task.to_owned(),
            fields: TaskFields {
                waits_for: Some(entries),
                ..TaskFields::default()
            },
        }
    };
    let writer = Writer {
        is_question: true,
        owner: (asker.id != PartyId::Soldier(owner.id.clone())).then(|| owner.name.as_str()),
        ..Writer::of(asker)
    };
    let drawn = draw_up(service, &owner.id, wanted, writer)?;
    let waiting = WaitingTask {
        owner: owner.id.clone(),
        id: task.to_owned(),
        is_owed: true,
    };
    Ok((waiting, drawn))
}

/// Who changes a file, and for what.
#[derive(Clone, Copy)]
struct Writer<'a> {
    name: &'a str,
    /// Whether a question makes the task wait. The user can always answer one.
    is_question: bool,
    /// The owner, where the writer is a soldier that cannot change the file itself.
    owner: Option<&'a str>,
}

impl<'a> Writer<'a> {
    fn of(party: &'a Party) -> Self {
        Self {
            name: &party.name,
            is_question: false,
            owner: None,
        }
    }
}

/// Bring a change into the file of an owner.
fn draw_up(
    service: &Service,
    owner: &SoldierId,
    wanted: impl FnOnce(&TaskFile) -> TaskChange,
    writer: Writer<'_>,
) -> Result<Drawn, NotDrawn> {
    let not_kept = |error| failed(NOT_CHANGED, &error);
    let files = Files::of(service, owner);
    let loaded = files.look();
    let (saved, problems) = match loaded.file {
        Ok(right) => (right.saved, Vec::new()),
        Err(faulty) => match faulty.saved {
            Some(saved) => (*saved, faulty.problems),
            // A new text would lose what the program cannot read.
            None => return Err(NotDrawn::Problems(faulty.problems)),
        },
    };
    if let Some(directive) = loaded.directives.first() {
        let place = place(&directive.file, directive.line);
        let why = format!("{place}: the line starts with `%`, and no command changes such a file");
        let failure = Failure::new(Exit::Failed, "tasks/not-written", NOT_CHANGED, why);
        return Err(failure
            .next("Take the line out, or change the file in an editor.")
            .into());
    }
    let old = &saved.file;
    let wanted = &wanted(old);
    let now = clock::now();
    let new = match wanted.apply(old, &now) {
        Ok(new) => new,
        Err(NoChange::Repeated(_)) => return Err(NotDrawn::Problems(problems)),
        Err(error) => return Err(refused(&error, wanted, old).into()),
    };
    let (history, history_change) = match loaded.history {
        Ok(history) => {
            let new = after(
                &history,
                wanted.starts_or_ends(),
                (old, &new),
                writer.name,
                &now,
            );
            let change = (new != history).then(|| records::write(files.folder.join(HISTORY), &new));
            (Ok(new), change.transpose().map_err(not_kept)?)
        }
        Err(damaged) if new.status.is_some() => return Err(needs_the_history(&damaged).into()),
        Err(damaged) => (Err(damaged), None),
    };
    let written = checked_text(&files, &saved, &new.file, history.as_ref(), &problems)?;
    if new.file == *old {
        return Ok(Drawn::default());
    }
    let adds = new.status.is_none() && !writer.is_question;
    must_fit(&saved, &written.text, adds, writer.owner)?;
    let (old, new_text) = (saved.text, written.text);
    // This one comes first, so the least time is between its look and its move.
    let mut changes = vec![Change::Replace {
        place: files.folder.join(TASKS),
        old,
        new: new_text,
    }];
    changes.extend(history_change);
    changes.extend(files.moments_after(&Reading::from(&new.file), &now));
    let gone = written.gone.into_iter();
    let gone = gone.map(|one| files.line(one.line, &format!("the comment `{}` is gone", one.text)));
    Ok(Drawn {
        changes,
        gone: gone.collect(),
    })
}

/// The history after a change.
fn after(
    history: &History,
    starts_or_ends: Option<&str>,
    (old, new): (&TaskFile, &Changed),
    by: &str,
    now: &str,
) -> History {
    let mut history = history.clone();
    if let Some(task) = starts_or_ends {
        history.forget(task);
    }
    // A command can change more tasks than the one that it names.
    let left: BTreeMap<&str, &Task> = new.file.tasks.iter().map(|one| (&*one.id, one)).collect();
    let done = old.tasks.iter().filter(|one| one.is_done());
    let changed = done.filter(|one| left.get(&*one.id).is_some_and(|left| left != one));
    history.note_done(changed.map(|one| &*one.id));
    if let Some(new) = &new.status {
        let change = StatusChange {
            at: now.to_owned(),
            by: by.to_owned(),
            from: new.from,
            to: new.to,
            outcome: new.outcome,
            soldier: None,
            reason: None,
        };
        history.add(&new.task, change);
    }
    history
}

/// The text of the new file, after each check of it. The error holds the problems of
/// the old file, where the change leaves one of them there.
fn checked_text(
    files: &Files<'_>,
    saved: &Saved,
    file: &TaskFile,
    history: Result<&History, &FileProblem>,
    old_problems: &[FileProblem],
) -> Result<Written, NotDrawn> {
    let wrong_text = |line: Option<usize>, why: &str| {
        let why = format!("{}: {why}", place(&files.full(TASKS), line));
        Failure::new(Exit::Failed, "tasks/not-written", NOT_CHANGED, why)
            .next("Change the file in an editor.")
    };
    let through_an_anchor = |line: usize| {
        let why = "another entry takes a value from this anchor, and the change alters it too";
        wrong_text(Some(line), why)
    };
    let written = write(saved.text.as_deref(), &saved.file, file).map_err(|error| match error {
        NoText::Form(why) => wrong_text(None, &why),
        NoText::Anchor(line) => through_an_anchor(line),
    })?;
    let were_done = history.ok().map(History::were_done);
    let checked = match read(written.text.as_bytes(), were_done.as_ref()) {
        Ok(checked) => checked,
        Err(wrong) => {
            if wrong.file.as_ref() != Some(file)
                && let Some(line) = written.altered_anchor()
            {
                return Err(through_an_anchor(line).into());
            }
            let is_old = |text: &String| old_problems.iter().any(|old| old.text == *text);
            let texts = wrong.problems.into_iter().map(|one| one.text);
            let texts: Vec<String> = texts.collect();
            if texts.iter().any(is_old) {
                return Err(NotDrawn::Problems(old_problems.to_vec()));
            }
            let why = format!("the change is not allowed: {}", texts.join(", and "));
            let failure = Failure::new(Exit::Failed, "tasks/check", NOT_CHANGED, why);
            let next = "Correct the values, and run the command again.";
            return Err(failure.next(next).into());
        }
    };
    if checked.file != *file {
        if let Some(line) = written.altered_anchor() {
            return Err(through_an_anchor(line).into());
        }
        let why = "the new text of the file does not hold the same values";
        return Err(wrong_text(None, why).into());
    }
    match history {
        Err(damaged) if checked.needs_the_history => Err(needs_the_history(damaged).into()),
        _ => Ok(written),
    }
}

/// Refuse a text that is too large. `adds` says that the change is one of an entry, and
/// not of a status.
fn must_fit(old: &Saved, text: &str, adds: bool, owner: Option<&str>) -> Result<(), Box<Failure>> {
    let size = |text: &str| u64::try_from(text.len()).unwrap_or(u64::MAX);
    let is_larger = size(text) > old.text.as_deref().map_or(0, size);
    let limit = if adds && is_larger {
        LIMIT_OF_THE_ENTRIES
    } else {
        LIMIT
    };
    let size = size(text);
    if size <= limit {
        return Ok(());
    }
    let why = format!("the task file would have {size} bytes, and the limit is {limit} bytes");
    let failure = Failure::new(Exit::Failed, "tasks/too-large", NOT_CHANGED, why);
    Err(Box::new(failure.next(owner.map_or_else(
        || {
            "Take out a closed task that no other task depends on, with `agents-army task reopen` \
             and then `agents-army task remove`. `agents-army task edit --depends-on` first takes a \
             closed dependency out of another task."
                .to_owned()
        },
        |owner| format!("Ask `{owner}`, which owns the file, to make it smaller."),
    ))))
}

fn needs_the_history(damaged: &FileProblem) -> Failure {
    let place = place(&damaged.file, damaged.line);
    let why = format!("{place}: {}, and the change needs it", damaged.text);
    Failure::new(Exit::Failed, "tasks/history", NOT_CHANGED, why)
        .next("Put the file back from a backup, or move it away.")
}

fn refused(error: &NoChange, wanted: &TaskChange, file: &TaskFile) -> Failure {
    let (code, next) = match error {
        NoChange::Unknown { list, id } => ("tasks/unknown", Some(known(file, *list, id))),
        NoChange::InUse { list, .. } => {
            let next = match list {
                List::Domains => "Give each of them another domain first.",
                List::Tracks => "Close each of these tasks, or give it another track.",
                List::Tasks => "Change these tasks first.",
            };
            ("tasks/in-use", Some(next.to_owned()))
        }
        NoChange::Closing { status, .. } if *status == Status::Todo => {
            let (_, id) = wanted.entry();
            let next =
                format!("Run `agents-army task close {id} --outcome cut`, if nobody does it.");
            ("tasks/status", Some(next))
        }
        NoChange::Closing { .. } | NoChange::Removal { .. } => ("tasks/status", None),
        NoChange::OwnSuccessor(_) => {
            let next = "Name the task that replaces it.";
            ("tasks/successor", Some(next.to_owned()))
        }
        NoChange::Repeated(_) => ("tasks/problem", None),
    };
    let failure = Failure::new(Exit::Failed, code, NOT_CHANGED, error.to_string());
    match next {
        Some(next) => failure.next(next),
        None => failure,
    }
}

/// The next step after an id that no entry has.
fn known(file: &TaskFile, list: List, id: &str) -> String {
    let known: Vec<String> = match list {
        List::Domains => file.domains.iter().map(|one| one.id.clone()).collect(),
        List::Tracks => file.tracks.iter().map(|one| one.id.clone()).collect(),
        List::Tasks => file.tasks.iter().map(|one| one.id.clone()).collect(),
    };
    let one = list.one();
    nearest(&known, id).map_or_else(
        || format!("Add it with `agents-army {one} add`, or name another {one}."),
        |near| format!("Use `{near}`, if you mean that {one}."),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_change_begins_again_only_a_few_times() {
        let run = |saves: usize| {
            let mut turns = 0;
            let done = with_the_last_text(NOT_CHANGED, || {
                turns += 1;
                Ok(if turns > saves {
                    Ok(turns)
                } else {
                    Err(StateError::Changed(PathBuf::from("/a/tasks.yaml")))
                })
            });
            (turns, done)
        };
        assert!(matches!(run(0), (1, Ok(1))));
        assert!(matches!(run(TRIES - 1), (TRIES, Ok(TRIES))));
        let (turns, Err(NotDrawn::Refused(failure))) = run(TRIES) else {
            panic!("the change was made");
        };
        assert_eq!(turns, TRIES);
        assert!(
            failure.why.contains("`/a/tasks.yaml` changed"),
            "{}",
            failure.why
        );
        assert_eq!(failure.what, NOT_CHANGED);
    }
}
