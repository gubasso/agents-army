//! The agents that the user started by hand. They stand under the user with no
//! rank, and the program keeps only their conversations after their end.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Service;
use super::event::{SOCKET, conversation};
use super::owners_by_hand::OwnersByHand;
use super::runs_by_hand::RunsByHand;
use super::seen::Seen;
use super::soldiers::Soldiers;
use super::waits::{Holder as Place, Numbered};
use crate::adapters::folders::Folders;
use crate::adapters::processes::{self, Line, Process, Processes, folder, variable};
use crate::adapters::project::checkout_of;
use crate::adapters::{clock, files};
use crate::config::profile::{self, agent::Agent};
use crate::config::{Configuration, Context};
use crate::domain::enabled::Enabled;
use crate::domain::item::Item;
use crate::domain::name::{SoldierName, of_an_agent_started_by_hand};
use crate::domain::own_conversation::Holder;
use crate::domain::owner_by_hand::Owner;
use crate::domain::path_pattern::Below;
use crate::domain::process::{
    Known, ProcessId, Program, Sender, agents_with, counting, is_inside_another,
};
use crate::domain::run::{Run, Sight, States};
use crate::domain::soldier::{Event, Soldier};
use crate::domain::wait::Wait;

/// The name of an agent that several profiles fit.
const UNKNOWN: &str = "unknown";

/// The field of a profile with the programs of a running agent.
const PROCESS: &str = "process";

/// An agent that belongs to no soldier.
#[derive(Clone, Debug)]
pub struct ByHand {
    pub name: SoldierName,
    pub id: ProcessId,
    /// The name of the agent, as the list of the soldiers shows it.
    pub agent: String,
    /// The id of the one entry of `agents.list` with its profile.
    pub entry: Option<String>,
    /// The profile that says how to talk to it, or `None` where several ones count.
    pub profile: Option<String>,
    /// The profiles that count for its process.
    pub profiles: Vec<String>,
    pub states: States,
    pub wait: Option<Wait>,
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
    name: SoldierName,
    run: Run,
    wait: Option<Wait>,
    /// The process of the agent that sent its last event.
    sender: Option<ProcessId>,
    /// The agent as the last look found it.
    last: Option<ByHand>,
}

impl Kept {
    fn states(&self) -> States {
        let is_at_a_prompt = self.wait.as_ref().is_some_and(Wait::is_at_a_prompt);
        self.run.states(is_at_a_prompt)
    }
}

