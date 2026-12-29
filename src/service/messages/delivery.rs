//! The way of a waiting message to its receiver, outside of an event.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::rc::Rc;
use std::time::Duration;

use tokio::process::Command;
use tokio::task::spawn_local;
use tokio::time::{Instant, sleep};

use super::{End, texts, typing};
use crate::adapters::environment::{self, Variables};
use crate::adapters::{folders, process, processes};
use crate::config::profile;
use crate::config::profile::agent::{Agent, Way};
use crate::domain::party::{Party, PartyId};
use crate::domain::session::State;
use crate::service::event::SOCKET;
use crate::service::focus::Target;
use crate::service::open::LONGEST_ARGUMENT;
use crate::service::people::{People, Receiver};
use crate::service::{Service, agents, focus};

const NOT_GIVEN: &str = "The message was not given.";

/// How often the service looks for a message that can arrive now.
const LOOK: Duration = Duration::from_secs(1);

/// The longest pause between two tries.
const LONGEST_PAUSE: Duration = Duration::from_secs(8);

/// How long the command of an agent can take.
const LIMIT: Duration = Duration::from_secs(20);

/// When the next try can start.
#[derive(Clone, Copy, Debug)]
pub struct Pause {
    until: Instant,
    length: Duration,
}

/// What the first waiting message of a receiver needs.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// This command gives it to the agent.
    Command(Vec<String>),
    Terminal,
    /// The end of the wait for the user.
    TheUser,
    /// An event that the running turn brings.
    ThisTurn,
    AnEvent,
    /// Nothing. The waiting command of the agent takes it now.
    TheWait,
    /// The agent does not run.
    AStart,
}

async fn next(service: &Service, people: &People, to: &PartyId) -> Next {
    let Some(receiver) = people.receiver(to) else {
        return Next::AStart;
    };
    let is_gone = receiver.process.is_some_and(|own| !processes::runs(own));
    if receiver.state == State::Ended || is_gone {
        return Next::AStart;
    }
    let own = receiver.profile;
    let loaded = own.and_then(|own| profile::load::<Agent>(&service.folders, own));
    let Some(profile) = loaded.and_then(|loaded| loaded.content.ok()) else {
        return Next::AnEvent;
    };
    let turn_runs = matches!(
        receiver.state,
        State::Starting | State::Working | State::Stuck
    );
    match profile.way(turn_runs) {
        Way::Event if turn_runs => Next::ThisTurn,
        Way::Wait if service.messages.has_a_wait(to) => Next::TheWait,
        Way::Event | Way::Wait => Next::AnEvent,
        Way::Command => {
            let command = command_of(service, people, to, receiver, &profile);
            command.map_or(Next::AnEvent, Next::Command)
        }
        Way::Terminal if !typing::can_type(service, receiver, &profile).await => Next::AnEvent,
        Way::Terminal if receiver.state == State::Stuck => Next::TheUser,
        // A prompt can open at each moment of a turn.
        Way::Terminal if turn_runs => Next::ThisTurn,
        Way::Terminal => Next::Terminal,
    }
}

/// The command with the first waiting message, or `None` where the agent did not
/// tell its conversation, where `agents.list` holds no command for it, or where
/// Linux takes no argument of this size.
fn command_of(
    service: &Service,
    people: &People,
    to: &PartyId,
    receiver: Receiver<'_>,
    profile: &Agent,
) -> Option<Vec<String>> {
    let first = service.messages.waiting(to).into_iter().next();
    let text = texts(service, people, to, first.as_slice());
    let (name, dir, session) = match receiver.target {
        Target::Session(session) => (&session.name, &session.dir, Some(session)),
        Target::ByHand(agent) => (&agent.name, &agent.dir, None),
    };
    let args = profile.message_args(&[
        ("conversation", receiver.conversation?),
        ("message", text.first().map_or("", String::as_str)),
        ("name", name.as_str()),
        ("dir", &dir.display().to_string()),
    ])?;
    let configuration = focus::configuration_of(service, receiver.target).ok()?;
    let enabled = agents::with_the_id(&configuration, receiver.agent?, NOT_GIVEN).ok()?;
    // Under another profile, the entry starts another agent now.
    if Some(enabled.profile()) != receiver.profile {
        return None;
    }
    let mut command = agents::command_of(service, &enabled, session, NOT_GIVEN).ok()?;
    command.extend(args);
    let fits = command.iter().all(|part| part.len() <= LONGEST_ARGUMENT);
    fits.then_some(command)
}

