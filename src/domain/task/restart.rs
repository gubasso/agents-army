//! From when an entry `reboot` counts. The task file holds no moment, because a
//! person can write the entry there.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Entry, TaskFile};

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

impl Moments {
    /// The moments after a look at the file. An entry that was there before keeps its
    /// own one, and one that is gone loses it.
    #[must_use]
    pub fn after(&self, file: &TaskFile, now: &Added) -> Self {
        let waiting = file.tasks.iter();
        let waiting = waiting.filter(|task| task.waits_for.contains(&Entry::Reboot));
        let moments = waiting.map(|task| {
            let known = self.0.get(&task.id).unwrap_or(now);
            (task.id.clone(), known.clone())
        });
        Self(moments.collect())
    }
}
