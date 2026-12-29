//! The task files, as a caller can read and change them.

mod change;
mod news;
mod owner;

pub use change::{Drawn, NotDrawn, change, wait_for, with_the_last_text};
pub use news::tell_the_owners;
use owner::Access;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::messages::caller_of;
use super::people::People;
use super::records::write;
use super::sessions::{failed, folder_of};
use super::{Caller, Service};
use crate::adapters::clock;
use crate::adapters::state::{Change, StateError};
use crate::config::{nearest, place};
use crate::domain::question::Question;
use crate::domain::session::{Session, SessionId};
use crate::domain::task::history::History;
use crate::domain::task::marks::directives;
use crate::domain::task::read::{Checked, Wrong, read};
use crate::domain::task::ready::{Decision, Filter, ReadyTasks, Tasks};
use crate::domain::task::restart::{Added, Moments, Reading};
use crate::domain::task::{LARGEST, TaskFile};
use crate::domain::text::visible;
use crate::protocol::{
    Answer, Exit, Failure, FileProblem, ListedTasks, Reply, ShownReady, TaskView,
};

/// The files in the folder of a session. A person can edit only the first one.
pub const TASKS: &str = "tasks.yaml";
pub const HISTORY: &str = "task-history.json";
pub const MOMENTS: &str = "task-restarts.json";

/// The most bytes of a task file.
pub const LIMIT: u64 = LARGEST as u64;

/// The most bytes that a command can bring a file to when it adds or edits an entry. So
/// a change of a status still has room.
const LIMIT_OF_THE_ENTRIES: u64 = 1024 * 1024;

const NOT_SHOWN: &str = "The tasks were not shown.";
const NOT_CHECKED: &str = "The task file was not checked.";

/// The task file of the caller, or of the session that it names.
pub fn show(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    owner: Option<&str>,
    view: &TaskView,
) -> Answer {
    let what = if *view == TaskView::Problems {
        NOT_CHECKED
    } else {
        NOT_SHOWN
    };
    let people = People::look(service).map_err(|error| failed(what, &error))?;
    let caller = caller_of(service, &people, caller, pid, what)?;
    let owner = owner::find(service, &people, &caller, (owner, Access::Read), what)?;
    let files = Files::of(service, &owner.id);
    if *view == TaskView::Problems {
        // A check is no reading of the file, so it keeps no moment.
        let loaded = files.load();
        let mut problems = loaded.file.err().unwrap_or_default().problems;
        problems.extend(loaded.history.err());
        let warnings = loaded.directives;
        return Ok(Reply::CheckedTasks { problems, warnings });
    }
    let loaded = files.look();
    let checked = match loaded.file {
        Ok(checked) => checked,
        Err(faulty) => return Ok(Reply::TaskProblems(faulty.problems)),
    };
    let saved = checked.saved;
    // A person can make a task ready in an editor too.
    tell_the_owners(service);
    let warnings = match &loaded.history {
        Err(damaged) if checked.needs_the_history => vec![format!(
            "{}: {}, so each status counts as allowed",
            place(&damaged.file, damaged.line),
            damaged.text
        )],
        _ => Vec::new(),
    };
    let decision = |id: &str| decision(service, id);
    let tasks = Tasks {
        file: &saved.file,
        decision: &decision,
    };
    if let TaskView::List(filter) = view {
        must_name_entries(&saved.file, filter)?;
        return Ok(Reply::Tasks(ListedTasks {
            domains: tasks.domains(),
            tasks: tasks.list(filter),
            warnings,
        }));
    }
    let is_running = |name: &str| {
        let mut sessions = people.sessions.iter();
        sessions.any(|one: &Session| one.name.as_str() == name && one.is_live())
    };
    let ready = tasks.ready(&loaded.history.unwrap_or_default(), &is_running);
    Ok(Reply::Ready(ShownReady {
        tasks: in_full(service, ready),
        warnings,
    }))
}