/// What the sender learns about a message that does not arrive at once.
pub async fn note(service: &Service, people: &People, to: &Party) -> Option<String> {
    let name = &to.name;
    match next(service, people, &to.id).await {
        Next::Command(_) | Next::Terminal | Next::TheWait => None,
        Next::TheUser => Some(format!(
            "It waits until the user answered the prompt of `{name}`."
        )),
        Next::ThisTurn => Some(format!("It waits for the next event of `{name}`.")),
        Next::AnEvent => Some(format!(
            "It waits for the next event of `{name}` that can carry it, or until `{name}` runs \
             `agents-army message list`."
        )),
        Next::AStart => Some(format!(
            "`{name}` does not run. The message waits for its next start."
        )),
    }
}

/// Bring each waiting message on its way.
pub async fn watch(service: Rc<Service>) {
    loop {
        tokio::select! {
            () = service.messages.wake.notified() => {}
            () = sleep(LOOK) => {}
        }
        let receivers = service.messages.receivers_that_wait();
        typing::forget_the_drafts(&service, &receivers);
        for to in receivers {
            if service.messages.takes(&to) {
                spawn_local(give(service.clone(), to));
            }
        }
    }
}

impl super::Messages {
    fn receivers_that_wait(&self) -> BTreeSet<PartyId> {
        let all = self.records.all();
        let waiting = all.values().filter(|message| super::waits(message));
        waiting.map(|message| message.to.id.clone()).collect()
    }

    /// Whether a hand-over to this receiver can start now. From here on, it is busy.
    fn takes(&self, to: &PartyId) -> bool {
        let pauses = self.pauses.borrow();
        let pause = pauses.get(to);
        let has_time = pause.is_none_or(|pause| Instant::now() >= pause.until);
        has_time && !self.stops.get() && self.busy.borrow_mut().insert(to.clone())
    }

    /// Set the pause after a try. Without a length, each one is longer than the last.
    fn pause(&self, to: &PartyId, length: Option<Duration>) {
        let mut pauses = self.pauses.borrow_mut();
        let longer = || {
            let last = pauses.get(to).map(|pause| pause.length * 2);
            last.unwrap_or_default().clamp(LOOK, LONGEST_PAUSE)
        };
        let length = length.unwrap_or_else(longer);
        let until = Instant::now() + length;
        pauses.insert(to.clone(), Pause { until, length });
    }
}

/// Give the waiting messages to one receiver. Only one such task runs for each.
async fn give(service: Rc<Service>, to: PartyId) {
    let messages = &service.messages;
    let events = messages.events_of(&to);
    // One login shell serves all of them.
    let mut variables = None;
    let pause = loop {
        match give_the_next(&service, &to, &mut variables).await {
            Step::GoOn => {}
            Step::Pause(pause) => break pause,
        }
    };
    // An event during the try can open the way.
    if messages.events_of(&to) == events {
        messages.pause(&to, pause);
    }
    messages.busy.borrow_mut().remove(&to);
    service.sessions.tell_a_change();
}

/// What follows one hand-over.
pub enum Step {
    /// Another message can follow at once.
    GoOn,
    /// Nothing can go on now.
    Pause(Option<Duration>),
}

