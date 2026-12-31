//! The soldiers that wait for the user, and what no event tells about them.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::task::spawn_blocking;
use tokio::time::sleep;

use super::Service;
use super::by_hand::{OwnAgents, Profiles};
use super::waits;
use crate::adapters::processes::{self, Processes};
use crate::adapters::{clock, files};
use crate::config::profile::{self, agent::Agent};
use crate::domain::conversation::{Form, Progress, progress};
use crate::domain::path_pattern::Below;
use crate::domain::process::ProcessId;
use crate::domain::run::Turn;
use crate::domain::soldier::{Soldier, SoldierId};
use crate::domain::wait::{Wait, WaitKind};

/// How often the service looks whether the agent of a waiting soldier ended.
const LOOK_AT_THE_ENDS: Duration = Duration::from_millis(500);

/// How often it looks at the conversation of a soldier that sent no event.
const LOOK_AT_THE_SILENT: Duration = Duration::from_secs(2);

/// How long an answer stays as it is before its turn counts as over.
const QUIET: Duration = Duration::from_secs(20);

/// The most bytes before the end of the first message. It stands at the start of a
/// file, and most files belong to another soldier.
const FIRST_MESSAGE: u64 = 1024 * 1024;

/// The most bytes that the first turn of a conversation can have.
const FIRST_TURN: u64 = 16 * 1024 * 1024;

/// Mark each soldier whose agent is gone. Such an agent can end with no last event.
pub async fn watch_the_ends(service: Rc<Service>) {
    // Each soldier with no agent at the last look.
    let mut alone: BTreeSet<SoldierId> = BTreeSet::new();
    loop {
        sleep(LOOK_AT_THE_ENDS).await;
        let is_open = |soldier: &&Soldier| soldier.is_live() && !soldier.is_given_up;
        for soldier in all(&service).iter().filter(is_open) {
            let agent = soldier.wait.as_ref().and_then(|wait| wait.process);
            let agent = agent.or(soldier.process);
            let Some(process) = agent.or(soldier.first) else {
                continue;
            };
            if processes::runs(process) {
                continue;
            }
            // Nobody saw the agent, so it can go on after the command that started it.
            let other = if agent.is_none() {
                let socket = service.soldiers.socket_of(soldier);
                let own = Profiles::load(&service).agents_of(&Processes::look(), &socket);
                match without_its_command(&own, &soldier.id, &mut alone) {
                    Rest::LookAgain => continue,
                    Rest::GoesOn(other) => Some(other),
                    Rest::IsGone => None,
                }
            } else {
                None
            };
            change(&service, &soldier.id, |now| {
                // A new agent of the soldier can report during the look.
                if now.process != soldier.process || now.first != soldier.first {
                    return;
                }
                if other.is_some() {
                    now.first = other;
                    return;
                }
                now.wait = None;
                now.stray = None;
                now.run.end();
            });
        }
    }
}

/// What stays of a soldier whose command ended before anybody saw its agent.
#[derive(Debug, PartialEq, Eq)]
enum Rest {
    LookAgain,
    /// This agent runs on.
    GoesOn(ProcessId),
    IsGone,
}

/// Only two looks with no gap tell that no agent runs. An agent has no name for a moment
/// while it starts another program.
fn without_its_command(own: &OwnAgents, id: &SoldierId, alone: &mut BTreeSet<SoldierId>) -> Rest {
    if let Some(oldest) = own.all.first() {
        alone.remove(id);
        return Rest::GoesOn(*oldest);
    }
    if own.has_a_gap || alone.insert(id.clone()) {
        return Rest::LookAgain;
    }
    alone.remove(id);
    Rest::IsGone
}

/// Find each soldier whose first turn is over with no event.
pub async fn watch_the_silent(service: Rc<Service>) {
    loop {
        sleep(LOOK_AT_THE_SILENT).await;
        for soldier in all(&service).iter().filter(|soldier| is_silent(soldier)) {
            let Some(search) = Search::of(&service, soldier) else {
                continue;
            };
            // A long conversation holds no other caller.
            let is_over = spawn_blocking(move || search.finds_the_end_of_a_turn()).await;
            if !is_over.unwrap_or(false) {
                continue;
            }
            let socket = service.soldiers.socket_of(soldier);
            let process = Profiles::load(&service).oldest_of(&socket);
            change(&service, &soldier.id, |soldier| {
                // An event can arrive during the search.
                if is_silent(soldier) {
                    // This turn is over, and no event tells the next one.
                    soldier.run.turn = Turn::Over;
                    soldier.wait = Some(Wait {
                        number: None,
                        kind: WaitKind::Events,
                        since: clock::now(),
                        process,
                    });
                }
            });
            waits::number_each(&service);
        }
    }
}

fn is_silent(soldier: &Soldier) -> bool {
    let is_open = soldier.is_live() && !soldier.is_given_up;
    !soldier.run.has_events && is_open && soldier.wait.is_none()
}

fn all(service: &Service) -> Vec<Soldier> {
    // The next command of a caller tells an error of the state.
    service.soldiers.all().unwrap_or_default()
}

fn change(service: &Service, id: &SoldierId, change: impl FnOnce(&mut Soldier)) {
    if let Err(failure) = service.soldiers.change(id, change) {
        tracing::error!("{}", failure.why);
    }
}

/// The search for the conversation of one soldier. The first message names the
/// scratch folder, so no other conversation has it.
struct Search {
    files: Below,
    form: Option<Form>,
    mark: String,
    /// No file of this conversation is older.
    since: SystemTime,
    /// Whether a turn is over when the file stays as it is.
    quiet_is_enough: bool,
}

