//! The agents that the user started by hand. They stand under the user with no
//! rank, and the program keeps only their conversations after their end.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Service;
use super::event::{SOCKET, conversation};
use super::owners_by_hand::OwnersByHand;
use super::seen::Seen;
use super::waits::{Holder as Place, Numbered};
use crate::adapters::folders::Folders;
use crate::adapters::processes::{self, Process, Processes, folder, variable};
use crate::adapters::project::checkout_of;
use crate::adapters::{clock, files};
use crate::config::profile::{self, agent::Agent};
use crate::config::{Configuration, Context};
use crate::domain::enabled::Enabled;
use crate::domain::item::Item;
use crate::domain::name::{SessionName, of_an_agent_started_by_hand};
use crate::domain::own_conversation::Holder;
use crate::domain::owner_by_hand::Owner;
use crate::domain::path_pattern::Below;
use crate::domain::process::{
    Known, ProcessId, Program, Sender, agents_with, counting, is_inside_another,
};
use crate::domain::session::{Event, Session, State};
use crate::domain::wait::{Draft, Wait};

/// The name of an agent that several profiles fit.
const UNKNOWN: &str = "unknown";

/// The field of a profile with the programs of a running agent.
const PROCESS: &str = "process";

/// An agent that belongs to no session.
#[derive(Clone, Debug)]
pub struct ByHand {
    pub name: SessionName,
    pub id: ProcessId,
    /// The name of the agent, as the list of the sessions shows it.
    pub agent: String,
    /// The id of the one entry of `agents.list` with its profile.
    pub entry: Option<String>,
    /// The profile that says how to talk to it, or `None` where several ones count.
    pub profile: Option<String>,
    /// The profiles that count for its process.
    pub profiles: Vec<String>,
    pub state: State,
    pub wait: Option<Wait>,
    /// The unsent text that stops a message.
    pub draft: Option<Draft>,
    /// Whether an event of the agent arrived.
    pub has_events: bool,
    /// The id of the conversation, as its profile reads it.
    pub conversation: Option<String>,
    pub dir: PathBuf,
    pub project: Option<PathBuf>,
}

impl ByHand {
    /// Each enabled agent whose profile counts for this one.
    pub fn choices<'a>(&self, enabled: &'a [Enabled]) -> Vec<&'a Enabled> {
        let counts = |one: &&Enabled| self.profiles.iter().any(|own| own == one.profile());
        enabled.iter().filter(counts).collect()
    }
}

/// What the program knows about such an agent beside its process.
#[derive(Clone, Debug)]
struct Kept {
    name: SessionName,
    state: State,
    wait: Option<Wait>,
    draft: Option<Draft>,
    /// The process of the agent that sent its last event.
    sender: Option<ProcessId>,
}

/// The names and the events of these agents, as long as each one runs.
#[derive(Debug, Default)]
pub struct AllByHand(RefCell<BTreeMap<ProcessId, Kept>>);

/// The last programs that each profile named, as long as the service runs.
#[derive(Debug, Default)]
pub struct LastPrograms(RefCell<BTreeMap<String, Vec<String>>>);

impl LastPrograms {
    /// The programs of a profile. A mistake in its file makes no running agent the
    /// user, so without a readable `process` the last programs count, or else the
    /// shipped ones, or else the name of the profile.
    fn of_the_profile(
        &self,
        folders: &Folders,
        name: &str,
        right: Option<Vec<String>>,
    ) -> Vec<String> {
        let readable = right.or_else(|| profile::programs_in::<Agent>(folders, name, PROCESS));
        let mut last = self.0.borrow_mut();
        if let Some(programs) = readable {
            last.insert(name.to_owned(), programs.clone());
            return programs;
        }
        let last = last.get(name).cloned();
        last.or_else(|| profile::shipped_programs::<Agent>(name, PROCESS))
            .unwrap_or_else(|| vec![name.to_owned()])
    }
}

/// The programs of each profile, for a command that asks no service. A profile whose
/// `process` nobody can read counts as the shipped one with its name, or not at all.
pub fn readable_programs(folders: &Folders) -> Vec<Known> {
    let names = profile::names::<Agent>(folders).into_iter();
    let known = names.filter_map(|agent| {
        let process = profile::programs_in::<Agent>(folders, &agent, PROCESS)
            .or_else(|| profile::shipped_programs::<Agent>(&agent, PROCESS))?;
        Some(Known { agent, process })
    });
    known.collect()
}

