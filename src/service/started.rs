//! The success of a start. This is the one place that knows its sign.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::task::spawn_local;
use tokio::time::{Instant, sleep, timeout};

use super::Service;
use super::open::give_up;
use crate::adapters::processes;
use crate::adapters::state::StateError;
use crate::domain::run::Phase;
use crate::domain::soldier::{Soldier, SoldierId};

/// How long an opening waits for the agent of its tab after the tab opened.
const LIMIT: Duration = Duration::from_secs(60);

/// The pause between two looks of an opening.
const AGAIN: Duration = Duration::from_millis(50);

/// How often the service looks at each other start.
const LOOK: Duration = Duration::from_millis(500);

/// Mark the success of a start: the agent runs. The process that the program started runs
/// this program until it becomes the agent, and an event comes only from an agent.
pub fn mark(soldier: &mut Soldier) {
    let runs = soldier.run.has_events || agent_runs(soldier);
    if runs && soldier.run.phase == Phase::Starts {
        soldier.run.phase = Phase::Runs;
    }
}

/// Whether the command of the agent took the place of this program.
pub fn agent_runs(soldier: &Soldier) -> bool {
    soldier.first.is_some_and(processes::runs_another_program)
}

/// Whether the start of a soldier is still open.
fn is_open(soldier: &Soldier) -> bool {
    soldier.run.phase == Phase::Starts && !soldier.is_given_up
}

fn look(service: &Service, id: &SoldierId) {
    if let Err(failure) = service.soldiers.change(id, mark) {
        tracing::error!("{}", failure.why);
    }
}

/// Wait until the start of a new soldier succeeded, or until its process ended.
pub async fn wait(service: &Service, id: &SoldierId) {
    let is_over = || {
        look(service, id);
        let now = service.soldiers.one(id).ok().flatten();
        now.is_none_or(|now| {
            let has_ended = now.first.is_some_and(|first| !processes::runs(first));
            !is_open(&now) || has_ended
        })
    };
    let until = async {
        while !is_over() {
            sleep(AGAIN).await;
        }
    };
    let _ = timeout(LIMIT, until).await;
}

/// Every soldier as it is now, with a look at each start that is still open.
pub fn soldiers(service: &Service) -> Result<Vec<Soldier>, StateError> {
    let all = service.soldiers.all()?;
    let open: Vec<&Soldier> = all.iter().filter(|soldier| is_open(soldier)).collect();
    if open.is_empty() {
        return Ok(all);
    }
    for soldier in open {
        look(service, &soldier.id);
    }
    service.soldiers.all()
}

/// Find the success of each other start, such as one in the terminal of the user.
pub async fn watch(service: Rc<Service>) {
    loop {
        sleep(LOOK).await;
        // The next command of a caller tells an error of the state.
        let _ = soldiers(&service);
    }
}

/// The openings that an earlier service left open. A running service judges its own ones.
pub struct Interrupted(BTreeSet<SoldierId>);

// SATISFIES soldiers:start-is-confirmed
impl Interrupted {
    /// Find each one at the start of the service, and wait for its agent.
    pub fn go_on(service: &Rc<Service>) -> Self {
        let all = service.soldiers.all().unwrap_or_default();
        let open = all.iter().filter(|soldier| is_open(soldier));
        let ids: BTreeSet<SoldierId> = open.map(|soldier| soldier.id.clone()).collect();
        for id in &ids {
            spawn_local(end_the_late(service.clone(), id.clone()));
        }
        Self(ids)
    }

    /// Mark a soldier whose agent, or whose command before it, is gone. Such an opening
    /// failed, so the soldier leaves the list.
    pub fn end(&self, soldier: &mut Soldier) {
        soldier.wait = None;
        soldier.stray = None;
        if is_open(soldier) && self.0.contains(&soldier.id) {
            soldier.is_given_up = true;
        } else {
            soldier.run.end();
        }
    }
}

/// Give up an opening where no agent runs at its limit.
async fn end_the_late(service: Rc<Service>, id: SoldierId) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    // The tab opened right after its soldier got the id.
    let since = Duration::from_millis(id.time());
    let age = now.unwrap_or_default().saturating_sub(since);
    let still_open = || {
        look(&service, &id);
        let now = service.soldiers.one(&id).ok().flatten();
        now.filter(is_open)
    };
    if let Some(soldier) = at_the_limit(age, still_open).await {
        give_up(&service, &soldier).await;
    }
}

/// What is still open at the limit of an opening of this age, or `None` where its agent
/// ran before that. The limit ends no opening whose agent runs.
async fn at_the_limit<T>(age: Duration, still_open: impl Fn() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        let open = still_open()?;
        if start.elapsed() + age >= LIMIT {
            return Some(open);
        }
        sleep(LOOK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES soldiers:start-is-confirmed
    #[tokio::test(start_paused = true)]
    async fn an_interrupted_opening_fails_only_with_no_agent_at_its_limit() {
        let seconds = Duration::from_secs;
        for (age, left) in [(0, 60), (20, 40), (60, 0), (900, 0)] {
            let start = Instant::now();
            let open = at_the_limit(seconds(age), || Some(())).await;
            assert_eq!((open, start.elapsed()), (Some(()), seconds(left)));
        }
        // The agent runs before the limit, or it runs already at the start of the service.
        for (age, runs_after) in [(20, 30), (900, 0)] {
            let start = Instant::now();
            let still_open = || (start.elapsed() < seconds(runs_after)).then_some(());
            let open = at_the_limit(seconds(age), still_open).await;
            assert_eq!((open, start.elapsed()), (None, seconds(runs_after)));
        }
    }
}