impl Search {
    /// The search, or `None` where the agent reports no event or tells no file.
    fn of(service: &Service, soldier: &Soldier) -> Option<Self> {
        let loaded = profile::load::<Agent>(&service.folders, &soldier.profile)?;
        let profile = loaded.content.ok().filter(Agent::has_events)?;
        let home = service.folders.home.display().to_string();
        let scratch = service.folders.scratch(soldier.name.as_str());
        Some(Self {
            quiet_is_enough: profile.is_over_when_quiet(),
            files: Below::of(profile.conversation_files()?, "*", &home)?,
            form: profile.conversation_form(),
            // Without the marks, the folder of `one` stands in the one of `one-more`.
            mark: format!("`{}`", scratch.display()),
            since: UNIX_EPOCH + Duration::from_millis(soldier.id.time()),
        })
    }

    fn finds_the_end_of_a_turn(&self) -> bool {
        let found = files::find(&self.files, |file| {
            let changed = files::changed(file).filter(|time| *time >= self.since)?;
            let progress = |limit| {
                let text = files::read_start(file, limit).ok()?;
                let text = String::from_utf8_lossy(&text);
                Some(progress(&text, &self.mark, self.form.as_ref()))
            };
            if progress(FIRST_MESSAGE)? == Progress::NotHere {
                return None;
            }
            let progress = progress(FIRST_TURN)?;
            (progress != Progress::NotHere).then_some((progress, changed))
        });
        found.is_some_and(|(progress, changed)| match progress {
            Progress::IsOver => true,
            Progress::Answers => {
                let is_quiet = changed.elapsed().is_ok_and(|time| time >= QUIET);
                self.quiet_is_enough && is_quiet
            }
            Progress::NotHere | Progress::Waits => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};

    use super::*;
    use crate::domain::run::Run;
    use crate::domain::soldier::State;

    // VERIFIES agents:missing-events-are-found
    #[test]
    fn an_answer_that_stays_as_it_is_ends_the_turn() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("sessions");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("a-1.jsonl");
        let text = "{\"text\": \"Your folder is `/scratch/one`.\"}\n{\"text\": \"Yes.\"}\n";
        fs::write(&file, text).unwrap();
        let now = SystemTime::now();
        let written = |seconds: u64| {
            let file = File::options().append(true).open(&file).unwrap();
            file.set_modified(now - Duration::from_secs(seconds))
                .unwrap();
        };
        let search = |mark: &str, opened: u64, quiet_is_enough: bool| {
            let search = Search {
                files: Below {
                    folder: folder.display().to_string(),
                    names: vec!["*.jsonl".to_owned()],
                },
                form: None,
                mark: format!("`{mark}`"),
                since: now - Duration::from_secs(opened),
                quiet_is_enough,
            };
            search.finds_the_end_of_a_turn()
        };
        written(60);
        assert!(search("/scratch/one", 90, true));
        assert!(!search("/scratch/o", 90, true));
        // The file belongs to an earlier soldier with the same name.
        assert!(!search("/scratch/one", 30, true));
        // The agent can still work, and tells only the end of a turn.
        assert!(!search("/scratch/one", 90, false));
        written(2);
        assert!(!search("/scratch/one", 90, true));
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn only_two_whole_looks_tell_the_end_of_an_agent_that_nobody_saw() {
        let id = SoldierId("1".to_owned());
        let agent = ProcessId { pid: 7, started: 9 };
        let mut alone = BTreeSet::new();
        let mut look = |all: &[ProcessId], has_a_gap| {
            let all = all.to_vec();
            without_its_command(&OwnAgents { all, has_a_gap }, &id, &mut alone)
        };
        for _ in 0..3 {
            assert_eq!(look(&[], true), Rest::LookAgain);
        }
        assert_eq!(look(&[], false), Rest::LookAgain);
        assert_eq!(look(&[agent], true), Rest::GoesOn(agent));
        // The count starts again after an agent.
        assert_eq!(look(&[], false), Rest::LookAgain);
        assert_eq!(look(&[], true), Rest::LookAgain);
        assert_eq!(look(&[], false), Rest::IsGone);
    }

    // VERIFIES agents:missing-events-are-found
    #[test]
    fn only_a_soldier_with_no_event_is_silent() {
        let soldier = |state: State, has_events: bool| -> Soldier {
            let mut run = Run::in_the_state(state);
            run.has_events = has_events;
            serde_json::from_value(serde_json::json!({
                "id": "1", "name": "one", "rank": "worker", "superior": "user",
                "agent": "robin", "profile": "robin", "run": run, "dir": "/shop", "project": null,
                "scope": null, "generation": 1, "conversation": null,
                "conversations": [], "tab": null, "is_given_up": false,
                "instructions": { "order": null, "rules": [] },
            }))
            .unwrap()
        };
        assert!(is_silent(&soldier(State::Starting, false)));
        assert!(is_silent(&soldier(State::Unknown, false)));
        // An agent that reports no turn stays unknown.
        assert!(!is_silent(&soldier(State::Unknown, true)));
        assert!(!is_silent(&soldier(State::Ended, false)));
        let mut known = soldier(State::Working, false);
        known.wait = Some(Wait {
            number: Some(1),
            kind: WaitKind::Events,
            since: "2026-12-28T09:12:00Z".to_owned(),
            process: None,
        });
        assert!(!is_silent(&known));
    }
}
