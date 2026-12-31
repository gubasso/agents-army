//! The end of an opening that failed after its tab opened.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Error;
use std::rc::Rc;
use std::time::Duration;

use tokio::time::{Instant, sleep};

use super::forget;
use crate::adapters::processes::{self, Process, Processes};
use crate::domain::process::ProcessId;
use crate::domain::soldier::{Soldier, SoldierId};
use crate::service::Service;
use crate::service::by_hand::{OwnAgents, Profiles};

/// How often the service looks whether the process ended.
const LOOK: Duration = Duration::from_millis(100);

/// How long a process has for an end of its own.
const TO_END: Duration = Duration::from_secs(5);

/// How long the caller waits until the soldier left the list.
const OF_THE_CALLER: Duration = Duration::from_secs(3);

/// The processes of a soldier that was given up.
struct Ending {
    /// When this service saw the soldier for the first time.
    since: Instant,
    /// Each one that the service saw. One that stands apart after the end of its parent
    /// stays known.
    own: BTreeSet<ProcessId>,
    /// Whether the last look found none.
    are_gone: bool,
    /// Each one that refused a signal. The log names it one time.
    refused: BTreeSet<ProcessId>,
}

impl Ending {
    fn start() -> Self {
        Self {
            since: Instant::now(),
            own: BTreeSet::new(),
            are_gone: false,
            refused: BTreeSet::new(),
        }
    }

    /// Ask each outermost process of the soldier to end. The result tells whether all
    /// are gone.
    fn go_on(&mut self, service: &Service, soldier: &Soldier) -> bool {
        let processes = Processes::look();
        let socket = service.soldiers.socket_of(soldier);
        // After a restart of the service, an agent can stand apart too.
        let agents = Profiles::load(service).agents_of(&processes, &socket);
        let how = if self.since.elapsed() < TO_END {
            processes::end
        } else {
            processes::kill
        };
        for line in self.end(&processes, &agents, soldier.first, how) {
            tracing::warn!("`{}`: {line}", soldier.name);
        }
        self.is_over(soldier.first.is_none(), agents.has_a_gap)
    }

    /// Add what this look shows, and ask each outermost process to end. The result holds a
    /// line for each one that refuses it for the first time.
    fn end(
        &mut self,
        processes: &Processes,
        agents: &OwnAgents,
        first: Option<ProcessId>,
        how: impl Fn(ProcessId) -> Result<(), Error>,
    ) -> Vec<String> {
        self.own.extend(first);
        self.own.extend(&agents.all);
        let found = |id: &ProcessId| processes.get(id.pid).filter(|one| one.id() == *id);
        self.own.retain(|id| processes.has(*id));
        let below = self.own.iter().filter_map(found);
        let below = below.flat_map(|one| processes.below(one.pid));
        let below: Vec<ProcessId> = below.map(Process::id).collect();
        self.own.extend(below);
        let is_outermost = |id: &&ProcessId| {
            let parent = found(id).and_then(|one| processes.get(one.parent));
            parent.is_none_or(|parent| !self.own.contains(&parent.id()))
        };
        let mut lines = Vec::new();
        for id in self.own.iter().filter(is_outermost) {
            if let Err(error) = how(*id) {
                lines.extend(refusal(&mut self.refused, *id, &error));
            }
        }
        lines
    }

    /// Whether nothing of the soldier runs any more. A process can start another one and
    /// end during a look, so one empty look is not enough after a start.
    fn is_over(&mut self, never_started: bool, has_a_gap: bool) -> bool {
        let is_empty = self.own.is_empty() && !has_a_gap;
        let were_gone = std::mem::replace(&mut self.are_gone, is_empty);
        self.are_gone && (were_gone || never_started)
    }
}

/// The line about a process that got no signal. Each later refusal of it has none.
fn refusal(told: &mut BTreeSet<ProcessId>, id: ProcessId, error: &Error) -> Option<String> {
    let line = || {
        let pid = id.pid;
        format!("the process {pid} possibly runs on, because no signal reached it: {error}")
    };
    told.insert(id).then(line)
}

/// Give a soldier up. It stays in the list until its process is gone, so that
/// nobody takes its name or its work before.
pub async fn give_up(service: &Service, soldier: &Soldier) {
    let kept = service.soldiers.change(&soldier.id, |soldier| {
        soldier.is_given_up = true;
        soldier.wait = None;
    });
    if let Err(failure) = kept {
        tracing::error!("{}", failure.why);
        let now = service.soldiers.one(&soldier.id).ok().flatten();
        Ending::start().go_on(service, now.as_ref().unwrap_or(soldier));
        forget(service, soldier);
        return;
    }
    let limit = Instant::now() + OF_THE_CALLER;
    let is_there = || matches!(service.soldiers.one(&soldier.id), Ok(Some(_)));
    while is_there() && Instant::now() < limit {
        sleep(LOOK).await;
    }
}

/// End the processes of each soldier that was given up, also after a restart of the
/// service.
pub async fn watch(service: Rc<Service>) {
    let mut changes = service.soldiers.changes();
    let mut endings: BTreeMap<SoldierId, Ending> = BTreeMap::new();
    loop {
        let all = service.soldiers.all().unwrap_or_default();
        let given_up: Vec<Soldier> = all.into_iter().filter(|one| one.is_given_up).collect();
        endings.retain(|id, _| given_up.iter().any(|one| one.id == *id));
        for soldier in &given_up {
            let ending = endings.entry(soldier.id.clone());
            // A tab that starts later finds that its opening is over.
            if ending
                .or_insert_with(Ending::start)
                .go_on(&service, soldier)
            {
                forget(&service, soldier);
            }
        }
        if given_up.is_empty() {
            // The service ends together with the last sender.
            let _ = changes.changed().await;
        } else {
            sleep(LOOK).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_refused_signal_has_one_line() {
        let mut told = BTreeSet::new();
        let mut line = |pid| {
            let id = ProcessId { pid, started: 7 };
            refusal(&mut told, id, &Error::from_raw_os_error(1))
        };
        let first = line(12).unwrap();
        assert!(
            first.contains("12") && first.contains("Operation not permitted"),
            "{first}"
        );
        assert!(!first.contains("ended"), "{first}");
        assert_eq!(line(12), None);
        assert!(line(13).is_some());
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_failed_look_ends_no_opening() {
        let id = ProcessId {
            pid: 12,
            started: 7,
        };
        let process = Process {
            pid: 12,
            parent: 0,
            started: 7,
            command: Vec::new(),
        };
        let there = || Processes::of([process.clone()]);
        let agents = |has_a_gap| OwnAgents {
            all: Vec::new(),
            has_a_gap,
        };
        let refuses = |_| Err(Error::from_raw_os_error(1));
        let mut ending = Ending::start();
        let lines = ending.end(&there(), &agents(false), Some(id), refuses);
        assert_eq!(lines.len(), 1, "{lines:?}");
        for _ in 0..3 {
            // Nobody can look at the process, and it still refuses the signal.
            let lines = ending.end(&there().with_a_gap(12), &agents(true), Some(id), refuses);
            assert_eq!(lines, [] as [String; 0]);
            assert!(!ending.is_over(false, true));
        }
        // An agent that stands apart can be the gap.
        let mut ending = Ending::start();
        for _ in 0..3 {
            assert!(!ending.is_over(false, true));
        }
        assert!(!ending.is_over(false, false));
        assert!(ending.is_over(false, false));
        assert!(Ending::start().is_over(true, false));
    }
}