/// The same tasks, with the full path of each worktree.
fn in_full(service: &Service, mut ready: ReadyTasks) -> ReadyTasks {
    for track in &mut ready.tracks {
        // More than one `/` is one, as in each path.
        let below = track.dir.strip_prefix("~/");
        if let Some(below) = below.map(|below| below.trim_start_matches('/')) {
            // With an empty name, the path would end with a `/`.
            let home = &service.folders.home;
            let full = if below.is_empty() {
                home.clone()
            } else {
                home.join(below)
            };
            track.dir = full.display().to_string();
        }
    }
    ready
}

fn decision(service: &Service, id: &str) -> Decision {
    let number = id.strip_prefix('d').and_then(|id| id.parse::<u64>().ok());
    let Some(number) = number.filter(|number| format!("d{number}") == id) else {
        return Decision::Unknown;
    };
    let state = |question: &Question| {
        if question.decision.is_some() {
            Decision::Answered
        } else {
            Decision::Open
        }
    };
    let found = service.questions.all().get(&number).map(state);
    found.unwrap_or_else(|| {
        if service.questions.is_damaged(number) {
            Decision::Damaged
        } else {
            Decision::Unknown
        }
    })
}

/// Refuse a filter that names no entry of the file.
fn must_name_entries(file: &TaskFile, filter: &Filter) -> Result<(), Failure> {
    let tracks = file.tracks.iter().map(|one| one.id.clone()).collect();
    let domains = file.domains.iter().map(|one| one.id.clone()).collect();
    let parts: [(&str, &Option<String>, Vec<String>); 2] = [
        ("track", &filter.track, tracks),
        ("domain", &filter.domain, domains),
    ];
    for (word, wanted, known) in parts {
        let Some(wanted) = wanted.as_ref().filter(|wanted| !known.contains(wanted)) else {
            continue;
        };
        let why = format!("the task file has no {word} `{}`", visible(wanted));
        let failure = Failure::new(Exit::Failed, "tasks/unknown", NOT_SHOWN, why);
        return Err(failure.next(nearest(&known, wanted).map_or_else(
            || format!("Run the command without `--{word}`, which shows each one."),
            |near| format!("Use `{near}`, if you mean that {word}."),
        )));
    }
    Ok(())
}

/// The files of one owner.
pub struct Files<'a> {
    service: &'a Service,
    folder: PathBuf,
}

/// What stands in them.
pub struct Loaded {
    pub file: Result<Right, Faulty>,
    /// The error says that nobody can read it.
    pub history: Result<History, FileProblem>,
    /// Each line that starts with `%`, which no command changes.
    pub directives: Vec<FileProblem>,
    /// What the task file says about the entries `reboot`, and when it changed last.
    seen: Option<(Reading, String)>,
}

/// A task file with no problem.
#[derive(Debug, Default)]
pub struct Right {
    pub saved: Saved,
    /// Whether a status counts as allowed only because nobody can read the history.
    pub needs_the_history: bool,
}

/// What a task file says.
#[derive(Debug, Default)]
pub struct Saved {
    pub file: TaskFile,
    /// Its text, or `None` where the owner has no file yet.
    pub text: Option<String>,
}

/// A task file with a problem.
#[derive(Debug, Default)]
pub struct Faulty {
    pub problems: Vec<FileProblem>,
    /// What the file says, where each value has its right form.
    pub saved: Option<Box<Saved>>,
}

impl<'a> Files<'a> {
    pub fn of(service: &'a Service, owner: &SessionId) -> Self {
        Self {
            service,
            folder: folder_of(owner),
        }
    }

    fn file(&self, name: &str) -> String {
        self.folder.join(name).display().to_string()
    }

    fn full(&self, name: &str) -> String {
        let folder = self.service.folders.state.join(&self.folder);
        folder.join(name).display().to_string()
    }

    /// Read and check them for a command that uses the tasks. This look keeps from
    /// when each entry `reboot` counts, also where the file has a problem. The command
    /// works also where the state does not take that, and the next look tries it again.
    pub fn look(&self) -> Loaded {
        let loaded = self.load();
        if let Some((reading, changed)) = &loaded.seen {
            let change = self.moments_after(reading, changed);
            let kept = change.map(|change| self.service.sessions.commit(&[change]));
            if let Some(Err(error)) = kept {
                not_kept(&error);
            }
        }
        loaded
    }

