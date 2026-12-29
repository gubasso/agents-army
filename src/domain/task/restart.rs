//! From when an entry `reboot` counts. The task file holds no moment, because a
//! person can write the entry there.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Entry, TaskFile, is_slug};

/// When the entry of a task was added, as the program saw it first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    /// The last change of the file before that look, in UTC.
    pub at: String,
    /// The id of the start of the host during that look.
    pub boot: String,
}

/// The moment of each entry, by the id of its task.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Moments(BTreeMap<String, Added>);

/// What one look at a file says about the entries `reboot`, also where the file has a
/// problem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// Whether a task has the entry, or `None` where nobody can tell.
    tasks: BTreeMap<String, Option<bool>>,
    /// Whether each task of the file is in `tasks`.
    has_each_task: bool,
}

impl Reading {
    /// `is_sure` says whether the reader took the whole `waits_for` of the task with this
    /// number, and `has_each_task` whether it took each task.
    pub fn of(file: &TaskFile, is_sure: impl Fn(usize) -> bool, has_each_task: bool) -> Self {
        let mut reading = Self {
            tasks: BTreeMap::new(),
            has_each_task,
        };
        for (number, task) in file.tasks.iter().enumerate() {
            if !is_slug(&task.id) {
                reading.has_each_task = false;
                continue;
            }
            let has_it = task.waits_for.contains(&Entry::Reboot);
            let has_it = (has_it || is_sure(number)).then_some(has_it);
            reading
                .tasks
                .entry(task.id.clone())
                // Nobody knows which one of two tasks an entry belongs to.
                .and_modify(|known| *known = None)
                .or_insert(has_it);
        }
        reading
    }
}

impl From<&TaskFile> for Reading {
    fn from(file: &TaskFile) -> Self {
        Self::of(file, |_| true, true)
    }
}

impl Moments {
    /// The moments after a look at the file. An entry that was there before keeps its
    /// own one, and one that is gone loses it.
    #[must_use]
    pub fn after(&self, reading: &Reading, now: &Added) -> Self {
        let mut moments = self.0.clone();
        moments.retain(|task, _| {
            let known = reading.tasks.get(task);
            known.map_or(!reading.has_each_task, |has_it| *has_it != Some(false))
        });
        for (task, has_it) in &reading.tasks {
            if *has_it == Some(true) {
                moments.entry(task.clone()).or_insert_with(|| now.clone());
            }
        }
        Self(moments)
    }
}
