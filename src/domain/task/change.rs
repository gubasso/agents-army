//! What a command changes in a task file.

use serde::{Deserialize, Serialize};

use super::path::shortest;
use super::problem::List;
use super::{Domain, Entry, Outcome, Status, Task, TaskFile, Track};

/// One change of a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskChange {
    AddDomain {
        id: String,
        fields: DomainFields,
    },
    EditDomain {
        id: String,
        fields: DomainFields,
    },
    AddTrack {
        id: String,
        fields: TrackFields,
    },
    EditTrack {
        id: String,
        fields: TrackFields,
    },
    AddTask {
        id: String,
        fields: TaskFields,
    },
    EditTask {
        id: String,
        fields: TaskFields,
    },
    Remove {
        list: List,
        id: String,
    },
    Close {
        id: String,
        outcome: Outcome,
        successor: Option<String>,
    },
}

/// The fields that a command names. Each other one stays as it is. An empty text
/// takes an optional field away.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainFields {
    pub summary: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackFields {
    pub domain: Option<String>,
    pub summary: Option<String>,
    pub branch: Option<String>,
    pub dir: Option<String>,
}

/// A list replaces the whole old one. An item in both keeps its place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskFields {
    pub track: Option<String>,
    pub domain: Option<String>,
    pub branch: Option<String>,
    pub agent: Option<String>,
    pub summary: Option<String>,
    pub order: Option<String>,
    pub done_when: Option<String>,
    pub depends_on: Option<Vec<String>>,
    pub touches: Option<Vec<String>>,
    pub waits_for: Option<Vec<Entry>>,
    pub note: Option<String>,
}

/// The end of a change that nobody checked yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub file: TaskFile,
    /// The change of a status, for the history.
    pub status: Option<NewStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewStatus {
    pub task: String,
    pub from: Status,
    pub to: Status,
    pub outcome: Option<Outcome>,
}

/// Why a file cannot take a change, beside the checks of the whole result.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoChange {
    #[error("the task file has no {} `{id}`", list.one())]
    Unknown { list: List, id: String },
    /// Several entries have the id, so nobody knows which one is meant.
    #[error("several entries have the id `{0}`")]
    Repeated(String),
    #[error("the {} `{id}` is in use: {}", list.one(), by.join(", "))]
    InUse {
        list: List,
        id: String,
        by: Vec<String>,
    },
    #[error("the task `{id}` is in `{}`, and only a task in `todo` can be removed", status.name())]
    Removal { id: String, status: Status },
    #[error(
        "the task `{id}` is in `{}`, and the status does not allow the outcome `{}`",
        status.name(),
        outcome.name()
    )]
    Closing {
        id: String,
        status: Status,
        outcome: Outcome,
    },
    #[error("the task `{0}` cannot be its own successor")]
    OwnSuccessor(String),
}

impl TaskChange {
    /// The entry that the change is about.
    pub fn entry(&self) -> (List, &str) {
        match self {
            Self::AddDomain { id, .. } | Self::EditDomain { id, .. } => (List::Domains, id),
            Self::AddTrack { id, .. } | Self::EditTrack { id, .. } => (List::Tracks, id),
            Self::AddTask { id, .. } | Self::EditTask { id, .. } | Self::Close { id, .. } => {
                (List::Tasks, id)
            }
            Self::Remove { list, id } => (*list, id),
        }
    }

    /// The task that the change creates or takes away. The history of an earlier one
    /// with the same id does not belong to it.
    pub fn starts_or_ends(&self) -> Option<&str> {
        match self {
            Self::AddTask { id, .. }
            | Self::Remove {
                list: List::Tasks,
                id,
            } => Some(id),
            _ => None,
        }
    }

