//! What each agent that the user started by hand reported last. It stays after the end of
//! the service, as long as the process of the agent runs.

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::sessions::Sessions;
use crate::adapters::processes::id_of_the_boot;
use crate::domain::process::ProcessId;
use crate::domain::run::Run;

/// The file of the state with these agents.
pub const FILE: &str = "agents-by-hand.json";

/// The file. A process id tells one process only until the computer starts again.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Kept {
    boot: Option<String>,
    agents: Vec<(ProcessId, Run)>,
}

#[derive(Debug, Default)]
pub struct RunsByHand {
    boot: Option<String>,
    all: RefCell<BTreeMap<ProcessId, Run>>,
    /// Whether nobody can read the file. It then stays as it is.
    is_damaged: bool,
}

impl RunsByHand {
    /// The agents of the last service. Their events can be missing since then.
    pub fn load(sessions: &Sessions) -> Self {
        let (kept, is_damaged) = match sessions.read::<Kept>(FILE) {
            Ok(kept) => (kept.unwrap_or_default(), false),
            Err(error) => {
                tracing::error!("{error}");
                (Kept::default(), true)
            }
        };
        let boot = id_of_the_boot();
        let agents = if kept.boot == boot {
            kept.agents
        } else {
            Vec::new()
        };
        let old = agents.into_iter().map(|(id, mut run)| {
            run.is_old = true;
            (id, run)
        });
        Self {
            boot,
            all: RefCell::new(old.collect()),
            is_damaged,
        }
    }

    pub fn of(&self, id: ProcessId) -> Option<Run> {
        self.all.borrow().get(&id).copied()
    }

    pub fn keep(&self, sessions: &Sessions, id: ProcessId, run: Run) {
        if self.all.borrow_mut().insert(id, run) != Some(run) {
            self.write(sessions);
        }
    }

    /// Forget each agent that does not run any more.
    pub fn forget(&self, sessions: &Sessions, runs: impl Fn(ProcessId) -> bool) {
        let before = self.all.borrow().len();
        self.all.borrow_mut().retain(|id, _| runs(*id));
        if self.all.borrow().len() != before {
            self.write(sessions);
        }
    }

    fn write(&self, sessions: &Sessions) {
        if self.is_damaged {
            return;
        }
        let all = self.all.borrow();
        let kept = Kept {
            boot: self.boot.clone(),
            agents: all.iter().map(|(id, run)| (*id, *run)).collect(),
        };
        if let Err(error) = sessions.write(FILE, &kept) {
            tracing::error!(
                "the last event of an agent that the user started by hand was not kept: {error}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::*;
    use crate::adapters::state::State as Files;
    use crate::domain::session::State;

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn the_last_event_stays_after_the_end_of_the_service() {
        let folder = tempfile::tempdir().unwrap();
        let open = || {
            let state = Files::open(folder.path()).unwrap();
            Sessions::new(state, folder.path(), mpsc::channel(1).0)
        };
        let [busy, gone] = [7, 8].map(|pid| ProcessId { pid, started: 9 });
        let sessions = open();
        let runs = RunsByHand::load(&sessions);
        for id in [busy, gone] {
            runs.keep(&sessions, id, Run::in_the_state(State::Working));
        }
        runs.forget(&sessions, |id| id == busy);
        drop(sessions);

        let sessions = open();
        let runs = RunsByHand::load(&sessions);
        assert_eq!(runs.of(gone), None);
        let states = runs.of(busy).unwrap().states(false);
        assert_eq!(
            (states.shown, states.by_event),
            (State::Unknown, State::Working)
        );
        // A process id of another start of the computer tells nothing.
        let agents = vec![(busy, Run::in_the_state(State::Idle))];
        let boot = Some("earlier".to_owned());
        sessions.write(FILE, &Kept { boot, agents }).unwrap();
        assert_eq!(RunsByHand::load(&sessions).of(busy), None);
    }
}
