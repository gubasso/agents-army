//! The changes of the status of each task. The program keeps them in a file of its
//! own beside the task file, so no edit of a person changes them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Outcome, Status};

/// The changes by the id of the task, each list from the oldest one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct History(BTreeMap<String, Vec<StatusChange>>);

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
        self.0.get(task).map_or(&[], Vec::as_slice)
    }

    /// Each task that was closed as `done` at some time.
    pub fn were_done(&self) -> BTreeSet<String> {
        let was_done = |changes: &[StatusChange]| {
            let mut changes = changes.iter();
            changes.any(|one| one.to == Status::Closed && one.outcome == Some(Outcome::Done))
        };
        let tasks = self.0.iter().filter(|(_, changes)| was_done(changes));
        tasks.map(|(task, _)| task.clone()).collect()
    }
}