    /// The file after the change. `now` is the time in UTC.
    pub fn apply(&self, file: &TaskFile, now: &str) -> Result<Changed, NoChange> {
        let mut file = file.clone();
        let mut status = None;
        match self {
            Self::AddDomain { id, fields } => {
                let mut domain = Domain {
                    id: id.clone(),
                    summary: String::new(),
                };
                fields.set(&mut domain);
                file.domains.push(domain);
            }
            Self::EditDomain { id, fields } => {
                fields.set(the_one(&mut file.domains, List::Domains, id)?);
            }
            Self::AddTrack { id, fields } => {
                let mut track = Track {
                    id: id.clone(),
                    domain: None,
                    summary: String::new(),
                    branch: None,
                    dir: String::new(),
                };
                fields.set(&mut track);
                file.tracks.push(track);
            }
            Self::EditTrack { id, fields } => {
                fields.set(the_one(&mut file.tracks, List::Tracks, id)?);
            }
            Self::AddTask { id, fields } => {
                let mut task = Task::new(id, "", "", "");
                fields.set(&mut task);
                let own = file
                    .tracks
                    .iter()
                    .find(|one| Some(&one.id) == task.track.as_ref());
                fields.leave_the_domain_to(own, &mut task);
                file.tasks.push(task);
            }
            Self::EditTask { id, fields } => {
                // The check of the file lets a closed task name a track that is gone.
                if let Some(track) = fields.track.as_ref().filter(|track| !track.is_empty()) {
                    let _ = the_one(&mut file.tracks, List::Tracks, track)?;
                }
                let tracks = &file.tracks;
                let task = the_one(&mut file.tasks, List::Tasks, id)?;
                fields.set(task);
                let own = tracks
                    .iter()
                    .find(|one| Some(&one.id) == task.track.as_ref());
                fields.leave_the_domain_to(own, task);
            }
            Self::Remove { list, id } => remove(&mut file, *list, id)?,
            Self::Close {
                id,
                outcome,
                successor,
            } => status = Some(close(&mut file, (id, *outcome, successor.as_deref()), now)?),
        }
        Ok(Changed { file, status })
    }
}

/// An entry of one of the three lists.
trait Listed {
    fn id(&self) -> &str;
}

impl Listed for Domain {
    fn id(&self) -> &str {
        &self.id
    }
}

impl Listed for Track {
    fn id(&self) -> &str {
        &self.id
    }
}

impl Listed for Task {
    fn id(&self) -> &str {
        &self.id
    }
}

fn the_one<'a, T: Listed>(
    entries: &'a mut [T],
    list: List,
    id: &str,
) -> Result<&'a mut T, NoChange> {
    let mut found = entries.iter_mut().filter(|one| one.id() == id);
    let first = found.next().ok_or_else(|| NoChange::Unknown {
        list,
        id: id.to_owned(),
    })?;
    if found.next().is_some() {
        return Err(NoChange::Repeated(id.to_owned()));
    }
    Ok(first)
}

fn set(field: &mut String, new: Option<&String>) {
    if let Some(new) = new {
        field.clone_from(new);
    }
}

fn set_optional(field: &mut Option<String>, new: Option<&String>) {
    if let Some(new) = new {
        *field = (!new.is_empty()).then(|| new.clone());
    }
}

/// The items that stay keep their form and their order, and each new one follows them.
fn set_list<T: Clone>(field: &mut Vec<T>, new: Option<&Vec<T>>, is_same: fn(&T, &T) -> bool) {
    let Some(new) = new else {
        return;
    };
    let mut new = new.clone();
    field.retain(|item| {
        let place = new.iter().position(|one| is_same(one, item));
        place.map(|place| new.remove(place)).is_some()
    });
    field.append(&mut new);
}

/// Whether two values of `touches` are one path.
fn is_one_path(one: &String, other: &String) -> bool {
    one == other || shortest(one).is_some_and(|one| Some(one) == shortest(other))
}

impl DomainFields {
    fn set(&self, domain: &mut Domain) {
        set(&mut domain.summary, self.summary.as_ref());
    }
}

