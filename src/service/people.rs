//! Everybody who can send and get a message, as they are now.

use super::by_hand::{ByHand, Profiles};
use super::focus::Target;
use super::{Caller, Service, started};
use crate::adapters::processes::{self, Line, Process};
use crate::adapters::state::StateError;
use crate::domain::name::USER;
use crate::domain::party::{Party, PartyId};
use crate::domain::process::ProcessId;
use crate::domain::soldier::{Soldier, SoldierId, State, Superior};

pub struct People {
    pub soldiers: Vec<Soldier>,
    pub by_hand: Vec<ByHand>,
}

/// Why nobody knows who calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoCaller {
    /// It is an agent that this service does not know.
    Unknown,
    /// The look at a process above the call failed for this cause. It is a call of nobody.
    Unclear(String),
}

/// Refuse a call of nobody. It asks for no state, because a service that cannot look at a
/// process possibly cannot read a file either.
pub fn must_be_somebody(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
) -> Result<(), NoCaller> {
    // A call on the socket of a soldier is one of this soldier.
    if matches!(caller, Caller::Soldier(_)) {
        return Ok(());
    }
    let above = pid.map_or_default(processes::above);
    if above.cut.is_none() {
        return Ok(());
    }
    let profiles = Profiles::load(service);
    nearest_agent(&above, |one| profiles.is_an_agent(one)).map(drop)
}

/// The place of the nearest agent in a line. With none below a failed look, it is a call
/// of nobody.
fn nearest_agent(
    above: &Line,
    is_an_agent: impl Fn(&Process) -> bool,
) -> Result<Option<usize>, NoCaller> {
    let nearest = above.all.iter().position(is_an_agent);
    match &above.cut {
        Some(cause) if nearest.is_none() => Err(NoCaller::Unclear(cause.clone())),
        _ => Ok(nearest),
    }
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
    pub conversation: Option<&'a str>,
    /// The process of the agent, where one is known.
    pub process: Option<ProcessId>,
}

impl People {
    pub fn look(service: &Service) -> Result<Self, StateError> {
        let soldiers = started::soldiers(service)?;
        let by_hand = service.by_hand.look(service, &soldiers);
        Ok(Self { soldiers, by_hand })
    }

    /// Who calls. On the socket of the user, it is the agent around the process of
    /// the call, where one is. An agent that this service does not know is never the
    /// user.
    pub fn caller(
        &self,
        service: &Service,
        caller: &Caller,
        pid: Option<u32>,
    ) -> Result<Party, NoCaller> {
        let without_an_agent = if let Caller::Soldier(id) = caller {
            if let Some(soldier) = self.present(&PartyId::Soldier(id.clone())) {
                return Ok(soldier);
            }
            // The soldier left the records, and its agent can still run.
            Err(NoCaller::Unknown)
        } else {
            Ok(Party::user())
        };
        let above = pid.map_or_default(processes::above);
        let profiles = Profiles::load(service);
        // Only an agent and what stands above it tell something.
        let agent = match nearest_agent(&above, |one| profiles.is_an_agent(one)) {
            Ok(Some(agent)) => agent,
            Err(cause) if matches!(caller, Caller::User) => return Err(cause),
            _ => return without_an_agent,
        };
        for process in &above.all[agent..] {
            let mut by_hand = self.by_hand.iter();
            if let Some(agent) = by_hand.find(|agent| agent.id == process.id()) {
                return Ok(of_an_agent(agent));
            }
            let mut soldiers = self.soldiers.iter();
            if let Some(soldier) = soldiers.find(|one| one.has_the_process(process.id())) {
                return Ok(of_a_soldier(soldier));
            }
        }
        // A known one can stand above the failed look.
        match above.cut {
            Some(cause) if matches!(caller, Caller::User) => Err(NoCaller::Unclear(cause)),
            _ => Err(NoCaller::Unknown),
        }
    }

