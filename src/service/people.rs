//! Everybody who can send and get a message, as they are now.

use std::path::Path;

use super::by_hand::{ByHand, Profiles};
use super::event::SOCKET;
use super::focus::Target;
use super::{Caller, Service};
use crate::adapters::processes::{self, variable};
use crate::adapters::state::StateError;
use crate::domain::name::USER;
use crate::domain::party::{Party, PartyId};
use crate::domain::process::ProcessId;
use crate::domain::session::{Session, State, Superior};

pub struct People {
    pub sessions: Vec<Session>,
    pub by_hand: Vec<ByHand>,
}

/// What a way to an agent needs to know.
#[derive(Clone, Copy, Debug)]
pub struct Receiver<'a> {
    pub target: Target<'a>,
    /// The id of the agent in `agents.list`, where one entry has its profile.
    pub agent: Option<&'a str>,
    /// The profile of the agent, where only one counts.
    pub profile: Option<&'a str>,
    pub state: State,
    /// Whether an event of the agent arrived.
    pub has_events: bool,
    pub conversation: Option<&'a str>,
    /// The process of the agent, where one is known.
    pub process: Option<ProcessId>,
}

impl People {
    pub fn look(service: &Service) -> Result<Self, StateError> {
        let sessions = service.sessions.all()?;
        let by_hand = service.by_hand.look(service, &sessions);
        Ok(Self { sessions, by_hand })
    }

    /// Who calls. On the socket of the user, it is the agent around the process of
    /// the call, where one is. The result is `None` for an agent that this service
    /// does not know, because it is never the user.
    pub fn caller(&self, service: &Service, caller: &Caller, pid: Option<u32>) -> Option<Party> {
        let without_an_agent = if let Caller::Session(id) = caller {
            if let Some(session) = self.present(&PartyId::Session(id.clone())) {
                return Some(session);
            }
            // The session left the records, and its agent can still run.
            None
        } else {
            Some(Party::user())
        };
        let above = pid.map_or_else(Vec::new, processes::above);
        let profiles = Profiles::load(service);
        // A terminal can keep the variable of a session after its agent, so only an
        // agent and what stands above it tell something.
        let Some(agent) = above.iter().position(|one| profiles.is_an_agent(one)) else {
            return without_an_agent;
        };
        for process in &above[agent..] {
            let mut by_hand = self.by_hand.iter();
            if let Some(agent) = by_hand.find(|agent| agent.id == process.id()) {
                return Some(of_an_agent(agent));
            }
            if let Some(socket) = variable(process.pid, SOCKET) {
                let mut sessions = self.sessions.iter();
                let own =
                    sessions.find(|one| service.sessions.socket_of(one) == Path::new(&socket));
                if let Some(session) = own {
                    return Some(of_a_session(session));
                }
            }
        }
        None
    }

    /// The session or the agent with a name.
    pub fn find(&self, name: &str) -> Option<Party> {
        let mut sessions = self.sessions.iter();
        let session = sessions.find(|one| one.name.as_str() == name);
        session.map(of_a_session).or_else(|| {
            let mut agents = self.by_hand.iter();
            agents
                .find(|one| one.name.as_str() == name)
                .map(of_an_agent)
        })
    }

    /// As `find`, and the user by the word for them.
    pub fn find_with_the_user(&self, name: &str) -> Option<Party> {
        if name == USER {
            return Some(Party::user());
        }
        self.find(name)
    }

    pub fn names(&self) -> Vec<String> {
        let sessions = self.sessions.iter().map(|one| &one.name);
        let agents = self.by_hand.iter().map(|one| &one.name);
        sessions.chain(agents).map(ToString::to_string).collect()
    }

    fn present(&self, id: &PartyId) -> Option<Party> {
        match id {
            PartyId::Program => Some(Party::program()),
            PartyId::User => Some(Party::user()),
            PartyId::Session(_) => self.session(id).map(of_a_session),
            PartyId::ByHand(process) => {
                let mut agents = self.by_hand.iter();
                agents.find(|one| one.id == *process).map(of_an_agent)
            }
        }
    }

    /// A party with its present name and rank. One that is gone keeps the last ones.
    pub fn now(&self, party: &Party) -> Party {
        self.present(&party.id).unwrap_or_else(|| party.clone())
    }

    pub fn session(&self, id: &PartyId) -> Option<&Session> {
        let PartyId::Session(id) = id else {
            return None;
        };
        self.sessions.iter().find(|session| session.id == *id)
    }

    /// The direct superior of a session. An agent of the user stands under the user.
    pub fn direct_superior(&self, id: &PartyId) -> Option<Party> {
        match id {
            PartyId::ByHand(_) => Some(Party::user()),
            _ => match &self.session(id)?.superior {
                Superior::User => Some(Party::user()),
                Superior::Session(id) => self.present(&PartyId::Session(id.clone())),
            },
        }
    }

    /// Whether `one` is the direct superior of `other`.
    pub fn is_the_superior(&self, one: &PartyId, other: &PartyId) -> bool {
        let superior = self.direct_superior(other);
        superior.is_some_and(|superior| superior.id == *one)
    }

    pub fn receiver(&self, id: &PartyId) -> Option<Receiver<'_>> {
        if let Some(session) = self.session(id) {
            return Some(Receiver {
                target: Target::Session(session),
                agent: Some(&session.agent),
                profile: Some(session.profile()),
                state: session.state,
                has_events: session.has_events,
                conversation: session.conversation.as_deref(),
                process: session.process,
            });
        }
        let PartyId::ByHand(process) = id else {
            return None;
        };
        let agent = self.by_hand.iter().find(|one| one.id == *process)?;
        Some(Receiver {
            target: Target::ByHand(agent),
            agent: agent.entry.as_deref(),
            profile: agent.profile.as_deref(),
            state: agent.state,
            has_events: agent.has_events,
            conversation: agent.conversation.as_deref(),
            process: Some(agent.id),
        })
    }
}

pub fn of_a_session(session: &Session) -> Party {
    Party {
        id: PartyId::Session(session.id.clone()),
        name: session.name.to_string(),
        rank: Some(session.rank),
    }
}

fn of_an_agent(agent: &ByHand) -> Party {
    Party {
        id: PartyId::ByHand(agent.id),
        name: agent.name.to_string(),
        rank: None,
    }
}