impl TrackFields {
    fn set(&self, track: &mut Track) {
        set_optional(&mut track.domain, self.domain.as_ref());
        set(&mut track.summary, self.summary.as_ref());
        set_optional(&mut track.branch, self.branch.as_ref());
        set(&mut track.dir, self.dir.as_ref());
    }
}

impl TaskFields {
    fn set(&self, task: &mut Task) {
        set_optional(&mut task.track, self.track.as_ref());
        set_optional(&mut task.domain, self.domain.as_ref());
        set_optional(&mut task.branch, self.branch.as_ref());
        set_optional(&mut task.agent, self.agent.as_ref());
        set(&mut task.summary, self.summary.as_ref());
        set(&mut task.order, self.order.as_ref());
        set(&mut task.done_when, self.done_when.as_ref());
        set_list(
            &mut task.depends_on,
            self.depends_on.as_ref(),
            PartialEq::eq,
        );
        set_list(&mut task.touches, self.touches.as_ref(), is_one_path);
        set_list(&mut task.waits_for, self.waits_for.as_ref(), PartialEq::eq);
        set_optional(&mut task.note, self.note.as_ref());
    }

    /// Take a new domain out again where the track has the same one, so that the task
    /// goes with its track to another domain.
    fn leave_the_domain_to(&self, track: Option<&Track>, task: &mut Task) {
        let of_the_track = track.and_then(|track| track.domain.as_ref());
        if self.domain.is_some() && task.domain.as_ref() == of_the_track {
            task.domain = None;
        }
    }
}

/// Take an entry away that nothing needs.
fn remove(file: &mut TaskFile, list: List, id: &str) -> Result<(), NoChange> {
    let named = |one: Option<&String>| one.is_some_and(|one| one == id);
    let tasks = file.tasks.iter();
    let by: Vec<String> = match list {
        List::Domains => {
            let _ = the_one(&mut file.domains, list, id)?;
            let tracks = file.tracks.iter();
            let tracks = tracks.filter(|one| named(one.domain.as_ref()));
            let tasks = file.tasks.iter();
            let tasks = tasks.filter(|one| named(one.domain.as_ref()));
            let tracks = tracks.map(|one| format!("the track `{}` names it", one.id));
            let tasks = tasks.map(|one| format!("the task `{}` names it", one.id));
            tracks.chain(tasks).collect()
        }
        List::Tracks => {
            let _ = the_one(&mut file.tracks, list, id)?;
            let open = tasks.filter(|one| one.is_open() && named(one.track.as_ref()));
            open.map(|one| format!("its task `{}` is open", one.id))
                .collect()
        }
        List::Tasks => {
            let needs = tasks.filter(|one| one.depends_on.iter().any(|before| before == id));
            let needs = needs.map(|one| format!("the task `{}` depends on it", one.id));
            let tasks = file.tasks.iter();
            let follows = tasks.filter(|one| named(one.successor.as_ref()));
            let follows = follows.map(|one| format!("it replaces the task `{}`", one.id));
            let by = needs.chain(follows).collect();
            let task = the_one(&mut file.tasks, list, id)?;
            if task.status != Status::Todo {
                return Err(NoChange::Removal {
                    id: id.to_owned(),
                    status: task.status,
                });
            }
            by
        }
    };
    if !by.is_empty() {
        let id = id.to_owned();
        return Err(NoChange::InUse { list, id, by });
    }
    match list {
        List::Domains => file.domains.retain(|one| one.id != id),
        List::Tracks => file.tracks.retain(|one| one.id != id),
        List::Tasks => file.tasks.retain(|one| one.id != id),
    }
    Ok(())
}