    /// The soldier or the agent with a name.
    pub fn find(&self, name: &str) -> Option<Party> {
        let mut soldiers = self.soldiers.iter();
        let soldier = soldiers.find(|one| one.name.as_str() == name);
        soldier.map(of_a_soldier).or_else(|| {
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
        let soldiers = self.soldiers.iter().map(|one| &one.name);
        let agents = self.by_hand.iter().map(|one| &one.name);
        soldiers.chain(agents).map(ToString::to_string).collect()
    }

    fn present(&self, id: &PartyId) -> Option<Party> {
        match id {
            PartyId::Program => Some(Party::program()),
            PartyId::User => Some(Party::user()),
            PartyId::Nobody => Some(Party::nobody()),
            PartyId::Soldier(_) => self.soldier(id).map(of_a_soldier),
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

    /// The party of a soldier that is still in the records.
    pub fn now_of(&self, id: &SoldierId) -> Option<Party> {
        self.present(&PartyId::Soldier(id.clone()))
    }

    pub fn soldier(&self, id: &PartyId) -> Option<&Soldier> {
        let PartyId::Soldier(id) = id else {
            return None;
        };
        self.soldiers.iter().find(|soldier| soldier.id == *id)
    }

    /// The direct superior of a soldier. An agent of the user stands under the user.
    pub fn direct_superior(&self, id: &PartyId) -> Option<Party> {
        match id {
            PartyId::ByHand(_) => Some(Party::user()),
            _ => match &self.soldier(id)?.superior {
                Superior::User => Some(Party::user()),
                Superior::Soldier(id) => self.present(&PartyId::Soldier(id.clone())),
            },
        }
    }

    /// Whether `one` is the direct superior of `other`.
    pub fn is_the_superior(&self, one: &PartyId, other: &PartyId) -> bool {
        let superior = self.direct_superior(other);
        superior.is_some_and(|superior| superior.id == *one)
    }

    pub fn receiver(&self, id: &PartyId) -> Option<Receiver<'_>> {
        if let Some(soldier) = self.soldier(id) {
            return Some(Receiver {
                target: Target::Soldier(soldier),
                agent: Some(&soldier.agent),
                profile: Some(&soldier.profile),
                state: soldier.state(),
                conversation: soldier.conversation.as_deref(),
                process: soldier.process,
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
            state: agent.states.by_event,
            conversation: agent.conversation.as_deref(),
            process: Some(agent.id),
        })
    }
}

pub fn of_a_soldier(soldier: &Soldier) -> Party {
    Party {
        id: PartyId::Soldier(soldier.id.clone()),
        name: soldier.name.to_string(),
        rank: Some(soldier.rank),
    }
}

fn of_an_agent(agent: &ByHand) -> Party {
    Party {
        id: PartyId::ByHand(agent.id),
        name: agent.name.to_string(),
        rank: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES chain:caller-is-soldier-or-user
    #[test]
    fn only_a_failed_look_with_no_agent_below_it_makes_nobody() {
        let process = |pid, name: &str| Process {
            pid,
            parent: pid - 1,
            started: 7,
            command: vec![name.to_owned()],
        };
        let find = |names: &[&str], cut: Option<&str>| {
            let above = Line {
                all: (2..)
                    .zip(names)
                    .map(|(pid, name)| process(pid, name))
                    .collect(),
                cut: cut.map(str::to_owned),
            };
            nearest_agent(&above, |one| one.command == ["heron"])
        };
        let cause = "Too many open files";
        let nobody = Err(NoCaller::Unclear(cause.to_owned()));
        assert_eq!(find(&["sh", "make"], Some(cause)), nobody);
        assert_eq!(find(&[], Some(cause)), nobody);
        // The agent stands below the failed look.
        assert_eq!(find(&["sh", "heron"], Some(cause)), Ok(Some(1)));
        assert_eq!(find(&["sh", "make"], None), Ok(None));
    }
}