    /// Read and check them. An owner with no file has an empty one.
    fn load(&self) -> Loaded {
        let history = self.service.sessions.read::<History>(&self.file(HISTORY));
        let history = history.map(Option::unwrap_or_default).map_err(|error| {
            let line = match &error {
                StateError::Damaged(_, error) => error.line().max(1),
                _ => 1,
            };
            FileProblem {
                file: self.full(HISTORY),
                line: Some(line),
                text: "nobody can read the history of the tasks".to_owned(),
            }
        });
        let mut loaded = Loaded {
            file: Ok(Right::default()),
            history,
            directives: Vec::new(),
            seen: None,
        };
        match self.service.sessions.text(&self.file(TASKS), LIMIT) {
            Ok(None) => {}
            Ok(Some((text, changed))) => {
                let own = directives(&text).into_iter();
                let what = "a line that starts with `%`, so no command can change the file";
                loaded.directives = own.map(|line| self.line(line, what)).collect();
                let were_done = loaded.history.as_ref().ok().map(History::were_done);
                let checked = read(&text, were_done.as_ref());
                let reading = match &checked {
                    Ok(checked) => Reading::from(&checked.file),
                    Err(wrong) => wrong.reading.clone(),
                };
                loaded.seen = clock::of(changed).map(|changed| (reading, changed));
                loaded.file = self.right(text, checked);
            }
            Err(error) => {
                let problem = match error {
                    StateError::File(_, error) if error.kind() == ErrorKind::FileTooLarge => {
                        FileProblem {
                            file: self.full(TASKS),
                            line: None,
                            text: format!("{error}. Only an edit of the file by hand helps"),
                        }
                    }
                    StateError::File(_, error) => {
                        self.line(1, &format!("nobody can read the file: {error}"))
                    }
                    error => self.line(1, &format!("nobody can read the file: {error}")),
                };
                loaded.file = Err(Faulty {
                    problems: vec![problem],
                    saved: None,
                });
            }
        }
        loaded
    }

    /// What is with one line of the task file.
    fn line(&self, line: usize, text: &str) -> FileProblem {
        FileProblem {
            file: self.full(TASKS),
            line: Some(line),
            text: text.to_owned(),
        }
    }

    fn right(&self, text: Vec<u8>, checked: Result<Checked, Box<Wrong>>) -> Result<Right, Faulty> {
        let saved = |file| Saved {
            file,
            // The reader took it, so it is UTF-8.
            text: String::from_utf8(text).ok(),
        };
        match checked {
            Ok(checked) => Ok(Right {
                saved: saved(checked.file),
                needs_the_history: checked.needs_the_history,
            }),
            Err(wrong) => {
                let own = wrong.problems.iter();
                Err(Faulty {
                    problems: own.map(|one| self.line(one.line, &one.text)).collect(),
                    saved: wrong.file.map(saved).map(Box::new),
                })
            }
        }
    }

    /// The change that keeps from when each entry `reboot` counts, where one is new or
    /// gone. A new one counts from `at` on.
    fn moments_after(&self, reading: &Reading, at: &str) -> Option<Change> {
        // A damaged file stays as it is.
        let old = self
            .service
            .sessions
            .read::<Moments>(&self.file(MOMENTS))
            .inspect_err(not_kept)
            .ok()?
            .unwrap_or_default();
        let added = Added {
            at: at.to_owned(),
            boot: clock::boot(),
        };
        let moments = old.after(reading, &added);
        if moments == old {
            return None;
        }
        let change = write(self.folder.join(MOMENTS), &moments);
        change.inspect_err(not_kept).ok()
    }
}

fn not_kept(error: &StateError) {
    tracing::error!("the moment of an entry was not kept: {error}");
}

/// Whether a session has a task file, also one that nobody can read.
pub fn has_a_file(service: &Service, owner: &SessionId) -> Result<bool, StateError> {
    let names = service
        .sessions
        .names_in(&folder_of(owner).display().to_string())?;
    Ok(names.iter().any(|name| Path::new(name) == Path::new(TASKS)))
}