/// Close a task in `todo`, and give each task after it to its successor.
fn close(
    file: &mut TaskFile,
    (id, outcome, successor): (&str, Outcome, Option<&str>),
    now: &str,
) -> Result<NewStatus, NoChange> {
    let task = the_one(&mut file.tasks, List::Tasks, id)?;
    let from = task.status;
    if from != Status::Todo || outcome == Outcome::Done {
        return Err(NoChange::Closing {
            id: id.to_owned(),
            status: from,
            outcome,
        });
    }
    if successor == Some(id) {
        return Err(NoChange::OwnSuccessor(id.to_owned()));
    }
    task.status = Status::Closed;
    task.outcome = Some(outcome);
    task.closed_at = Some(now.to_owned());
    task.successor = successor.map(ToOwned::to_owned);
    if let Some(successor) = successor {
        for task in &mut file.tasks {
            let needs = &mut task.depends_on;
            if let Some(place) = needs.iter().position(|one| one == id) {
                // A task that already needs the successor names it once.
                if needs.iter().any(|one| one == successor) {
                    needs.remove(place);
                } else {
                    successor.clone_into(&mut needs[place]);
                }
                needs.retain(|one| one != id);
            }
        }
    }
    Ok(NewStatus {
        task: id.to_owned(),
        from,
        to: Status::Closed,
        outcome: Some(outcome),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-28T09:12:00Z";

    fn task(id: &str, needs: &[&str]) -> Task {
        Task {
            depends_on: needs.iter().map(|id| (*id).to_owned()).collect(),
            ..Task::new(id, "A part.", "Do it.", "It works.")
        }
    }

    fn with(tasks: Vec<Task>) -> TaskFile {
        TaskFile {
            tasks,
            ..TaskFile::default()
        }
    }

    fn close_as(id: &str, outcome: Outcome, successor: Option<&str>) -> TaskChange {
        TaskChange::Close {
            id: id.to_owned(),
            outcome,
            successor: successor.map(ToOwned::to_owned),
        }
    }

    #[track_caller]
    fn done(change: &TaskChange, file: &TaskFile) -> TaskFile {
        change.apply(file, NOW).unwrap().file
    }

    // VERIFIES tasks:reshaped-names-its-successor
    #[test]
    fn a_successor_takes_the_place_of_the_closed_task_once() {
        let file = with(vec![
            task("old", &[]),
            task("new", &[]),
            task("one", &["new", "old"]),
            task("other", &["one", "old"]),
        ]);
        let closed = done(&close_as("old", Outcome::Reshaped, Some("new")), &file);
        assert_eq!(closed.tasks[0].status, Status::Closed);
        assert_eq!(closed.tasks[0].outcome, Some(Outcome::Reshaped));
        assert_eq!(closed.tasks[0].closed_at.as_deref(), Some(NOW));
        assert_eq!(closed.tasks[0].successor.as_deref(), Some("new"));
        assert_eq!(closed.tasks[2].depends_on, ["new"]);
        assert_eq!(closed.tasks[3].depends_on, ["one", "new"]);
        let own = close_as("old", Outcome::Reshaped, Some("old")).apply(&file, NOW);
        assert_eq!(own, Err(NoChange::OwnSuccessor("old".to_owned())));
    }

    // VERIFIES tasks:status-changes-follow-the-table
    #[test]
    fn only_a_task_in_todo_is_cut() {
        let cut = close_as("one", Outcome::Cut, None);
        let changed = cut.apply(&with(vec![task("one", &[])]), NOW).unwrap();
        let expected = NewStatus {
            task: "one".to_owned(),
            from: Status::Todo,
            to: Status::Closed,
            outcome: Some(Outcome::Cut),
        };
        assert_eq!(changed.status, Some(expected));
        let done = close_as("one", Outcome::Done, None);
        let refused = done.apply(&with(vec![task("one", &[])]), NOW).unwrap_err();
        assert!(refused.to_string().contains("`todo`"), "{refused}");
        for status in [Status::Doing, Status::Closed] {
            let one = Task {
                status,
                ..task("one", &[])
            };
            let file = with(vec![one]);
            let remove = TaskChange::Remove {
                list: List::Tasks,
                id: "one".to_owned(),
            };
            for change in [&cut, &done, &remove] {
                let refused = change.apply(&file, NOW).unwrap_err().to_string();
                assert!(refused.contains(status.name()), "{refused}");
            }
        }
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn an_edit_changes_only_what_it_names() {
        let before = Task {
            branch: Some("side".to_owned()),
            note: Some("Slowly.".to_owned()),
            touches: vec!["a.rs".to_owned()],
            waits_for: vec![Entry::Reboot],
            ..task("one", &[])
        };
        let edit = |fields: TaskFields| {
            let change = TaskChange::EditTask {
                id: "one".to_owned(),
                fields,
            };
            done(&change, &with(vec![before.clone()])).tasks.remove(0)
        };
        assert_eq!(edit(TaskFields::default()), before);
        let after = edit(TaskFields {
            branch: Some(String::new()),
            summary: Some("New.".to_owned()),
            touches: Some(Vec::new()),
            depends_on: Some(vec!["two".to_owned()]),
            ..TaskFields::default()
        });
        let expected = Task {
            branch: None,
            summary: "New.".to_owned(),
            touches: Vec::new(),
            depends_on: vec!["two".to_owned()],
            ..before.clone()
        };
        assert_eq!(after, expected);
    }

    // VERIFIES tasks:domain-says-what-belongs
    // VERIFIES tasks:track-is-optional
    #[test]
    fn an_entry_in_use_stays() {
        let mut file = with(vec![task("one", &[]), task("two", &["one"])]);
        file.domains = ["of-a-track", "of-a-task", "free"]
            .map(|id| Domain {
                id: id.to_owned(),
                summary: "A part.".to_owned(),
            })
            .to_vec();
        let track = |id: &str, domain: Option<&str>| Track {
            id: id.to_owned(),
            domain: domain.map(ToOwned::to_owned),
            summary: "A part.".to_owned(),
            branch: None,
            dir: "/a".to_owned(),
        };
        file.tracks = vec![track("open", Some("of-a-track")), track("ended", None)];
        file.tasks[0].track = Some("open".to_owned());
        file.tasks[0].domain = Some("of-a-task".to_owned());
        file.tasks.push(Task {
            track: Some("ended".to_owned()),
            status: Status::Closed,
            outcome: Some(Outcome::Reshaped),
            closed_at: Some(NOW.to_owned()),
            successor: Some("two".to_owned()),
            ..task("old", &[])
        });
        let remove = |list: List, id: &str| {
            let change = TaskChange::Remove {
                list,
                id: id.to_owned(),
            };
            change.apply(&file, NOW).map(|changed| changed.file)
        };
        for (list, id, by) in [
            (List::Domains, "of-a-track", "the track `open`"),
            (List::Domains, "of-a-task", "the task `one`"),
            (List::Tracks, "open", "`one` is open"),
            (List::Tasks, "one", "`two` depends"),
            (List::Tasks, "two", "`old`"),
        ] {
            let refused = remove(list, id).unwrap_err().to_string();
            assert!(refused.contains(by), "{refused}");
        }
        assert_eq!(remove(List::Domains, "free").unwrap().domains.len(), 2);
        let without = remove(List::Tracks, "ended").unwrap();
        assert_eq!(without.tracks.len(), 1);
        assert_eq!(without.tasks, file.tasks);
        for list in [List::Domains, List::Tracks, List::Tasks] {
            let unknown = remove(list, "nowhere").unwrap_err();
            assert!(matches!(unknown, NoChange::Unknown { .. }), "{unknown}");
        }
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_repeated_id_names_no_entry() {
        let file = with(vec![task("one", &[]), task("one", &[])]);
        let remove = TaskChange::Remove {
            list: List::Tasks,
            id: "one".to_owned(),
        };
        let repeated = Err(NoChange::Repeated("one".to_owned()));
        assert_eq!(remove.apply(&file, NOW), repeated);
        let cut = close_as("one", Outcome::Cut, None);
        assert_eq!(cut.apply(&file, NOW), repeated);
    }
}
