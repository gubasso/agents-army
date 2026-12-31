//! `message wait`: a command in the background of an idle agent, which prints the
//! waiting texts and ends. Its end wakes the agent.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::time::{Instant, timeout_at};

use super::{End, Handed, Messages, texts_up_to};
use crate::adapters::processes;
use crate::config::profile::{self, agent::Agent};
use crate::domain::message::BETWEEN;
use crate::domain::party::PartyId;
use crate::domain::process::ProcessId;
use crate::domain::run::Turn;
use crate::domain::soldier::{Soldier, SoldierId, State};
use crate::protocol::{Answer, Receipt, Reply, decode, encode};
use crate::service::event::{FromInside, who_calls};
use crate::service::people::People;
use crate::service::soldiers::Soldiers;
use crate::service::{Caller, Service};

/// How long the command can take to get a text and to print it.
const TO_PRINT: Duration = Duration::from_secs(10);

/// What a look at the soldier gives.
enum Look {
    /// The command ends, and prints nothing.
    Nothing,
    Text(String, Handed),
    Later,
}

/// One `message wait` of a soldier.
struct Waiting<'a> {
    service: &'a Service,
    id: &'a SoldierId,
    party: PartyId,
    number: u64,
    start: Start,
}

/// The agent that the command belongs to.
struct Start {
    /// The process of the soldier at the start, and the agent that runs the command.
    processes: [Option<ProcessId>; 2],
    /// Whether the soldier had ended at each look until now. A new process can start
    /// the command before its own first event.
    was_ended: bool,
}

impl Start {
    /// Whether the soldier ended, or goes on in another process.
    fn is_over(&mut self, state: State, process: Option<ProcessId>) -> bool {
        self.was_ended &= state == State::Ended;
        let has_ended = state == State::Ended && !self.was_ended;
        has_ended || (process.is_some() && !self.processes.contains(&process))
    }
}

/// Whether a command with no agent above it started for an earlier agent than the present
/// one of its soldier, or for this one before it ended. A command can stay after its agent
/// while no service runs.
const fn outlived_its_agent(command: ProcessId, present: ProcessId, has_ended: bool) -> bool {
    has_ended || command.started < present.started
}

/// Give the next text to the command on the other side. Without an answer, it asks
/// again.
pub async fn wait(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    mut stream: BufReader<UnixStream>,
) {
    let mut changes = service.soldiers.changes();
    let Some(mut waiting) = Waiting::start(service, caller, pid) else {
        let _ = answer(&mut stream, Reply::Nothing).await;
        return;
    };
    // The command then knows that a service took its call.
    if answer(&mut stream, Reply::Waits).await.is_err() {
        waiting.stop();
        return;
    }
    // After a stop, the command waits for the next service.
    while !service.messages.stops.get() {
        match waiting.look() {
            Look::Nothing => {
                let _ = answer(&mut stream, Reply::Nothing).await;
                break;
            }
            Look::Text(text, handed) => {
                waiting.give(&mut stream, text, &handed).await;
                break;
            }
            // The look can make changes too, and a failed one must not start the next.
            Look::Later => changes.mark_unchanged(),
        }
        tokio::select! {
            done = changes.changed() => if done.is_err() { break },
            // The command says nothing before it has a text, so it went away.
            _ = stream.fill_buf() => break,
        }
    }
    waiting.stop();
}

async fn answer(stream: &mut BufReader<UnixStream>, reply: Reply) -> std::io::Result<()> {
    let answer: Answer = Ok(reply);
    stream.write_all(&encode(&answer)?).await
}

impl<'a> Waiting<'a> {
    /// Become the newest one of the soldier, or nothing where the caller is not its
    /// agent.
    fn start(service: &'a Service, caller: &'a Caller, pid: Option<u32>) -> Option<Self> {
        let Caller::Soldier(id) = caller else {
            return None;
        };
        let soldier = service.soldiers.one(id).ok()??;
        let FromInside::ItsAgent(agent) = who_calls(service, &soldier, pid) else {
            return None;
        };
        if agent.is_none()
            && let (Some(process), Some(command)) = (soldier.process, pid.and_then(processes::read))
            && outlived_its_agent(command.id(), process, !processes::runs(process))
            && processes::above(command.pid).cut.is_none()
        {
            return None;
        }
        let party = PartyId::Soldier(id.clone());
        let number = service.messages.start_a_wait(&service.soldiers, &party);
        Some(Self {
            service,
            id,
            party,
            number,
            start: Start {
                processes: [soldier.process, agent],
                was_ended: soldier.state() == State::Ended,
            },
        })
    }

    fn is_the_newest(&self) -> bool {
        let waits = self.service.messages.waits.borrow();
        waits.get(&self.party) == Some(&self.number)
    }

    fn stop(&self) {
        if self.is_the_newest() {
            self.service.messages.waits.borrow_mut().remove(&self.party);
        }
    }

    fn look(&mut self) -> Look {
        if !self.is_the_newest() {
            return Look::Nothing;
        }
        let soldier = match self.service.soldiers.one(self.id) {
            Ok(Some(soldier)) => soldier,
            Ok(None) => return Look::Nothing,
            Err(error) => {
                tracing::error!("a waiting command cannot see its soldier: {error}");
                return Look::Later;
            }
        };
        if self.start.is_over(soldier.state(), soldier.process) {
            return Look::Nothing;
        }
        self.text(&soldier).unwrap_or(Look::Later)
    }