/// The profiles as they are now.
pub struct Profiles {
    all: BTreeMap<String, Agent>,
    known: Vec<Known>,
    home: String,
    /// The profile of each entry of `agents.list`, behind its id.
    entries: Vec<(String, String)>,
    /// The agents that the service saw before.
    seen: Seen,
}

impl Profiles {
    pub fn load(service: &Service) -> Self {
        let folders = &service.folders;
        let names = profile::names::<Agent>(folders).into_iter();
        let mut all = BTreeMap::new();
        let mut known = Vec::new();
        for name in names {
            let Some(loaded) = profile::load::<Agent>(folders, &name) else {
                continue;
            };
            let right = loaded.content.ok();
            let process = right.as_ref().map(|profile| profile.process.clone());
            let process = service.programs.of_the_profile(folders, &name, process);
            known.push(Known {
                agent: name.clone(),
                process,
            });
            all.extend(right.map(|profile| (name, profile)));
        }
        let configuration = Configuration::load(folders, &Context::General).ok();
        let enabled = configuration.and_then(|all| all.agents()).into_iter();
        let entries = enabled.flatten().map(|one| {
            let profile = one.profile().to_owned();
            (one.id, profile)
        });
        Self {
            known,
            home: folders.home.display().to_string(),
            entries: entries.collect(),
            seen: service.seen.all(),
            all,
        }
    }

    /// The agents among the processes above one that `counts` accepts, from the
    /// innermost one.
    pub fn senders_above(&self, pid: u32, counts: impl Fn(&Process) -> bool) -> Vec<Sender> {
        let above = processes::above(pid).into_iter();
        let agents = above.filter(|one| self.is_an_agent(one) && counts(one));
        agents
            .map(|process| Sender {
                id: process.id(),
                parent: process.parent,
                program: Program::of(&process.command),
                profiles: self.profiles_of(&process),
            })
            .collect()
    }

    /// The agents among these processes that belong to the session with this socket.
    pub fn agents_of<'a>(
        &'a self,
        processes: &'a Processes,
        socket: &'a Path,
    ) -> impl Iterator<Item = &'a Process> {
        processes.all().filter(|one| self.is_one_of(one, socket))
    }

    /// The oldest running agent of the session with this socket.
    pub fn oldest_of(&self, socket: &Path) -> Option<ProcessId> {
        let processes = Processes::look();
        let own = self.agents_of(&processes, socket);
        own.min_by_key(|process| process.started).map(Process::id)
    }

    /// Whether a process is an agent of the session with this socket. Its command comes
    /// first, so the program opens the environment of no other process.
    pub fn is_one_of(&self, process: &Process, socket: &Path) -> bool {
        self.is_an_agent(process) && leads_to(process, socket)
    }

    pub fn is_an_agent(&self, process: &Process) -> bool {
        !self.profiles_of(process).is_empty()
    }

    /// Each profile that names the program of a process. An agent whose profile is
    /// gone keeps the last ones.
    fn profiles_of(&self, process: &Process) -> Vec<String> {
        let own = agents_with(&process.command, &self.known, &self.home);
        let own: Vec<String> = own.into_iter().map(str::to_owned).collect();
        if own.is_empty() {
            return self.seen.get(&process.id()).cloned().unwrap_or_default();
        }
        own
    }

    /// The profiles that count for a process.
    fn counting(&self, process: &Process, owners: &OwnersByHand) -> Vec<String> {
        counting(self.profiles_of(process), |agent| {
            let files = self.all.get(agent).and_then(Agent::conversation_files);
            let id = owners.present(process.id(), agent);
            let (Some(files), Some(id)) = (files, id) else {
                return false;
            };
            Below::of(files, &id, &self.home).is_some_and(|place| files::is_there(&place))
        })
    }

    /// The one entry of `agents.list` with a profile.
    fn entry_of(&self, profile: &str) -> Option<&str> {
        let mut own = self.entries.iter().filter(|(_, own)| own == profile);
        let (id, _) = own.next()?;
        own.next().is_none().then_some(id)
    }

    /// Each agent among these processes, with its profiles.
    fn agents_among(&self, processes: &Processes) -> Seen {
        let all = processes.all();
        let all = all.map(|process| (process.id(), self.profiles_of(process)));
        all.filter(|(_, profiles)| !profiles.is_empty()).collect()
    }
}

