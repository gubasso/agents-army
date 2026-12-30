//! The sessions that wait for the user, and what no event tells about them.

use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::task::spawn_blocking;
use tokio::time::sleep;

use super::Service;
use super::by_hand::Profiles;
use super::records::write;
use crate::adapters::state::{Change, StateError};
use crate::adapters::{clock, files, processes};
use crate::config::profile::{self, agent::Agent};
use crate::domain::conversation::{Form, Progress, progress};
use crate::domain::path_pattern::Below;
use crate::domain::session::{Session, SessionId, State};
use crate::domain::wait::{Wait, WaitKind};

/// The file of the state with the number of the last wait.
pub const NUMBERS: &str = "waits.json";

/// How often the service looks whether the agent of a waiting session ended.
const LOOK_AT_THE_ENDS: Duration = Duration::from_millis(500);

/// How often it looks at the conversation of a session that sent no event.
const LOOK_AT_THE_SILENT: Duration = Duration::from_secs(2);

/// How long an answer stays as it is before its turn counts as over.
const QUIET: Duration = Duration::from_secs(20);

/// The most bytes before the end of the first message. It stands at the start of a
/// file, and most files belong to another session.
const FIRST_MESSAGE: u64 = 1024 * 1024;

/// The most bytes that the first turn of a conversation can have.
const FIRST_TURN: u64 = 16 * 1024 * 1024;

/// A number that no wait had before.
pub fn next_number(service: &Service) -> u64 {
    let (next, kept) = new_numbers(service);
    let kept = kept(next).and_then(|changes| service.sessions.commit(&changes));
    if let Err(error) = kept {
        tracing::error!("the number of a wait was not kept: {error}");
    }
    next
}

/// The first number that no wait had before, and the changes that keep the last number
/// that the caller takes.
pub fn new_numbers(service: &Service) -> (u64, impl Fn(u64) -> Result<Vec<Change>, StateError>) {
    let (first, is_kept) = match service.sessions.read::<u64>(NUMBERS) {
        Ok(last) => (last.unwrap_or(0) + 1, true),
        // The file stays as it is. The time gives a number that no other wait has.
        Err(error) => {
            tracing::error!("{error}");
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            let now = now.map_or(0, |time| u64::try_from(time.as_micros()).unwrap_or(0));
            (now, false)
        }
    };
    let changes = move |last: u64| {
        let change = is_kept.then(|| write(NUMBERS.into(), &last));
        change.into_iter().collect()
    };
    (first, changes)
}

/// Mark each session whose agent is gone. Such an agent can end with no last event.
pub async fn watch_the_ends(service: Rc<Service>) {
    loop {
        sleep(LOOK_AT_THE_ENDS).await;
        let is_gone = |session: &Session| {
            let of_the_wait = session.wait.as_ref().and_then(|wait| wait.process);
            let process = of_the_wait.or(session.process);
            let is_open = session.state != State::Ended && !session.is_given_up;
            is_open && process.is_some_and(|process| !processes::runs(process))
        };
        for session in all(&service).iter().filter(|one| is_gone(one)) {
            change(&service, &session.id, |now| {
                // A new agent of the session can report during the look.
                if now.process != session.process {
                    return;
                }
                now.wait = None;
                now.draft = None;
                now.state = State::Ended;
            });
        }
    }
}

/// Find each session whose first turn is over with no event.
pub async fn watch_the_silent(service: Rc<Service>) {
    loop {
        sleep(LOOK_AT_THE_SILENT).await;
        for session in all(&service).iter().filter(|session| is_silent(session)) {
            let Some(search) = Search::of(&service, session) else {
                continue;
            };
            // A long conversation holds no other caller.
            let is_over = spawn_blocking(move || search.finds_the_end_of_a_turn()).await;
            if !is_over.unwrap_or(false) {
                continue;
            }
            let socket = service.sessions.socket_of(session);
            let process = Profiles::load(&service).oldest_of(&socket);
            change(&service, &session.id, |session| {
                // An event can arrive during the search.
                if is_silent(session) {
                    session.state = State::Stuck;
                    session.wait = Some(Wait {
                        number: next_number(&service),
                        kind: WaitKind::Events,
                        since: clock::now(),
                        process,
                    });
                }
            });
        }
    }
}

const fn is_silent(session: &Session) -> bool {
    let is_open = matches!(session.state, State::Starting | State::Unknown);
    !session.has_events && is_open && session.wait.is_none() && !session.is_given_up
}

fn all(service: &Service) -> Vec<Session> {
    // The next command of a caller tells an error of the state.
    service.sessions.all().unwrap_or_default()
}

fn change(service: &Service, id: &SessionId, change: impl FnOnce(&mut Session)) {
    if let Err(failure) = service.sessions.change(id, change) {
        tracing::error!("{}", failure.why);
    }
}

/// The search for the conversation of one session. The first message names the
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
    fn of(service: &Service, session: &Session) -> Option<Self> {
        let loaded = profile::load::<Agent>(&service.folders, &session.profile)?;
        let profile = loaded.content.ok().filter(Agent::has_events)?;
        let home = service.folders.home.display().to_string();
        let scratch = service.folders.scratch(session.name.as_str());
        Some(Self {
            quiet_is_enough: profile.is_over_when_quiet(),
            files: Below::of(profile.conversation_files()?, "*", &home)?,
            form: profile.conversation_form(),
            // Without the marks, the folder of `one` stands in the one of `one-more`.
            mark: format!("`{}`", scratch.display()),
            since: UNIX_EPOCH + Duration::from_millis(session.id.time()),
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
        // The file belongs to an earlier session with the same name.
        assert!(!search("/scratch/one", 30, true));
        // The agent can still work, and tells only the end of a turn.
        assert!(!search("/scratch/one", 90, false));
        written(2);
        assert!(!search("/scratch/one", 90, true));
    }

    // VERIFIES agents:missing-events-are-found
    #[test]
    fn only_a_session_with_no_event_is_silent() {
        let session = |state: &str, has_events: bool| -> Session {
            serde_json::from_value(serde_json::json!({
                "id": "1", "name": "one", "rank": "worker", "superior": "user",
                "agent": "robin", "profile": "robin", "state": state, "dir": "/shop", "project": null,
                "scope": null, "generation": 1, "conversation": null,
                "conversations": [], "tab": null, "has_events": has_events, "is_given_up": false,
                "instructions": { "order": null, "rules": [] },
            }))
            .unwrap()
        };
        assert!(is_silent(&session("starting", false)));
        assert!(is_silent(&session("unknown", false)));
        // An agent that reports no turn stays unknown.
        assert!(!is_silent(&session("unknown", true)));
        assert!(!is_silent(&session("ended", false)));
        let mut known = session("starting", false);
        known.wait = Some(Wait {
            number: 1,
            kind: WaitKind::Events,
            since: "2026-12-28T09:12:00Z".to_owned(),
            process: None,
        });
        assert!(!is_silent(&known));
    }
}
