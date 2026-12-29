//! The end of an opening that failed after its tab opened.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use tokio::time::{Instant, sleep};

use super::forget;
use crate::adapters::processes::{self, Process, Processes};
use crate::domain::process::ProcessId;
use crate::domain::session::{Session, SessionId, State};
use crate::service::Service;
use crate::service::by_hand::Profiles;

/// How often the service looks whether the process ended.
const LOOK: Duration = Duration::from_millis(100);

/// How long a process has for an end of its own.
const TO_END: Duration = Duration::from_secs(5);

/// How long the caller waits until the session left the list.
const OF_THE_CALLER: Duration = Duration::from_secs(3);

/// The processes of a session that was given up.
struct Ending {
    /// When this service saw the session for the first time.
    since: Instant,
    /// Each one that the service saw. One that stands apart after the end of its parent
    /// stays known.
    own: BTreeSet<ProcessId>,
    /// Whether the last look found none.
    are_gone: bool,
}

impl Ending {
    fn start() -> Self {
        Self {
            since: Instant::now(),
            own: BTreeSet::new(),
            are_gone: false,
        }
    }

    /// Ask each outermost process of the session to end. The result tells whether all
    /// are gone.
    fn go_on(&mut self, service: &Service, session: &Session) -> bool {
        let processes = Processes::look();
        let socket = service.sessions.socket_of(session);
        let profiles = Profiles::load(service);
        self.own.extend(session.first);
        // After a restart of the service, an agent can stand apart too.
        let agents = profiles.agents_of(&processes, &socket);
        self.own.extend(agents.map(Process::id));
        let found = |id: &ProcessId| processes.get(id.pid).filter(|one| one.id() == *id);
        let below = |id: &ProcessId| {
            let own = found(id).map_or_else(Vec::new, |one| processes.below(one.pid));
            own.into_iter().map(Process::id).collect::<Vec<_>>()
        };
        self.own = self.own.iter().flat_map(below).collect();
        let how = if self.since.elapsed() < TO_END {
            processes::end
        } else {
            processes::kill
        };
        let is_outermost = |id: &&ProcessId| {
            let parent = found(id).and_then(|one| processes.get(one.parent));
            parent.is_none_or(|parent| !self.own.contains(&parent.id()))
        };
        self.own.iter().filter(is_outermost).copied().for_each(how);
        // A process shows no command for a moment while it becomes the agent.
        let were_gone = std::mem::replace(&mut self.are_gone, self.own.is_empty());
        self.are_gone && (were_gone || session.first.is_none())
    }
}

/// Give a session up. It stays in the list until its process is gone, so that
/// nobody takes its name or its work before.
pub async fn give_up(service: &Service, session: &Session) {
    let kept = service.sessions.change(&session.id, |session| {
        session.is_given_up = true;
        session.state = State::Starting;
        session.wait = None;
    });
    if let Err(failure) = kept {
        tracing::error!("{}", failure.why);
        let now = service.sessions.one(&session.id).ok().flatten();
        Ending::start().go_on(service, now.as_ref().unwrap_or(session));
        forget(service, session);
        return;
    }
    let limit = Instant::now() + OF_THE_CALLER;
    let is_there = || matches!(service.sessions.one(&session.id), Ok(Some(_)));
    while is_there() && Instant::now() < limit {
        sleep(LOOK).await;
    }
}

/// End the processes of each session that was given up, also after a restart of the
/// service.
pub async fn watch(service: Rc<Service>) {
    let mut changes = service.sessions.changes();
    let mut endings: BTreeMap<SessionId, Ending> = BTreeMap::new();
    loop {
        let all = service.sessions.all().unwrap_or_default();
        let given_up: Vec<Session> = all.into_iter().filter(|one| one.is_given_up).collect();
        endings.retain(|id, _| given_up.iter().any(|one| one.id == *id));
        for session in &given_up {
            let ending = endings.entry(session.id.clone());
            // A tab that starts later finds that its opening is over.
            if ending
                .or_insert_with(Ending::start)
                .go_on(&service, session)
            {
                forget(&service, session);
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
