//! The success of a start. This is the one place that knows its sign.

use std::rc::Rc;
use std::time::Duration;

use tokio::time::{sleep, timeout};

use super::Service;
use crate::adapters::processes;
use crate::adapters::state::StateError;
use crate::domain::run::Phase;
use crate::domain::session::{Session, SessionId};

/// How long an opening waits for the agent of its tab.
const LIMIT: Duration = Duration::from_secs(60);

/// The pause between two looks of an opening.
const AGAIN: Duration = Duration::from_millis(50);

/// How often the service looks at each other start.
const LOOK: Duration = Duration::from_millis(500);

/// Mark the success of a start: the agent runs. The process that the program started runs
/// this program until it becomes the agent, and an event comes only from an agent.
pub fn mark(session: &mut Session) {
    let runs = session.run.has_events || agent_runs(session);
    if runs && session.run.phase == Phase::Starts {
        session.run.phase = Phase::Runs;
    }
}

/// Whether the command of the agent took the place of this program.
pub fn agent_runs(session: &Session) -> bool {
    session.first.is_some_and(processes::runs_another_program)
}

/// Whether the start of a session is still open.
fn is_open(session: &Session) -> bool {
    session.run.phase == Phase::Starts && !session.is_given_up
}

fn look(service: &Service, id: &SessionId) {
    if let Err(failure) = service.sessions.change(id, mark) {
        tracing::error!("{}", failure.why);
    }
}

/// Wait until the start of a new session succeeded, or until its process ended.
pub async fn wait(service: &Service, id: &SessionId) {
    let is_over = || {
        look(service, id);
        let now = service.sessions.one(id).ok().flatten();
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

/// Every session as it is now, with a look at each start that is still open.
pub fn sessions(service: &Service) -> Result<Vec<Session>, StateError> {
    let all = service.sessions.all()?;
    let open: Vec<&Session> = all.iter().filter(|session| is_open(session)).collect();
    if open.is_empty() {
        return Ok(all);
    }
    for session in open {
        look(service, &session.id);
    }
    service.sessions.all()
}

/// Find the success of each other start, such as one in the terminal of the user.
pub async fn watch(service: Rc<Service>) {
    loop {
        sleep(LOOK).await;
        // The next command of a caller tells an error of the state.
        let _ = sessions(&service);
    }
}
