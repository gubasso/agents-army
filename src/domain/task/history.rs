//! The changes of the status of each task. The program keeps them in a file of its
//! own beside the task file, so no edit of a person changes them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Outcome, Status};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    /// By the id of the task, each list from the oldest one.
    changes: BTreeMap<String, Vec<StatusChange>>,
    /// Each task that a command found closed as `done`, where a person wrote that.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    done_by_hand: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusChange {
    /// The time in UTC.
    pub at: String,
    /// The name of the caller.
    pub by: String,
    pub from: Status,
    pub to: Status,
    /// How the task ended, where `to` is `closed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    /// The session that got the task, where `to` is `doing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

impl History {
    /// The changes of one task.
    pub fn of(&self, task: &str) -> &[StatusChange] {
        self.changes.get(task).map_or(&[], Vec::as_slice)
    }

    /// Add the last change of a task.
    pub fn add(&mut self, task: &str, change: StatusChange) {
        self.changes
            .entry(task.to_owned())
            .or_default()
            .push(change);
    }

    /// Drop the changes of a task, because its id belongs to no task or to a new one.
    pub fn forget(&mut self, task: &str) {
        self.changes.remove(task);
        self.done_by_hand.remove(task);
    }

    /// Each task that was closed as `done` at some time.
    pub fn were_done(&self) -> BTreeSet<String> {
        let was_done = |changes: &[StatusChange]| {
            let mut changes = changes.iter();
            changes.any(|one| one.to == Status::Closed && one.outcome == Some(Outcome::Done))
        };
        let tasks = self.changes.iter().filter(|(_, changes)| was_done(changes));
        let tasks = tasks.map(|(task, _)| task);
        tasks.chain(&self.done_by_hand).cloned().collect()
    }

    /// Keep that these tasks are closed as `done` now. A person can open them again.
    pub fn note_done<'a>(&mut self, tasks: impl Iterator<Item = &'a str>) {
        let known = self.were_done();
        let new = tasks.filter(|task| !known.contains(*task));
        self.done_by_hand.extend(new.map(ToOwned::to_owned));
    }
}