    /// Each waiting text, where no turn runs. From here on, one runs.
    fn text(&self, soldier: &Soldier) -> Option<Look> {
        let messages = &self.service.messages;
        if !matches!(soldier.state(), State::Idle | State::Unknown)
            || messages.busy.borrow().contains(&self.party)
        {
            return None;
        }
        let mut numbers = messages.waiting(&self.party);
        if numbers.is_empty() {
            return None;
        }
        let people = People::look(self.service)
            .map_err(|error| tracing::error!("a message waits: {error}"))
            .ok()?;
        // The agent takes no more from this output than from the answer to an event. The
        // rest waits for the next one.
        let profile = profile::load::<Agent>(&self.service.folders, &soldier.profile);
        let profile = profile.and_then(|loaded| loaded.content.ok());
        // Without a way, the soldier reads each message itself.
        if profile.as_ref().is_some_and(|own| own.way(true).is_none()) {
            return None;
        }
        let longest = profile
            .and_then(|profile| profile.longest_answer())
            .map(|longest| longest.saturating_sub(1));
        let size = (0, longest);
        let texts = texts_up_to(self.service, &people, &self.party, &mut numbers, size);
        let handed = messages.start(&self.service.soldiers, &numbers)?;
        set_the_turn(self.service, self.id, true);
        Some(Look::Text(texts.join(BETWEEN) + "\n", handed))
    }

    async fn give(&self, stream: &mut BufReader<UnixStream>, text: String, handed: &Handed) {
        let messages = &self.service.messages;
        messages.busy.borrow_mut().insert(self.party.clone());
        let events = messages.events_of(&self.party);
        let limit = Instant::now() + TO_PRINT;
        let sent = timeout_at(limit, answer(stream, Reply::ForTheAgent(text))).await;
        let end = match sent {
            Ok(Ok(())) => receipt(stream, limit).await,
            // The command prints nothing of an answer that is not whole.
            _ => End::Not,
        };
        if end != End::Arrived && messages.events_of(&self.party) == events {
            set_the_turn(self.service, self.id, false);
        }
        messages.busy.borrow_mut().remove(&self.party);
        messages.end(&self.service.soldiers, handed, end);
    }
}

/// Whether the command printed the text.
async fn receipt(stream: &mut BufReader<UnixStream>, limit: Instant) -> End {
    let mut line = Vec::new();
    let read = timeout_at(limit, stream.read_until(b'\n', &mut line)).await;
    match read.map(|_| decode::<Receipt>(&line)) {
        Ok(Ok(Receipt::Printed)) => End::Arrived,
        Ok(Ok(Receipt::NotPrinted)) => End::Not,
        _ => End::Unknown,
    }
}

/// Say that a turn starts with a text of the program, or that it did not start. An
/// agent that does not tell its turns stays as it is.
pub fn set_the_turn(service: &Service, id: &SoldierId, runs: bool) {
    let (from, to) = if runs {
        (State::Idle, Turn::Runs)
    } else {
        (State::Working, Turn::Over)
    };
    let done = service.soldiers.change(id, |soldier| {
        if soldier.state() == from {
            soldier.run.turn = to;
        }
    });
    if let Err(failure) = done {
        tracing::error!("the state of a soldier was not kept: {}", failure.why);
    }
}

impl Messages {
    fn start_a_wait(&self, soldiers: &Soldiers, party: &PartyId) -> u64 {
        let number = self.last_wait.get() + 1;
        self.last_wait.set(number);
        self.waits.borrow_mut().insert(party.clone(), number);
        soldiers.tell_a_change();
        number
    }

    /// End the `message wait` of an agent whose turn starts.
    pub fn end_the_wait(&self, soldiers: &Soldiers, party: &PartyId) {
        if self.waits.borrow_mut().remove(party).is_some() {
            soldiers.tell_a_change();
        }
    }

    pub fn has_a_wait(&self, party: &PartyId) -> bool {
        self.waits.borrow().contains_key(party)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn process(pid: u32) -> ProcessId {
        ProcessId { pid, started: 7 }
    }

    // VERIFIES messages:idle-soldier-wakes-up
    #[test]
    fn a_command_ends_when_the_soldier_gets_a_new_process() {
        let mut start = Start {
            processes: [1, 2].map(|pid| Some(process(pid))),
            was_ended: false,
        };
        for own in [Some(process(1)), Some(process(2)), None] {
            assert!(!start.is_over(State::Idle, own), "{own:?}");
        }
        assert!(start.is_over(State::Idle, Some(process(3))));
    }

    // VERIFIES sandbox:commands-work-the-same-inside
    #[test]
    fn a_command_of_an_earlier_agent_ends() {
        let at = |started| ProcessId { pid: 7, started };
        assert!(outlived_its_agent(at(5), at(6), false));
        assert!(outlived_its_agent(at(7), at(6), true));
        // The clock has steps, so both can have the same time.
        for command in [6, 7] {
            assert!(!outlived_its_agent(at(command), at(6), false));
        }
    }

    // VERIFIES messages:idle-soldier-wakes-up
    #[test]
    fn a_command_can_start_before_the_first_event_of_its_agent() {
        let mut start = Start {
            processes: [1, 2].map(|pid| Some(process(pid))),
            was_ended: true,
        };
        assert!(!start.is_over(State::Ended, Some(process(1))));
        assert!(!start.is_over(State::Idle, Some(process(2))));
        assert!(start.is_over(State::Ended, Some(process(2))));
    }
}
