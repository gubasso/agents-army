//! The conversation that an event names: whether it is the own one of its session, and what
//! the user can do where it is not.

use std::future::poll_fn;
use std::task::Poll;
use std::time::{Duration, UNIX_EPOCH};

use tokio::time::{Instant, timeout_at};

use super::Service;
use super::by_hand::ByHand;
use super::focus::{self, Found, Target};
use crate::adapters::files::{self, Birth};
use crate::adapters::processes;
use crate::adapters::state::StateError;
use crate::config::Configuration;
use crate::config::profile::{self, agent::Agent};
use crate::domain::check::{Finding, HostCheck, HostCheckName, Look};
use crate::domain::own_conversation::{self as domain, Holder, Made, NotOwn};
use crate::domain::owner_by_hand::Owner;
use crate::domain::path_pattern::Below;
use crate::domain::process::ProcessId;
use crate::domain::session::{Session, State};
use crate::domain::text::in_a_shell;

/// How long the looks for the place of one agent take at most.
const LIMIT: Duration = Duration::from_secs(10);

/// Look whether a conversation is the own one of a session. `start` is the process of the
/// agent, and `files` comes from its profile.
pub fn check(
    service: &Service,
    sessions: &[Session],
    session: &Session,
    start: Option<ProcessId>,
    files: Option<&str>,
    id: &str,
) -> Result<(), NotOwn> {
    let home = service.folders.home.display().to_string();
    let made = || {
        let Some(place) = files.and_then(|files| Below::of(files, id, &home)) else {
            return Made::Unknown;
        };
        let start = start.map_or_else(
            || UNIX_EPOCH + Duration::from_millis(session.id.time()),
            processes::start_of,
        );
        match files::birth(&place) {
            Birth::NoFile => Made::AfterTheStart,
            Birth::At(time) if time >= start => Made::AfterTheStart,
            Birth::At(_) => Made::BeforeTheStart,
            Birth::Unknown => Made::Unknown,
        }
    };
    let by_hand = || {
        // An agent can have ended since the last look.
        let _ = service.by_hand.look(service, sessions);
        let counts = |one: &Owner| one.had(id);
        let all = service.by_hand.holders(service, None, counts);
        let all = all.into_iter().map(|(agent, own)| {
            let is_in_it = agent != Holder::Ended && own.is_in(id);
            (agent, is_in_it)
        });
        // The user can go to the one that runs with it now.
        let (agent, is_in_it) = all.min_by_key(|(_, is_in_it)| !is_in_it)?;
        Some(NotOwn::OfAnAgent { agent, is_in_it })
    };
    domain::check(session, sessions, id, by_hand, made)
}

/// The line for the user about an event of the session `name` with another conversation.
pub async fn line(
    service: &Service,
    sessions: &[Session],
    name: &str,
    id: &str,
    why: &NotOwn,
) -> String {
    let agent = sessions.iter().find(|one| one.name.as_str() == name);
    let agent = agent.map_or("", |session| &session.agent);
    let end = Instant::now() + LIMIT;
    let (why, next) = explain(service, sessions, agent, id, why, end).await;
    format!(
        "`{name}` keeps its own conversation, because `{id}` {why}. To go on with that one, \
         {next}."
    )
}

/// A note for each session whose agent is in a conversation that is not the own one of the
/// session. The files and the other agents count as they are now.
pub async fn notes(service: &Service) -> Result<Vec<HostCheck>, StateError> {
    let sessions = service.sessions.all()?;
    // Each look has its own limit, and the user waits only for the longest one.
    let notes = sessions.iter().map(|one| note(service, &sessions, one));
    let notes = at_the_same_time(notes).await;
    Ok(notes.into_iter().flatten().collect())
}

