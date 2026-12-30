//! The conversations of an agent that the user started by hand, also after its end.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::process::ProcessId;

/// Such an agent with each conversation that its events gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    /// The boot of the computer, because a process id tells one agent only until the next.
    pub boot: Option<String>,
    pub process: ProcessId,
    /// The ids as each agent profile reads them. The last one is the present one.
    conversations: BTreeMap<String, Vec<String>>,
}

impl Owner {
    pub const fn new(boot: Option<String>, process: ProcessId) -> Self {
        Self {
            boot,
            process,
            conversations: BTreeMap::new(),
        }
    }

    /// Take the conversation of an event, as this profile reads it.
    pub fn take(&mut self, profile: &str, id: String) {
        let all = self.conversations.entry(profile.to_owned()).or_default();
        all.retain(|one| *one != id);
        all.push(id);
    }

    /// The present conversation, as this profile reads it.
    pub fn present(&self, profile: &str) -> Option<&String> {
        self.conversations.get(profile)?.last()
    }

    pub fn is_in(&self, conversation: &str) -> bool {
        let mut last = self.conversations.values().filter_map(|all| all.last());
        last.any(|one| one == conversation)
    }

    pub fn had(&self, conversation: &str) -> bool {
        let mut all = self.conversations.values().flatten();
        all.any(|one| one == conversation)
    }
}
