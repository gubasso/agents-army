//! The agents that the service saw. Each one stays a known agent until its process
//! ends, whatever happens to its profile and to the service.

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::sessions::Sessions;
use crate::adapters::files;
use crate::adapters::folders::Folders;
use crate::adapters::processes::{Processes, id_of_the_boot};
use crate::domain::process::ProcessId;

/// The file of the state with these agents.
pub const FILE: &str = "agents.json";

/// The most bytes of the file that a command with no service reads.
const LARGEST: u64 = 1024 * 1024;

/// The names of the profiles that an agent had at the last look.
pub type Seen = BTreeMap<ProcessId, Vec<String>>;

/// The file. A process id tells one process only until the computer starts again.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Kept {
    boot: Option<String>,
    agents: Vec<(ProcessId, Vec<String>)>,
}

impl Kept {
    /// The agents that can still run.
    fn of_this_boot(self, boot: Option<&String>) -> Vec<(ProcessId, Vec<String>)> {
        if self.boot.as_ref() == boot {
            self.agents
        } else {
            Vec::new()
        }
    }
}

/// The agents that a service saw, for a command that asks none. A file that nobody can
/// read names none.
pub fn kept_in(folders: &Folders) -> Vec<ProcessId> {
    let text = files::read(&folders.state.join(FILE), LARGEST);
    let kept = text.ok().flatten();
    let kept = kept.and_then(|text| serde_json::from_slice::<Kept>(&text).ok());
    let agents = kept.unwrap_or_default();
    let agents = agents.of_this_boot(id_of_the_boot().as_ref()).into_iter();
    agents.map(|(id, _)| id).collect()
}

#[derive(Debug)]
pub struct SeenAgents {
    boot: Option<String>,
    all: RefCell<Seen>,
    /// Whether the file can be written. A damaged one stays as it is.
    is_kept: bool,
}

impl SeenAgents {
    pub fn load(sessions: &Sessions) -> Self {
        let (all, is_kept) = match sessions.read::<Kept>(FILE) {
            Ok(all) => (all.unwrap_or_default(), true),
            Err(error) => {
                tracing::error!("{error}");
                (Kept::default(), false)
            }
        };
        let boot = id_of_the_boot();
        let agents = all.of_this_boot(boot.as_ref());
        Self {
            boot,
            all: RefCell::new(agents.into_iter().collect()),
            is_kept,
        }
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
            assert_eq!(SeenAgents::load(&sessions).all().len(), count);
        }
    }
}