/// The names and the events of these agents, as long as each one runs.
#[derive(Debug, Default)]
pub struct AllByHand {
    all: RefCell<BTreeMap<ProcessId, Kept>>,
    runs: RunsByHand,
}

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
    pub fn senders_among(
        &self,
        above: &Line,
        counts: impl Fn(&Process) -> io::Result<bool>,
    ) -> Senders {
        let mut found = Senders {
            all: Vec::new(),
            is_cut: above.cut.is_some(),
        };
        for process in above.all.iter().filter(|one| self.is_an_agent(one)) {
            match counts(process) {
                Ok(true) => found.all.push(Sender {
                    id: process.id(),
                    parent: process.parent,
                    program: Program::of(&process.command),
                    profiles: self.profiles_of(process),
                }),
                Ok(false) => {}
                Err(_) => found.is_cut = true,
            }
        }
        found
    }

    /// The agents among these processes that belong to the soldier with this socket. The
    /// command of a process comes first, so the program opens the environment of no other
    /// process.
    pub fn agents_of(&self, processes: &Processes, socket: &Path) -> OwnAgents {
        let mut found = OwnAgents {
            all: Vec::new(),
            has_a_gap: processes.has_a_gap(),
        };
        for process in processes.all().filter(|one| self.is_an_agent(one)) {
            match leads_to(process, socket) {
                Ok(true) => found.all.push(process.id()),
                Ok(false) => {}
                Err(_) => found.has_a_gap = true,
            }
        }
        found.all.sort_by_key(|id| id.started);
        found
    }

    /// The oldest running agent of the soldier with this socket.
    pub fn oldest_of(&self, socket: &Path) -> Option<ProcessId> {
        let own = self.agents_of(&Processes::look(), socket);
        own.all.first().copied()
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
pub fn leads_to(process: &Process, socket: &Path) -> io::Result<bool> {
    let own = variable(process.pid, SOCKET)?;
    Ok(own.is_some_and(|own| Path::new(&own) == socket))
}

/// The agents above a process, from the innermost one.
pub struct Senders {
    pub all: Vec<Sender>,
    /// Whether a look failed, so that one can be missing.
    pub is_cut: bool,
}

/// The running agents of one soldier, from the oldest one.
#[derive(Debug, Default)]
pub struct OwnAgents {
    pub all: Vec<ProcessId>,
    /// Whether a look failed, so that one can be missing.
    pub has_a_gap: bool,
}

/// The one profile that counts, or `None` where the program cannot choose.
const fn only(counting: &[String]) -> Option<&String> {
    match counting {
        [profile] => Some(profile),
        _ => None,
    }
}

/// Whether a soldier of the records started an agent: its process is the agent, or one of
/// those above it.
fn is_of_a_soldier(process: &Process, above: &[Process], soldiers: &[Soldier]) -> bool {
    let mut line = std::iter::once(process).chain(above);
    line.any(|one| soldiers.iter().any(|own| own.has_the_process(one.id())))
}

impl AllByHand {
    pub fn load(soldiers: &Soldiers) -> Self {
        Self {
            all: RefCell::default(),
            runs: RunsByHand::load(soldiers),
        }
    }

    /// Look for the agents that run now. `soldiers` holds the names in use.
    pub fn look(&self, service: &Service, soldiers: &[Soldier]) -> Vec<ByHand> {
        let processes = Processes::look();
        self.look_among(&processes, &Profiles::load(service), service, soldiers)
    }

    fn look_among(
        &self,
        processes: &Processes,
        profiles: &Profiles,
        service: &Service,
        soldiers: &[Soldier],
    ) -> Vec<ByHand> {
        let agents = profiles.agents_among(processes);
        service.seen.take(&service.soldiers, processes, agents);
        let runs = |id| processes.has(id);
        self.runs.forget(&service.soldiers, runs);
        self.among(processes, profiles, &service.owners_by_hand, soldiers)
    }

    fn among(
        &self,
        processes: &Processes,
        profiles: &Profiles,
        owners: &OwnersByHand,
        soldiers: &[Soldier],
    ) -> Vec<ByHand> {
        let mut kept = self.all.borrow_mut();
        kept.retain(|id, _| processes.has(*id));
        let is_an_agent = |process: &Process| profiles.is_an_agent(process);
        let outer: Vec<&Process> = processes
            .all()
            .filter(|process| is_an_agent(process))
            .filter(|process| {
                let above = processes.above(process.pid);
                // Where nobody can tell what stands above, only an agent that is known
                // already is one of the user.
                let is_known =
                    || kept.contains_key(&process.id()) || self.runs.of(process.id()).is_some();
                (above.cut.is_none() || is_known())
                    && !is_of_a_soldier(process, &above.all, soldiers)
                    && !above.all.iter().any(&is_an_agent)
            })
            .collect();
        let mut found = Vec::new();
        for process in outer {
            // The process ended during the look, or nobody can read its folder.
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
                soldiers.iter().any(|one| one.name.as_str() == name)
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
                run: self
                    .runs
                    .of(process.id())
                    .unwrap_or_else(Run::of_another_start),
                wait: None,
                sender: None,
                last: None,
            });
            let agent = ByHand {
                name: own.name.clone(),
                id: process.id(),
                conversation: profile
                    .as_ref()
                    .and_then(|profile| owners.present(process.id(), profile)),
                agent,
                entry,
                profile,
                profiles: counting,
                states: own.states(),
                wait: own.wait.clone(),
                dir,
                project,
            };
            own.last = Some(agent.clone());
            found.push(agent);
        }
        // A look at one that still runs can fail.
        let is_missing = |id: &ProcessId| {
            let process = processes.get(id.pid);
            process.is_none_or(|process| folder(process.pid).is_none())
        };
        let missing = kept
            .iter()
            .filter(|(id, _)| is_missing(id) && processes::runs(**id));
        // An event can have come after the last look.
        found.extend(missing.filter_map(|(_, own)| {
            Some(ByHand {
                states: own.states(),
                wait: own.wait.clone(),
                ..own.last.clone()?
            })
        }));
        found
    }

    /// The agents that count, without this one. Each one that still runs comes first.
    pub fn holders(
        &self,
        service: &Service,
        own: Option<ProcessId>,
        counts: impl Fn(&Owner) -> bool,
    ) -> Vec<(Holder, Owner)> {
        let all = self.all.borrow();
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
        let all = self.all.borrow();
        let item = all.values().find_map(|kept| {
            let name = kept.name.as_str();
            let wait = kept.wait.clone().filter(|one| one.number.is_none());
            wait.and_then(|wait| {
                let number = Some(number);
                // Only a wait for a missing event names the agent, and this one sent an event.
                Item::stuck(name, UNKNOWN, &Wait { number, ..wait })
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
        let mut all = self.all.borrow_mut();
        let free = all.values_mut().find_map(|kept| {
            let wait = kept.wait.as_mut().map(|wait| &mut wait.number);
            wait.filter(|one| one.is_none())
        });
        if let Some(free) = free {
            *free = Some(number);
        }
    }

    /// The number of each item.
    pub fn numbers(&self) -> Vec<u64> {
        let all = self.all.borrow();
        let waits = all.values().filter_map(|kept| kept.wait.as_ref());
        waits.filter_map(|wait| wait.number).collect()
    }

    /// The agents that wait for the user.
    pub fn waiting(&self) -> Vec<(ProcessId, Wait)> {
        let all = self.all.borrow();
        let own = all
            .iter()
            .filter_map(|(id, kept)| Some((*id, kept.wait.clone()?)));
        own.collect()
    }

    /// End the wait with this number. The turn of the agent runs on.
    pub fn end_the_wait(&self, service: &Service, id: ProcessId, number: Option<u64>) {
        if let Some(kept) = self.all.borrow_mut().get_mut(&id)
            && kept.wait.as_ref().is_some_and(|wait| wait.number == number)
        {
            kept.wait = None;
            kept.run.end_a_wait();
            self.runs.keep(&service.soldiers, id, kept.run);
        }
    }

    /// Take an event of the agent above a process, whatever else the report says. The
    /// result is that agent, where the event counts.
    pub fn take(
        &self,
        service: &Service,
        soldiers: &[Soldier],
        caller: u32,
        event: Event,
        report: &Value,
    ) -> Option<ProcessId> {
        let processes = Processes::look();
        let profiles = Profiles::load(service);
        let found = self.look_among(&processes, &profiles, service, soldiers);
        let above = processes.above(caller);
        let agent = found
            .iter()
            .find(|agent| above.all.iter().any(|one| one.id() == agent.id));
        let agent = agent?;
        let senders = profiles.senders_among(&above, |_| Ok(true)).all;
        let mut kept = self.all.borrow_mut();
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
        owners.take(&service.soldiers, agent.id, named.collect());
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
        if event == Event::Ended {
            // The process runs on, and can start another conversation.
            own.run = Run::of_another_start();
        } else {
            own.run.take(event);
        }
        own.run.sight = now.map_or_else(Sight::default, Agent::sight);
        self.runs.keep(&service.soldiers, agent.id, own.run);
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
    use crate::domain::soldier::State;

    // VERIFIES chain:unknown-soldier-stands-under-user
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
            (found[0].name.to_string(), found[0].states.shown)
        };
        let first = look(1);
        for kept in all.all.borrow_mut().values_mut() {
            kept.run = Run::in_the_state(State::Working);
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

    /// A process of this test, which runs in a folder of its own.
    struct Running {
        child: std::process::Child,
        _dir: tempfile::TempDir,
    }

    impl Running {
        fn start() -> Self {
            let root = tempfile::tempdir().unwrap();
            let mut command = Command::new("sleep");
            let child = command.arg("600").current_dir(root.path()).spawn().unwrap();
            Self { child, _dir: root }
        }

        fn process(&self, parent: u32, name: &str) -> Process {
            Process {
                parent,
                command: vec![name.to_owned()],
                ..processes::read(self.child.id()).unwrap()
            }
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.child.kill().unwrap();
            self.child.wait().unwrap();
        }
    }

    fn herons() -> Profiles {
        Profiles {
            all: BTreeMap::new(),
            known: vec![Known {
                agent: "heron".to_owned(),
                process: vec!["heron".to_owned()],
            }],
            home: String::new(),
            entries: Vec::new(),
            seen: Seen::new(),
        }
    }

    // VERIFIES agents:event-counts-for-its-own-soldier
    #[test]
    fn a_failed_look_can_hide_a_sender() {
        let process = Process {
            pid: 7,
            parent: 1,
            started: 1,
            command: vec!["heron".to_owned()],
        };
        let line = |cut: Option<&str>| Line {
            all: vec![process.clone()],
            cut: cut.map(str::to_owned),
        };
        let look = |cut: Option<&str>, counts: io::Result<bool>| {
            let counts = RefCell::new(Some(counts));
            let found = herons().senders_among(&line(cut), |_| counts.take().unwrap());
            (found.all.len(), found.is_cut)
        };
        assert_eq!(look(None, Ok(true)), (1, false));
        assert_eq!(look(None, Ok(false)), (0, false));
        // One more can stand above the place of the cut.
        assert_eq!(look(Some("no memory"), Ok(true)), (1, true));
        assert_eq!(look(Some("no memory"), Ok(false)), (0, true));
        // Nobody knows whether this one counts.
        assert_eq!(look(None, Err(io::Error::other("no memory"))), (0, true));
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn an_agent_stays_after_a_failed_look_with_its_last_event() {
        let running = Running::start();
        let process = running.process(0, "heron");
        let (all, owners) = (AllByHand::default(), OwnersByHand::default());
        let look = |processes: &Processes| all.among(processes, &herons(), &owners, &[]);
        let known = Processes::of([process.clone()]);
        assert_eq!(look(&known)[0].states.shown, State::Unknown);
        for kept in all.all.borrow_mut().values_mut() {
            kept.run = Run::in_the_state(State::Working);
        }
        let found = look(&known.with_a_gap(process.pid));
        assert_eq!((found.len(), found[0].states.shown), (1, State::Working));
        assert_eq!(found[0].id, process.id());
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn an_agent_below_a_failed_look_is_no_new_one_of_the_user() {
        let running = Running::start();
        let process = running.process(7, "heron");
        let shell = |parent| Process {
            pid: 7,
            parent,
            started: 3,
            command: vec!["sh".to_owned()],
        };
        let (all, owners) = (AllByHand::default(), OwnersByHand::default());
        let known = || Processes::of([process.clone(), shell(0)]);
        let count = |processes: &Processes| {
            let found = all.among(processes, &herons(), &owners, &[]);
            found.len()
        };
        // Nobody can tell whether the agent of a soldier stands above it.
        assert_eq!(count(&known().with_a_gap(7)), 0);
        assert_eq!(count(&known()), 1);
        // It is known now.
        assert_eq!(count(&known().with_a_gap(7)), 1);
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