/// Whether the variable of a process names this socket.
pub fn leads_to(process: &Process, socket: &Path) -> bool {
    variable(process.pid, SOCKET).is_some_and(|own| Path::new(&own) == socket)
}

/// The one profile that counts, or `None` where the program cannot choose.
const fn only(counting: &[String]) -> Option<&String> {
    match counting {
        [profile] => Some(profile),
        _ => None,
    }
}

/// Whether a session of the records started an agent: its process is the agent, or one of
/// those above it.
fn is_of_a_session(process: &Process, above: &[&Process], sessions: &[Session]) -> bool {
    let mut line = std::iter::once(process).chain(above.iter().copied());
    line.any(|one| sessions.iter().any(|own| own.has_the_process(one.id())))
}

impl AllByHand {
    /// Look for the agents that run now. `sessions` holds the names in use.
    pub fn look(&self, service: &Service, sessions: &[Session]) -> Vec<ByHand> {
        let processes = Processes::look();
        self.look_among(&processes, &Profiles::load(service), service, sessions)
    }

    fn look_among(
        &self,
        processes: &Processes,
        profiles: &Profiles,
        service: &Service,
        sessions: &[Session],
    ) -> Vec<ByHand> {
        let agents = profiles.agents_among(processes);
        service.seen.take(&service.sessions, processes, agents);
        self.among(processes, profiles, &service.owners_by_hand, sessions)
    }

    fn among(
        &self,
        processes: &Processes,
        profiles: &Profiles,
        owners: &OwnersByHand,
        sessions: &[Session],
    ) -> Vec<ByHand> {
        let mut kept = self.0.borrow_mut();
        kept.retain(|id, _| {
            let process = processes.get(id.pid);
            process.is_some_and(|process| process.id() == *id)
        });
        let is_an_agent = |process: &Process| profiles.is_an_agent(process);
        let outer: Vec<&Process> = processes
            .all()
            .filter(|process| is_an_agent(process))
            .filter(|process| {
                let above = processes.above(process.pid);
                !is_of_a_session(process, &above, sessions) && !above.into_iter().any(&is_an_agent)
            })
            .collect();
        let mut found = Vec::new();
        for process in outer {
            // The process ended during the look.
            let Some(dir) = folder(process.pid) else {
                continue;
            };
            let counting = profiles.counting(process, owners);
            let profile = only(&counting).cloned();
            let entry = profile.as_ref().and_then(|own| profiles.entry_of(own));
            let entry = entry.map(str::to_owned);
            let agent = entry.as_ref().or(profile.as_ref());
            let agent = agent.map_or_else(|| UNKNOWN.to_owned(), String::clone);
            let checkout = checkout_of(&dir).ok().flatten();
            // Each worktree has the name of the main checkout.
            let project = checkout.and_then(|own| own.root(&[]));
            let is_in_use = |name: &str| {
                sessions.iter().any(|one| one.name.as_str() == name)
                    || kept.values().any(|one| one.name.as_str() == name)
            };
            let name = kept.get(&process.id()).map(|one| one.name.clone());
            let name = name.unwrap_or_else(|| {
                let place = project.as_deref().unwrap_or(&dir);
                let place = place.file_name().map(|name| name.to_string_lossy());
                of_an_agent_started_by_hand(place.as_deref(), is_in_use)
            });
            let own = kept.entry(process.id()).or_insert_with(|| Kept {
                name,
                state: State::Unknown,
                wait: None,
                draft: None,
                sender: None,
            });
            found.push(ByHand {
                name: own.name.clone(),
                id: process.id(),
                conversation: profile
                    .as_ref()
                    .and_then(|profile| owners.present(process.id(), profile)),
                agent,
                entry,
                profile,
                profiles: counting,
                state: own.state,
                wait: own.wait.clone(),
                draft: own.draft.clone(),
                has_events: own.sender.is_some(),
                dir,
                project,
            });
        }
        found
    }

