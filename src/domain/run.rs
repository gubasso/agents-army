//! One process of an agent, from its start to its end, and what it does now.

use serde::{Deserialize, Serialize};

use super::session::{Event, State};

/// What the program knows about the present process of an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub phase: Phase,
    /// Whether an event of it arrived.
    pub has_events: bool,
    pub turn: Turn,
    pub sight: Sight,
    /// Whether an event can be missing since the last one that arrived.
    pub is_old: bool,
}

/// The two states of an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct States {
    /// The one that the program shows.
    pub shown: State,
    /// The one by the last event that arrived. Each rule that looks for a running turn
    /// takes this one.
    pub by_event: State,
}

/// How far a process is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Nobody knows yet that its start succeeded.
    Starts,
    Runs,
    Ended,
}

/// The last turn, as the last text or the last event tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Turn {
    Runs,
    /// It is over, or none began.
    Over,
    /// The program did not start this process, and no event told it yet.
    Unknown,
}

/// What the program sees of the turns of an agent, by its profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sight {
    /// Whether something tells the end of a turn.
    pub sees_an_end: bool,
    /// Whether that is so also before the first event of the process.
    pub needs_no_event: bool,
}

impl Run {
    /// A process that the program starts. `gets_a_text` says whether it gets a text that
    /// begins a turn.
    pub const fn start(sight: Sight, gets_a_text: bool) -> Self {
        Self {
            phase: Phase::Starts,
            has_events: false,
            turn: if gets_a_text { Turn::Runs } else { Turn::Over },
            sight,
            is_old: false,
        }
    }

    /// A process that runs already, and that the program did not start.
    pub const fn of_another_start() -> Self {
        Self {
            phase: Phase::Runs,
            has_events: false,
            turn: Turn::Unknown,
            sight: Sight {
                sees_an_end: false,
                needs_no_event: false,
            },
            is_old: false,
        }
    }

    /// What the agent does now. `is_at_a_prompt` says whether the agent reports a wait
    /// for the user.
    pub const fn states(self, is_at_a_prompt: bool) -> States {
        let by_event = self.state_by_event(is_at_a_prompt);
        let shown = match by_event {
            State::Working | State::Idle if self.is_old => State::Unknown,
            state => state,
        };
        States { shown, by_event }
    }

    const fn state_by_event(self, is_at_a_prompt: bool) -> State {
        let sees_the_turn =
            self.sight.sees_an_end && (self.has_events || self.sight.needs_no_event);
        match (self.phase, self.turn) {
            (Phase::Ended, _) => State::Ended,
            _ if is_at_a_prompt => State::Stuck,
            (Phase::Starts, _) => State::Starting,
            _ if !sees_the_turn => State::Unknown,
            (Phase::Runs, Turn::Runs) => State::Working,
            (Phase::Runs, Turn::Over) => State::Idle,
            (Phase::Runs, Turn::Unknown) => State::Unknown,
        }
    }

    /// Take an event of the process.
    pub const fn take(&mut self, event: Event) {
        self.has_events = true;
        self.is_old = false;
        let has_ended = matches!(self.phase, Phase::Ended);
        match event {
            Event::Ended => {
                self.phase = Phase::Ended;
                self.turn = Turn::Over;
                return;
            }
            // The user answers a prompt in the middle of a turn.
            Event::Prompt | Event::Tool | Event::NeedsUser => self.turn = Turn::Runs,
            Event::TurnEnded | Event::Interrupted => self.turn = Turn::Over,
            // Another conversation in the same process begins with no turn.
            Event::Started if has_ended || matches!(self.turn, Turn::Unknown) => {
                self.turn = Turn::Over;
            }
            // The agent can report these in the middle of a turn too.
            Event::Compacted if has_ended => return,
            Event::Started | Event::Compacted => {}
        }
        if has_ended {
            self.phase = Phase::Runs;
        }
    }

    /// Take the word of the agent that it waits no more. Its turn runs on.
    pub const fn end_a_wait(&mut self) {
        self.turn = Turn::Runs;
        self.is_old = false;
    }

    /// Mark the end of the process.
    pub const fn end(&mut self) {
        self.phase = Phase::Ended;
        self.turn = Turn::Over;
    }

