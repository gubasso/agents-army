//! The conversations of each agent that the user started by hand. They stay after the end
//! of the agent and of the service, so no soldier takes one.

use std::cell::{Cell, RefCell};

use super::soldiers::Soldiers;
use crate::adapters::processes::id_of_the_boot;
use crate::domain::owner_by_hand::Owner;
use crate::domain::process::ProcessId;

/// The file of the state with these agents.
pub const FILE: &str = "conversations.json";

#[derive(Debug, Default)]
pub struct OwnersByHand {
    boot: Option<String>,
    all: RefCell<Vec<Owner>>,
    /// Whether nobody can read the file. It then stays as it is.
    is_damaged: bool,
    /// Whether the last write failed.
    is_behind: Cell<bool>,
}

impl OwnersByHand {
    pub fn load(soldiers: &Soldiers) -> Self {
        let (all, is_damaged) = match soldiers.read::<Vec<Owner>>(FILE) {
            Ok(all) => (all.unwrap_or_default(), false),
            Err(error) => {
                tracing::error!(
                    "a soldier can take a conversation of an agent that the user started by \
                     hand, because nobody knows these conversations: {error}"
                );
                (Vec::new(), true)
            }
        };
        Self {
            boot: id_of_the_boot(),
            all: RefCell::new(all),
            is_damaged,
            is_behind: Cell::new(false),
        }
    }

    /// Take the conversation of an event, as each of these profiles reads it.
    pub fn take(&self, soldiers: &Soldiers, process: ProcessId, named: Vec<(String, String)>) {
        if named.is_empty() {
            return;
        }
        let mut all = self.all.borrow_mut();
        let before = all.clone();
        let own = all.iter().position(|one| self.is_of(one, process));
        let own = own.unwrap_or_else(|| {
            all.push(Owner::new(self.boot.clone(), process));
            all.len() - 1
        });
        for (profile, id) in named {
            all[own].take(&profile, id);
        }
        if self.is_damaged || (*all == before && !self.is_behind.get()) {
            return;
        }
        let written = soldiers.write(FILE, &*all);
        self.is_behind.set(written.is_err());
        if let Err(error) = written {
            tracing::error!(
                "the conversation of an agent that the user started by hand was not kept: {error}"
            );
        }
    }

    /// The id of the present conversation of an agent, as this profile reads it.
    pub fn present(&self, process: ProcessId, profile: &str) -> Option<String> {
        let all = self.all.borrow();
        let own = all.iter().find(|one| self.is_of(one, process))?;
        own.present(profile).cloned()
    }

    /// Each agent that counts, with its process where that one can still run.
    pub fn each(&self, counts: impl Fn(&Owner) -> bool) -> Vec<(Option<ProcessId>, Owner)> {
        let all = self.all.borrow();
        let own = all.iter().filter(|one| counts(one));
        let own = own.map(|one| ((one.boot == self.boot).then_some(one.process), one.clone()));
        own.collect()
    }

    fn is_of(&self, one: &Owner, process: ProcessId) -> bool {
        one.boot == self.boot && one.process == process
    }
}