    /// The agents that count, without this one. Each one that still runs comes first.
    pub fn holders(
        &self,
        service: &Service,
        own: Option<ProcessId>,
        counts: impl Fn(&Owner) -> bool,
    ) -> Vec<(Holder, Owner)> {
        let all = self.0.borrow();
        let owners = service.owners_by_hand.each(counts);
        let others = owners
            .into_iter()
            .filter(|(id, _)| id.is_none() || *id != own);
        let holders = others.map(|(id, owner)| {
            let kept = id.and_then(|id| all.get(&id));
            let holder = kept.map_or(Holder::Ended, |kept| Holder::Named(kept.name.to_string()));
            (holder, owner)
        });
        let (running, ended): (Vec<_>, Vec<_>) =
            holders.partition(|(holder, _)| *holder != Holder::Ended);
        running.into_iter().chain(ended).collect()
    }

    /// The first item with no number as it is with this one. It counts after
    /// [`Self::take_the_number`].
    pub fn numbered(&self, number: u64) -> Option<Numbered> {
        let all = self.0.borrow();
        let item = all.values().find_map(|kept| {
            let name = kept.name.as_str();
            let wait = kept.wait.clone().filter(|one| one.number.is_none());
            let wait = wait.and_then(|wait| {
                let number = Some(number);
                // Only a wait for a missing event names the agent, and this one sent an event.
                Item::stuck(name, UNKNOWN, &Wait { number, ..wait })
            });
            wait.or_else(|| {
                let draft = kept.draft.clone().filter(|one| one.number.is_none())?;
                let number = Some(number);
                Item::draft(name, &Draft { number, ..draft })
            })
        });
        item.map(|item| Numbered {
            item,
            holder: Place::ByHand,
            changes: Vec::new(),
        })
    }

    /// Give this number to an item where the state has it.
    pub fn take_the_number(&self, number: u64) {
        let mut all = self.0.borrow_mut();
        let free = all.values_mut().find_map(|kept| {
            let wait = kept.wait.as_mut().map(|wait| &mut wait.number);
            let draft = kept.draft.as_mut().map(|draft| &mut draft.number);
            wait.into_iter().chain(draft).find(|one| one.is_none())
        });
        if let Some(free) = free {
            *free = Some(number);
        }
    }

    /// The number of each item.
    pub fn numbers(&self) -> Vec<u64> {
        let all = self.0.borrow();
        let own = all.values().flat_map(|kept| {
            let wait = kept.wait.as_ref().and_then(|wait| wait.number);
            [wait, kept.draft.as_ref().and_then(|draft| draft.number)]
        });
        own.flatten().collect()
    }

    /// Change the unsent text of an agent that still runs.
    pub fn change_draft(&self, id: ProcessId, new: impl FnOnce(Option<&Draft>) -> Option<Draft>) {
        if let Some(kept) = self.0.borrow_mut().get_mut(&id) {
            kept.draft = new(kept.draft.as_ref());
        }
    }

    /// The agents whose input line holds a text that stops a message.
    pub fn with_a_draft(&self) -> Vec<ProcessId> {
        let all = self.0.borrow();
        let own = all.iter().filter(|(_, kept)| kept.draft.is_some());
        own.map(|(id, _)| *id).collect()
    }

    /// The agents that wait for the user.
    pub fn waiting(&self) -> Vec<(ProcessId, Wait)> {
        let all = self.0.borrow();
        let own = all
            .iter()
            .filter_map(|(id, kept)| Some((*id, kept.wait.clone()?)));
        own.collect()
    }

    /// End the wait with this number. `state` follows it.
    pub fn end_the_wait(&self, id: ProcessId, number: Option<u64>, state: State) {
        if let Some(kept) = self.0.borrow_mut().get_mut(&id)
            && kept.wait.as_ref().is_some_and(|wait| wait.number == number)
        {
            kept.wait = None;
            kept.state = state;
        }
    }

