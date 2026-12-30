//! The question to an agent whether it still waits for the user. Some agents send no
//! event when the user leaves a prompt.

use std::collections::BTreeMap;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, interval, sleep_until};

use super::Service;
use super::agents::{beside_a_session, command_of, with_the_id};
use super::focus::configuration_of;
use super::people::People;
use crate::adapters::environment::{self, Variables};
use crate::adapters::process;
use crate::config::profile::{self, agent::Agent};
use crate::domain::agent_status::{Form, is_waiting};
use crate::domain::party::PartyId;
use crate::domain::session::{Event, State};
use crate::domain::wait::{Wait, WaitKind};

/// How often the service looks which agents wait.
const LOOK: Duration = Duration::from_secs(1);

/// How long an answer can come too late. An agent can report the state from before its
/// prompt in this time.
const TOO_EARLY: Duration = Duration::from_secs(5);

/// The pause between the end of one question and the next one. With the limit of an
/// answer, an item goes away less than 20 seconds after the end of its wait.
const PAUSE: Duration = Duration::from_secs(5);

/// How long an agent can take for its answer.
const LIMIT: Duration = Duration::from_secs(5);

const NOT_ASKED: &str = "The agent was not asked for its state.";

/// One wait, as the agent told it last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Told {
    /// The number of the wait, or `None` before its item has one.
    number: Option<u64>,
    /// How many events the agent sent. Another prompt can open in the same wait.
    events: u64,
}

/// The environment that the login shell of the user gives. The shell can take longer
/// than an answer, so only the first question of the service starts it.
#[derive(Clone, Default)]
struct Login(Rc<Mutex<Option<Variables>>>);

impl Login {
    async fn variables(&self) -> io::Result<Variables> {
        let mut own = self.0.lock().await;
        if let Some(variables) = &*own {
            return Ok(variables.clone());
        }
        let variables = environment::of_a_login().await?;
        Ok(own.insert(variables).clone())
    }

    /// Start the shell again for the next question. The user can change its files.
    async fn forget(&self) {
        self.0.lock().await.take();
    }
}

/// What a question needs.
struct Question {
    command: Command,
    form: Form,
    conversation: String,
}

/// Ask each agent that waits for the user, until its wait is over.
pub async fn watch(service: Rc<Service>) {
    let login = Login::default();
    let ask_one = |id: PartyId, told: Told, start: Instant| {
        let (service, login) = (service.clone(), login.clone());
        async move { ask(&service, &login, &id, told, start).await }
    };
    let end_one = |id: &PartyId, number: Option<u64>| end(&service, id, number);
    follow(|| waits(&service), ask_one, end_one).await;
}

/// Follow each wait. `ask` tells whether the agent still waits, and `end` ends its wait.
async fn follow<A: Future<Output = Option<bool>> + 'static>(
    waits: impl Fn() -> BTreeMap<PartyId, Told>,
    ask: impl Fn(PartyId, Told, Instant) -> A,
    end: impl Fn(&PartyId, Option<u64>),
) {
    let mut followed: BTreeMap<PartyId, Told> = BTreeMap::new();
    let mut questions: JoinSet<(PartyId, Told, Option<bool>)> = JoinSet::new();
    let mut looks = interval(LOOK);
    let ask_after = |questions: &mut JoinSet<_>, pause: Duration, id: PartyId, told: Told| {
        let start = Instant::now() + pause;
        let question = ask(id.clone(), told, start);
        questions.spawn_local(async move {
            let answer = question.await;
            // An agent that nobody can ask gives no answer at once, and the next question
            // follows this one.
            sleep_until(start).await;
            (id, told, answer)
        });
    };
    loop {
        tokio::select! {
            Some(Ok((id, told, answer))) = questions.join_next() => {
                if waits().get(&id) != Some(&told) {
                    // The next look follows another wait.
                } else if answer == Some(false) {
                    end(&id, told.number);
                    followed.remove(&id);
                } else {
                    ask_after(&mut questions, PAUSE, id, told);
                }
            }
            _ = looks.tick() => {
                let now = waits();
                followed.retain(|id, told| now.get(id) == Some(told));
                for (id, told) in now {
                    if followed.insert(id.clone(), told).is_none() {
                        ask_after(&mut questions, TOO_EARLY, id, told);
                    }
                }
            }
        }
    }
}

/// The agents that wait at a prompt, a dialog, or a menu now.
fn waits(service: &Service) -> BTreeMap<PartyId, Told> {
    // The next command of a caller tells an error of the state.
    let sessions = service.sessions.all().unwrap_or_default().into_iter();
    let sessions = sessions
        .filter(|session| !session.is_given_up)
        .filter_map(|session| Some((PartyId::Session(session.id), session.wait?)));
    let by_hand = service.by_hand.waiting().into_iter();
    let by_hand = by_hand.map(|(id, wait)| (PartyId::ByHand(id), wait));
    let is_at_a_prompt = |wait: &Wait| wait.kind != WaitKind::Events;
    sessions
        .chain(by_hand)
        .filter(|(_, wait)| is_at_a_prompt(wait))
        .map(|(id, wait)| {
            let told = Told {
                number: wait.number,
                events: service.messages.events_of(&id),
            };
            (id, told)
        })
        .collect()
}

