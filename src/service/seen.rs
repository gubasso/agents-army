//! The agents that the service saw. Each one stays a known agent until its process
//! ends, whatever happens to its profile and to the service.

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::sessions::Sessions;
use crate::adapters::processes::{Processes, id_of_the_boot};
use crate::adapters::state::StateError;
use crate::domain::process::ProcessId;

/// The file of the state with these agents.
const FILE: &str = "agents.json";

/// The names of the profiles that an agent had at the last look.
pub type Seen = BTreeMap<ProcessId, Vec<String>>;

/// The file. A process id tells one process only until the computer starts again.
#[derive(Debug, Default, Deserialize, Serialize)]
struct Kept {
    boot: Option<String>,
    agents: Vec<(ProcessId, Vec<String>)>,
}

#[derive(Debug)]
pub struct SeenAgents {
    boot: Option<String>,
    all: RefCell<Seen>,
    /// Whether the file can be written. A damaged one stays as it is.
    is_kept: bool,
}

impl SeenAgents {
    pub fn load(sessions: &Sessions) -> Result<Self, StateError> {
        let (all, is_kept) = match sessions.read::<Kept>(FILE) {
            Ok(all) => (all.unwrap_or_default(), true),
            Err(StateError::Damaged(file, error)) => {
                tracing::error!("`{}` is damaged: {error}", file.display());
                (Kept::default(), false)
            }
            Err(error) => return Err(error),
        };
        let boot = id_of_the_boot();
        let mut agents = all.agents;
        if all.boot != boot {
            agents.clear();
        }
        Ok(Self {
            boot,
            all: RefCell::new(agents.into_iter().collect()),
            is_kept,
        })
    }

    pub fn all(&self) -> Seen {
        self.all.borrow().clone()
    }

    /// Add the agents of a look, and forget each one whose process ended.
    pub fn take(&self, sessions: &Sessions, processes: &Processes, now: Seen) {
        let mut all = self.all.borrow_mut();
        let before = all.clone();
        all.extend(now);
        all.retain(|id, _| processes.get(id.pid).is_some_and(|one| one.id() == *id));
        if *all == before || !self.is_kept {
            return;
        }
        let kept = Kept {
            boot: self.boot.clone(),
            agents: all.iter().map(|(id, own)| (*id, own.clone())).collect(),
        };
        if let Err(error) = sessions.write(FILE, &kept) {
            tracing::error!("the running agents were not kept: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::*;
    use crate::adapters::state::State;

    // VERIFIES chain:caller-is-session-or-user
    #[test]
    fn only_an_agent_of_this_boot_stays_known() {
        let folder = tempfile::tempdir().unwrap();
        let state = State::open(folder.path()).unwrap();
        let sessions = Sessions::new(state, folder.path(), mpsc::channel(1).0);
        let id = ProcessId { pid: 7, started: 9 };
        for (boot, count) in [(id_of_the_boot(), 1), (Some("earlier".to_owned()), 0)] {
            let agents = vec![(id, vec!["robin".to_owned()])];
            sessions.write(FILE, &Kept { boot, agents }).unwrap();
            assert_eq!(SeenAgents::load(&sessions).unwrap().all().len(), count);
        }
    }
}