async fn give_the_next(service: &Service, to: &PartyId, variables: &mut Option<Variables>) -> Step {
    let messages = &service.messages;
    if messages.stops.get() || messages.waiting(to).is_empty() {
        return Step::Pause(Some(Duration::ZERO));
    }
    let events = messages.events_of(to);
    let people = match People::look(service) {
        Ok(people) => people,
        Err(error) => {
            tracing::error!("a message waits: {error}");
            return Step::Pause(None);
        }
    };
    let command = match next(service, &people, to).await {
        Next::Command(command) => command,
        Next::Terminal => return typing::give(service, &people, to, events).await,
        Next::AStart | Next::TheWait => return Step::Pause(None),
        // An event of the agent ends this pause.
        Next::TheUser | Next::ThisTurn | Next::AnEvent => {
            typing::look_at_the_draft(service, &people, to).await;
            return Step::Pause(None);
        }
    };
    let Some(env) = variables.clone() else {
        match environment::of_a_login().await {
            Ok(own) => *variables = Some(own),
            Err(error) => {
                tracing::error!("a message waits: {error}");
                return Step::Pause(None);
            }
        }
        // The receiver and its messages can be others after this wait.
        return Step::GoOn;
    };
    // Nothing waited since the look, so the first message is the one of the command.
    let number = messages.waiting(to)[0];
    let Some(command) = start_of(service, &people, to, &command, env) else {
        return Step::Pause(None);
    };
    let Some(handed) = messages.start(&service.sessions, &[number]) else {
        return Step::Pause(None);
    };
    let end = run(command, number, LIMIT).await;
    messages.end(&service.sessions, &handed, end);
    match end {
        End::Not => Step::Pause(None),
        End::Arrived | End::Unknown => Step::GoOn,
    }
}

async fn run(command: Command, number: u64, limit: Duration) -> End {
    match process::run(command, b"", limit).await {
        Ok(done) if done.is_ok => End::Arrived,
        Ok(done) => {
            let cause = String::from_utf8_lossy(&done.stderr);
            tracing::warn!("m{number} waits: the agent refused it: {}", cause.trim());
            End::Not
        }
        Err(error) if error.kind() == ErrorKind::TimedOut => {
            tracing::warn!("m{number} is in doubt: {error}");
            End::Unknown
        }
        Err(error) => {
            tracing::warn!("m{number} waits: {error}");
            End::Not
        }
    }
}

/// The process that gives a message. It works in the folder of the state, because in
/// a project the agent would read the configuration of that project.
fn start_of(
    service: &Service,
    people: &People,
    to: &PartyId,
    command: &[String],
    mut env: Variables,
) -> Option<Command> {
    environment::remove_the_marks_of_a_wrapper(&mut env);
    let agent = people.receiver(to)?.agent?;
    let program = agents::find_program(agent, &command[0], &env, NOT_GIVEN);
    let program = program.map_err(|failure| tracing::warn!("{NOT_GIVEN} {}", failure.why));
    // With a socket, the process is no agent that the user started by hand.
    if let Some(session) = people.session(to) {
        env.extend(agents::places_of(service, session));
    } else {
        let socket = folders::user_socket(&folders::runtime().unwrap_or_default());
        env.insert(SOCKET.to_owned(), socket.display().to_string());
    }
    let mut start = Command::new(program.ok()?);
    start.args(&command[1..]).env_clear().envs(env);
    start.current_dir(&service.folders.state);
    Some(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES messages:message-arrives-once
    #[tokio::test]
    async fn only_a_command_that_ended_tells_how_it_went() {
        let end = async |text: &str, limit| {
            let mut command = Command::new("sh");
            command.args(["-c", text]);
            run(command, 1, limit).await
        };
        assert_eq!(end("exit 0", LIMIT).await, End::Arrived);
        assert_eq!(end("exit 1", LIMIT).await, End::Not);
        // The agent can have the message of a command that was stopped.
        let short = Duration::from_millis(50);
        assert_eq!(end("exec sleep 60", short).await, End::Unknown);
        let missing = Command::new("/no/such/program");
        assert_eq!(run(missing, 1, LIMIT).await, End::Not);
    }
}