    /// Take an event of the agent above a process, whatever else the report says. The
    /// result is that agent, where the event counts.
    pub fn take(
        &self,
        service: &Service,
        sessions: &[Session],
        caller: u32,
        event: Event,
        report: &Value,
    ) -> Option<ProcessId> {
        let processes = Processes::look();
        let profiles = Profiles::load(service);
        let found = self.look_among(&processes, &profiles, service, sessions);
        let above = processes.above(caller);
        let agent = found
            .iter()
            .find(|agent| above.iter().any(|one| one.id() == agent.id));
        let agent = agent?;
        let senders = profiles.senders_above(caller, |_| true);
        let mut kept = self.0.borrow_mut();
        let own = kept.iter_mut().find(|(id, _)| **id == agent.id);
        let (_, own) = own?;
        let line = own.sender.map_or_else(Vec::new, processes::line_of);
        if is_inside_another(&senders, own.sender, &line) {
            return None;
        }
        own.sender = senders.first().map(|sender| sender.id).or(own.sender);
        let named = profiles.all.iter().filter_map(|(name, profile)| {
            let id = conversation(report, profile.conversation_field()?)?;
            Some((name.clone(), id))
        });
        let owners = &service.owners_by_hand;
        owners.take(&service.sessions, agent.id, named.collect());
        // The id can tell another agent.
        let process = processes.get(agent.id.pid);
        let now = process.map(|process| profiles.counting(process, owners));
        let now = now.as_deref().and_then(only);
        let now = now.and_then(|agent| profiles.all.get(agent));
        let told = now.and_then(|agent| agent.wait_in(event, report));
        own.wait = Wait::after(own.wait.as_ref(), event, told, |kind| Wait {
            number: None,
            kind,
            since: clock::now(),
            // An agent that ended is in no list.
            process: None,
        });
        if own.wait.is_some() {
            own.state = State::Stuck;
            return Some(agent.id);
        }
        own.state = match own.state.after(event, now.is_some_and(Agent::tells_turns)) {
            // The process runs on, and can start another conversation.
            State::Ended => State::Unknown,
            state => state,
        };
        Some(agent.id)
    }
}

/// The agents of one project.
pub fn of_the_project<'a>(all: &'a [ByHand], project: &Path) -> Vec<&'a ByHand> {
    let own = |agent: &&ByHand| agent.project.as_deref() == Some(project);
    all.iter().filter(own).collect()
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    // VERIFIES chain:unknown-session-stands-under-user
    #[test]
    fn a_later_process_with_the_same_id_is_another_agent() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("shop");
        std::fs::create_dir(&dir).unwrap();
        let mut child = Command::new("sleep")
            .arg("600")
            .current_dir(&dir)
            .spawn()
            .unwrap();
        let profiles = Profiles {
            all: BTreeMap::new(),
            known: vec![Known {
                agent: "heron".to_owned(),
                process: vec!["heron".to_owned()],
            }],
            home: String::new(),
            entries: Vec::new(),
            seen: Seen::new(),
        };
        let (all, owners) = (AllByHand::default(), OwnersByHand::default());
        let look = |started: u64| {
            let process = Process {
                pid: child.id(),
                parent: 0,
                started,
                command: vec!["heron".to_owned()],
            };
            let found = all.among(&Processes::of([process]), &profiles, &owners, &[]);
            (found[0].name.to_string(), found[0].state)
        };
        let first = look(1);
        for kept in all.0.borrow_mut().values_mut() {
            kept.state = State::Working;
        }
        let again = look(1);
        // The first process ended, and its id and its name are free.
        let other = look(2);
        child.kill().unwrap();
        child.wait().unwrap();
        let name = "agent-shop".to_owned();
        assert_eq!(first, (name.clone(), State::Unknown));
        assert_eq!(again, (name.clone(), State::Working));
        assert_eq!(other, (name, State::Unknown));
    }

    // VERIFIES agents:profile-adds-an-agent
    #[test]
    fn an_agent_that_was_seen_needs_no_profile() {
        let process = |started| Process {
            pid: 7,
            parent: 0,
            started,
            command: vec!["heron".to_owned()],
        };
        let mut profiles = Profiles {
            all: BTreeMap::new(),
            known: Vec::new(),
            home: String::new(),
            entries: Vec::new(),
            seen: Seen::from([(process(1).id(), vec!["heron".to_owned()])]),
        };
        assert!(profiles.is_an_agent(&process(1)));
        // The id belongs to another process now.
        assert!(!profiles.is_an_agent(&process(2)));
        // A present profile goes before the last ones.
        profiles.known.push(Known {
            agent: "ibis".to_owned(),
            process: vec!["heron".to_owned()],
        });
        assert_eq!(profiles.profiles_of(&process(1)), ["ibis"]);
    }
}