    /// A process in this state, except at a prompt.
    #[cfg(test)]
    pub const fn in_the_state(state: State) -> Self {
        let sight = Sight {
            sees_an_end: !matches!(state, State::Unknown),
            needs_no_event: true,
        };
        let mut run = Self::start(sight, matches!(state, State::Working));
        run.phase = match state {
            State::Starting => Phase::Starts,
            State::Ended => Phase::Ended,
            _ => Phase::Runs,
        };
        run
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Sight = Sight {
        sees_an_end: true,
        needs_no_event: true,
    };

    fn started(sight: Sight, gets_a_text: bool) -> Run {
        Run {
            phase: Phase::Runs,
            ..Run::start(sight, gets_a_text)
        }
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn a_session_starts_until_its_start_succeeded() {
        for sight in [FULL, Sight::default()] {
            for gets_a_text in [true, false] {
                let run = Run::start(sight, gets_a_text);
                assert_eq!(run.states(false).by_event, State::Starting);
                // The agent can ask the user before that.
                assert_eq!(run.states(true).by_event, State::Stuck);
            }
        }
        let mut run = Run::start(FULL, true);
        run.end();
        assert_eq!(run.states(false).by_event, State::Ended);
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn the_first_text_begins_a_turn_with_no_event() {
        let mut run = started(FULL, true);
        assert_eq!(run.states(false).by_event, State::Working);
        assert_eq!(run.states(true).by_event, State::Stuck);
        run.take(Event::Started);
        assert_eq!(run.states(false).by_event, State::Working);
        run.take(Event::TurnEnded);
        assert_eq!(run.states(false).by_event, State::Idle);
        assert_eq!(started(FULL, false).states(false).by_event, State::Idle);
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn a_turn_whose_end_nobody_sees_is_unknown() {
        for gets_a_text in [true, false] {
            let mut blind = started(Sight::default(), gets_a_text);
            assert_eq!(blind.states(false).by_event, State::Unknown);
            for event in [Event::Started, Event::Prompt, Event::Tool, Event::TurnEnded] {
                blind.take(event);
                assert_eq!(blind.states(false).by_event, State::Unknown, "{event:?}");
            }
            assert_eq!(blind.states(true).by_event, State::Stuck);
            blind.take(Event::Ended);
            assert_eq!(blind.states(false).by_event, State::Ended);
        }
        // Only its events tell the turns of this one.
        let only_events = Sight {
            sees_an_end: true,
            needs_no_event: false,
        };
        let mut run = started(only_events, true);
        assert_eq!(run.states(false).by_event, State::Unknown);
        run.take(Event::Started);
        assert_eq!(run.states(false).by_event, State::Working);
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn a_process_of_another_start_is_unknown_until_an_event_tells_it() {
        let after = |event: Event| {
            let mut run = Run::of_another_start();
            run.sight = FULL;
            assert_eq!(run.states(false).by_event, State::Unknown);
            run.take(event);
            run.states(false).by_event
        };
        assert_eq!(after(Event::Compacted), State::Unknown);
        assert_eq!(after(Event::Started), State::Idle);
        assert_eq!(after(Event::TurnEnded), State::Idle);
        assert_eq!(after(Event::Prompt), State::Working);
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn an_old_state_is_unknown_only_on_the_screen() {
        let old = |state: State| {
            let mut run = Run::in_the_state(state);
            run.is_old = true;
            run
        };
        for by_event in [State::Working, State::Idle] {
            let shown = State::Unknown;
            assert_eq!(old(by_event).states(false), States { shown, by_event });
        }
        for state in [State::Starting, State::Ended, State::Unknown] {
            assert_eq!(old(state).states(false).shown, state);
        }
        assert_eq!(old(State::Working).states(true).shown, State::Stuck);
        // Each event tells the state again.
        for event in Event::ALL {
            let mut run = old(State::Working);
            run.take(event);
            let states = run.states(false);
            assert_eq!(states.shown, states.by_event, "{event:?}");
        }
        // So does a clear answer of the agent.
        let mut run = old(State::Idle);
        run.end_a_wait();
        assert_eq!(run.states(false).shown, State::Working);
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn each_event_says_what_the_agent_does_now() {
        use Event::{Compacted, Ended, Interrupted, NeedsUser, Prompt, Started, Tool, TurnEnded};
        let after = |gets_a_text: bool, events: &[Event]| {
            let mut run = started(FULL, gets_a_text);
            for event in events {
                run.take(*event);
            }
            run.states(events.last() == Some(&NeedsUser)).by_event
        };
        let (busy, idle) = (true, false);
        assert_eq!(after(busy, &[Started, Prompt]), State::Working);
        assert_eq!(after(busy, &[Started, Prompt, TurnEnded]), State::Idle);
        assert_eq!(after(idle, &[Started]), State::Idle);
        assert_eq!(after(idle, &[Tool]), State::Working);
        assert_eq!(after(busy, &[NeedsUser]), State::Stuck);
        for event in [Started, Prompt, Tool, Compacted] {
            let events = [NeedsUser, event];
            assert_eq!(after(idle, &events), State::Working, "{event:?}");
        }
        for end in [TurnEnded, Interrupted] {
            assert_eq!(after(busy, &[end]), State::Idle, "{end:?}");
            assert_eq!(after(idle, &[NeedsUser, end]), State::Idle, "{end:?}");
        }
        // The user can shorten the context between two turns.
        assert_eq!(after(idle, &[Compacted]), State::Idle);
        assert_eq!(after(busy, &[Ended]), State::Ended);
        assert_eq!(after(busy, &[Ended, Compacted]), State::Ended);
        // The agent starts another conversation in the same process.
        assert_eq!(after(busy, &[Ended, Started]), State::Idle);
    }
}