/// Whether the agent says that it waits. Without a clear answer, it is `None`. The
/// login shell can work before the start of the question.
async fn ask(
    service: &Service,
    login: &Login,
    id: &PartyId,
    told: Told,
    start: Instant,
) -> Option<bool> {
    // Most profiles tell no way to ask, and need no login shell.
    let _ = profile_of(service, &People::look(service).ok()?, id)?.status()?;
    let variables = login.variables().await;
    sleep_until(start).await;
    // The wait can end before the question.
    if waits(service).get(id) != Some(&told) {
        return None;
    }
    let variables = variables.map_err(|error| tracing::warn!("{NOT_ASKED} {error}"));
    let question = question(service, id, variables.ok()?)?;
    let done = process::run(question.command, b"", LIMIT, process::Ends::TheGroup).await;
    let done = done.map_err(|error| tracing::warn!("{NOT_ASKED} {error}"));
    let done = done.ok().filter(|done| done.is_ok);
    if done.is_none() {
        login.forget().await;
    }
    let done = done?;
    let output = String::from_utf8_lossy(&done.stdout);
    is_waiting(&output, &question.form, &question.conversation)
}

fn profile_of(service: &Service, people: &People, id: &PartyId) -> Option<Agent> {
    let own = people.receiver(id)?.profile?;
    let loaded = profile::load::<Agent>(&service.folders, own)?;
    loaded.content.ok()
}

fn question(service: &Service, id: &PartyId, variables: Variables) -> Option<Question> {
    let people = People::look(service).ok()?;
    let receiver = people.receiver(id)?;
    let profile = profile_of(service, &people, id)?;
    let (args, form) = profile.status()?;
    let configuration = configuration_of(service, receiver.target).ok()?;
    let enabled = with_the_id(&configuration, receiver.agent?, NOT_ASKED).ok()?;
    // Under another profile, the entry starts another agent now.
    if Some(enabled.profile()) != receiver.profile {
        return None;
    }
    let session = people.session(id);
    let mut command = command_of(service, &enabled, session, NOT_ASKED).ok()?;
    command.extend(args.iter().cloned());
    let command = beside_a_session(service, &enabled.id, session, &command, variables);
    let command = command.map_err(|failure| tracing::warn!("{NOT_ASKED} {}", failure.why));
    Some(Question {
        command: command.ok()?,
        form,
        conversation: receiver.conversation?.to_owned(),
    })
}

/// End a wait. The turn of the agent runs on, because only an event ends it.
fn end(service: &Service, id: &PartyId, number: Option<u64>) {
    let Ok(people) = People::look(service) else {
        return;
    };
    let tells_turns = profile_of(service, &people, id).is_some_and(|own| own.tells_turns());
    let state = State::Stuck.after(Event::Tool, tells_turns);
    match id {
        PartyId::Session(id) => {
            let kept = service.sessions.change(id, |session| {
                if session
                    .wait
                    .as_ref()
                    .is_some_and(|wait| wait.number == number)
                {
                    session.wait = None;
                    session.state = state;
                }
            });
            if let Err(failure) = kept {
                tracing::error!("{}", failure.why);
            }
        }
        PartyId::ByHand(id) => service.by_hand.end_the_wait(*id, number, state),
        PartyId::Program | PartyId::User => {}
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::future::pending;

    use tokio::task::LocalSet;
    use tokio::time::timeout;

    use super::*;

    /// A profile with no way to ask gives no answer at once.
    // VERIFIES agents:stuck-session-is-noticed
    #[tokio::test(start_paused = true)]
    async fn an_agent_that_nobody_can_ask_keeps_the_pause() {
        let told = Told {
            number: Some(1),
            events: 1,
        };
        let passes = Rc::new(Cell::new(0));
        let own = passes.clone();
        let ask = move |_: PartyId, _: Told, _: Instant| {
            own.set(own.get() + 1);
            // Without a pause, the clock of the test stands still for ever.
            let is_too_often = own.get() > 100;
            async move {
                if is_too_often {
                    pending::<()>().await;
                }
                None
            }
        };
        let waits = || BTreeMap::from([(PartyId::User, told)]);
        let end = |_: &PartyId, _: Option<u64>| unreachable!("nobody said that the wait is over");
        let minute = timeout(Duration::from_secs(60), follow(waits, ask, end));
        assert!(LocalSet::new().run_until(minute).await.is_err());
        // One pass each five seconds. Each of them looks at the profile, and calls no agent.
        assert!((11..=13).contains(&passes.get()), "{}", passes.get());
    }
}
