//! The task files, as a caller can read them.

mod owner;

use std::path::{Path, PathBuf};

use super::people::People;
use super::sessions::{failed, folder_of};
use super::{Caller, Service};
use crate::adapters::state::StateError;
use crate::adapters::{clock, files};
use crate::config::{nearest, place};
use crate::domain::question::Question;
use crate::domain::session::{Session, SessionId};
use crate::domain::task::TaskFile;
use crate::domain::task::history::History;
use crate::domain::task::problem::Problem;
use crate::domain::task::read::read;
use crate::domain::task::ready::{Decision, Filter, ReadyTasks, Tasks};
use crate::domain::task::restart::{Added, Moments};
use crate::domain::text::visible;
use crate::protocol::{
    Answer, Exit, Failure, FileProblem, ListedTasks, Reply, ShownReady, TaskView,
};

/// The files in the folder of a session. A person can edit only the first one.
pub const TASKS: &str = "tasks.yaml";
pub const HISTORY: &str = "task-history.json";
pub const MOMENTS: &str = "task-restarts.json";

/// The largest file that a person writes.
pub const LIMIT: u64 = files::BY_HAND;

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
    let owner = owner::find(service, &people, (caller, pid), owner, what)?;
    let files = Files::of(service, &owner.id);
    let loaded = files.load();
    if *view == TaskView::Problems {
        let mut problems = loaded.file.err().unwrap_or_default();
        problems.extend(loaded.history.err());
        return Ok(Reply::TaskProblems(problems));
    }
    let checked = match loaded.file {
        Ok(checked) => checked,
        Err(problems) => return Ok(Reply::TaskProblems(problems)),
    };
    files.keep_the_moments(&checked.file, checked.changed.as_deref());
    let warnings = match &loaded.history {
        Err(damaged) if checked.needs_the_history => vec![format!(
            "{}: {}, so each status counts as allowed",
            place(&damaged.file, Some(damaged.line)),
            damaged.text
        )],
        _ => Vec::new(),
    };
    let decision = |id: &str| decision(service, id);
    let tasks = Tasks {
        file: &checked.file,
        decision: &decision,
    };
    if let TaskView::List(filter) = view {
        must_name_entries(&checked.file, filter)?;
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
        let below = if track.dir == "~" {
            Some("")
        } else {
            // More than one `/` is one, as in each path.
            let below = track.dir.strip_prefix("~/");
            below.map(|below| below.trim_start_matches('/'))
        };
        if let Some(below) = below {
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
    pub file: Result<Right, Vec<FileProblem>>,
    /// The error says that nobody can read it.
    pub history: Result<History, FileProblem>,
}

/// A task file with no problem.
#[derive(Debug, Default)]
pub struct Right {
    pub file: TaskFile,
    /// Whether a status counts as allowed only because nobody can read the history.
    pub needs_the_history: bool,
    /// When the file changed last, or `None` where the owner has no file yet.
    pub changed: Option<String>,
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

    /// Read and check them. An owner with no file has an empty one.
    pub fn load(&self) -> Loaded {
        let history = self.service.sessions.read::<History>(&self.file(HISTORY));
        let history = history.map(Option::unwrap_or_default).map_err(|error| {
            let line = match &error {
                StateError::Damaged(_, error) => error.line().max(1),
                _ => 1,
            };
            FileProblem {
                file: self.full(HISTORY),
                line,
                text: "nobody can read the history of the tasks".to_owned(),
            }
        });
        Loaded {
            file: self.right(history.as_ref().ok()),
            history,
        }
    }

    fn right(&self, history: Option<&History>) -> Result<Right, Vec<FileProblem>> {
        let problems = |problems: Vec<Problem>| -> Vec<FileProblem> {
            let own = problems.into_iter().map(|one| FileProblem {
                file: self.full(TASKS),
                line: one.line,
                text: one.text,
            });
            own.collect()
        };
        let text = self.service.sessions.text(&self.file(TASKS), LIMIT);
        let text = text.map_err(|error| {
            let cause = match error {
                StateError::File(_, error) => error.to_string(),
                error => error.to_string(),
            };
            problems(vec![Problem::new(
                1,
                format!("nobody can read the file: {cause}"),
            )])
        })?;
        let Some((text, changed)) = text else {
            return Ok(Right::default());
        };
        let were_done = history.map(History::were_done);
        let checked = read(&text, were_done.as_ref()).map_err(problems)?;
        Ok(Right {
            file: checked.file,
            needs_the_history: checked.needs_the_history,
            changed: clock::of(changed),
        })
    }

    /// Keep from when each entry `reboot` counts. The list works also where the
    /// state does not take it, and the next look tries it again.
    fn keep_the_moments(&self, file: &TaskFile, changed: Option<&str>) {
        let Some(changed) = changed else {
            return;
        };
        let name = self.file(MOMENTS);
        let sessions = &self.service.sessions;
        let kept = sessions.read::<Moments>(&name).and_then(|old| {
            let old = old.unwrap_or_default();
            let now = Added {
                at: changed.to_owned(),
                boot: clock::boot(),
            };
            let new = old.after(file, &now);
            if new == old {
                return Ok(());
            }
            sessions.write(&name, &new)
        });
        // A damaged file stays as it is.
        if let Err(error) = kept {
            tracing::error!("the moment of an entry was not kept: {error}");
        }
    }
}

/// Whether a session has a task file, also one that nobody can read.
pub fn has_a_file(service: &Service, owner: &SessionId) -> Result<bool, StateError> {
    let names = service
        .sessions
        .names_in(&folder_of(owner).display().to_string())?;
    Ok(names.iter().any(|name| Path::new(name) == Path::new(TASKS)))
}