/// Do all of the work at the same time, and give the results in the order of the work.
async fn at_the_same_time<T>(work: impl Iterator<Item = impl Future<Output = T>>) -> Vec<T> {
    let mut all: Vec<_> = work.map(|one| (Box::pin(one), None)).collect();
    poll_fn(|context| {
        let mut is_done = true;
        for (work, result) in &mut all {
            if result.is_none() {
                match work.as_mut().poll(context) {
                    Poll::Ready(value) => *result = Some(value),
                    Poll::Pending => is_done = false,
                }
            }
        }
        if is_done {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    all.into_iter().filter_map(|(_, result)| result).collect()
}

async fn note(service: &Service, sessions: &[Session], session: &Session) -> Option<HostCheck> {
    let stray = session.stray.as_ref()?;
    let runs = stray.process.is_none_or(processes::runs);
    if session.state == State::Ended || session.is_given_up || !runs {
        return None;
    }
    let id = &stray.conversation;
    let loaded = profile::load::<Agent>(&service.folders, &session.profile);
    let profile = loaded.and_then(|loaded| loaded.content.ok());
    let files = profile.as_ref().and_then(Agent::conversation_files);
    let why = check(service, sessions, session, stray.process, files, id).err()?;
    let had = who_had_it(&why);
    let end = Instant::now() + LIMIT;
    let (why, next) = explain(service, sessions, &session.agent, id, &why, end).await;
    let why = had.unwrap_or(why);
    Some(HostCheck {
        name: HostCheckName::Conversation,
        result: Look::default().result_of(Finding::Fact),
        text: format!(
            "the agent of `{}` is in the conversation `{id}`, which {why}. The session keeps its \
             own one",
            session.name
        ),
        next: Some(format!("To go on with that conversation, {next}.")),
        waits_for_the_configuration: false,
    })
}

/// The words of a note about an agent by hand that had a conversation, and is not in it now.
/// While that agent runs, the user can look for its name.
fn who_had_it(why: &NotOwn) -> Option<String> {
    let NotOwn::OfAnAgent { agent, is_in_it } = why else {
        return None;
    };
    match agent {
        Holder::Named(_) if *is_in_it => None,
        Holder::Named(name) => Some(format!(
            "is not free: `{name}`, an agent that you started by hand, had it"
        )),
        Holder::Ended => Some("is not free: an agent that you started by hand had it".to_owned()),
    }
}

/// Why a conversation is not the own one, and how the user goes on with it.
async fn explain(
    service: &Service,
    sessions: &[Session],
    agent: &str,
    id: &str,
    why: &NotOwn,
    end: Instant,
) -> (String, String) {
    let run = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        format!("run `{}`", in_a_shell(&words))
    };
    let adopt = || {
        run(&[
            "agents-army",
            "adopt",
            "--conversation",
            id,
            "--agent",
            agent,
        ])
    };
    match why {
        NotOwn::Of(other) => (
            format!("belongs to `{other}`"),
            run(&["agents-army", "resume", other]),
        ),
        NotOwn::OfAnAgent {
            agent: Holder::Named(name),
            is_in_it: true,
        } => {
            let all = service.by_hand.look(service, sessions);
            let Some(other) = all.iter().find(|one| one.name.as_str() == name) else {
                return (format!("belongs to {}", Holder::Ended), adopt());
            };
            let found = timeout_at(end, find(service, other)).await;
            if let Ok(Some((found, configuration))) = found {
                let desktop = focus::known_desktop(service, &configuration, &found);
                // The tab counts also where the desktop is slow.
                let desktop = timeout_at(end, desktop).await.ok().flatten();
                let desktop = desktop.map(|name| format!(" on the desktop `{name}`"));
                let why = format!(
                    "belongs to `{name}` in the tab `{}` of the window `{}` in `{}`{}",
                    found.place.tab,
                    found.place.window,
                    found.terminal.name,
                    desktop.unwrap_or_default()
                );
                return (why, run(&["agents-army", "focus", name]));
            }
            let (dir, pid) = (other.dir.display(), other.id.pid);
            (
                format!("belongs to `{name}`, the process {pid} in the folder `{dir}`"),
                "go to the terminal of this process".to_owned(),
            )
        }
        // It goes on with another one, so no window shows this one.
        NotOwn::OfAnAgent {
            agent: Holder::Named(_),
            ..
        } => (
            "is not free: an agent that you started by hand had it".to_owned(),
            adopt(),
        ),
        NotOwn::OfAnAgent { agent, .. } => (format!("belongs to {agent}"), adopt()),
        NotOwn::Old => ("is older than the agent".to_owned(), adopt()),
        NotOwn::Unsure => ("has a start that nobody can tell".to_owned(), adopt()),
    }
}

/// The tab of an agent of the user, where a terminal tells it.
async fn find(service: &Service, agent: &ByHand) -> Option<(Found, Configuration)> {
    let target = Target::ByHand(agent);
    let configuration = focus::configuration_of(service, target).ok()?;
    let found = focus::find(service, target, &configuration).await.ok()?;
    Some((found, configuration))
}
