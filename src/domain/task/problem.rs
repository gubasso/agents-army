//! The checks of a whole task file, and where each problem stands.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Outcome, Status, Task, TaskFile};
use crate::domain::text::visible;

/// One problem of a file that a person can edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The first line is 1.
    pub line: usize,
    pub text: String,
}

impl Problem {
    pub fn new(line: usize, text: impl Into<String>) -> Self {
        Self {
            line,
            text: text.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum List {
    Domains,
    Tracks,
    Tasks,
}

impl List {
    /// The word for one entry.
    pub const fn one(self) -> &'static str {
        match self {
            Self::Domains => "domain",
            Self::Tracks => "track",
            Self::Tasks => "task",
        }
    }
}

/// A field of an entry, by the number of the entry in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub list: List,
    pub entry: usize,
    pub field: &'static str,
    /// The number of a value in the list that the field holds.
    pub item: Option<usize>,
}

/// What is wrong in a file, by its place and not by its line. A change that nobody
/// wrote yet has no lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub place: Place,
    pub text: String,
    /// Whether the history can show that it is no problem.
    pub needs_the_history: bool,
}

impl Finding {
    const fn new(place: Place, text: String) -> Self {
        Self {
            place,
            text,
            needs_the_history: false,
        }
    }
}

/// Check the ids, the dependencies, and the statuses. `were_done` holds each task
/// that was closed as `done` at some time.
pub fn check(file: &TaskFile, were_done: &BTreeSet<String>) -> Vec<Finding> {
    let mut found = repeated(file);
    found.extend(unknown(file));
    found.extend(circles(file));
    found.extend(too_early(file, were_done));
    found
}

const fn at(list: List, entry: usize, field: &'static str, item: Option<usize>) -> Place {
    Place {
        list,
        entry,
        field,
        item,
    }
}

/// Each entry with the id of an earlier one.
fn repeated(file: &TaskFile) -> Vec<Finding> {
    let lists: [(List, Vec<&str>); 3] = [
        (List::Domains, ids(&file.domains, |one| &one.id)),
        (List::Tracks, ids(&file.tracks, |one| &one.id)),
        (List::Tasks, ids(&file.tasks, |one| &one.id)),
    ];
    let mut found = Vec::new();
    for (list, ids) in lists {
        let mut known = BTreeSet::new();
        for (entry, id) in ids.into_iter().enumerate() {
            if !id.is_empty() && !known.insert(id) {
                let text = format!("another {} has the id `{}` too", list.one(), visible(id));
                let place = at(list, entry, "id", None);
                found.push(Finding::new(place, text));
            }
        }
    }
    found
}

fn ids<T>(entries: &[T], id: impl Fn(&T) -> &String) -> Vec<&str> {
    entries.iter().map(|one| id(one).as_str()).collect()
}

/// Each id that no entry has. A closed task keeps the name of a track that is gone.
fn unknown(file: &TaskFile) -> Vec<Finding> {
    let domains: BTreeSet<&str> = ids(&file.domains, |one| &one.id).into_iter().collect();
    let tracks: BTreeSet<&str> = ids(&file.tracks, |one| &one.id).into_iter().collect();
    let tasks: BTreeSet<&str> = ids(&file.tasks, |one| &one.id).into_iter().collect();
    let mut found = Vec::new();
    let mut look = |known: &BTreeSet<&str>, wanted: List, id: &str, place: Place| {
        if !known.contains(id) {
            let text = format!("no {} has the id `{}`", wanted.one(), visible(id));
            found.push(Finding::new(place, text));
        }
    };
    for (entry, track) in file.tracks.iter().enumerate() {
        if let Some(id) = &track.domain {
            let place = at(List::Tracks, entry, "domain", None);
            look(&domains, List::Domains, id, place);
        }
    }
    for (entry, task) in file.tasks.iter().enumerate() {
        let of = |field, item| at(List::Tasks, entry, field, item);
        if let Some(id) = task.track.as_ref().filter(|_| task.is_open()) {
            look(&tracks, List::Tracks, id, of("track", None));
        }
        if let Some(id) = &task.domain {
            look(&domains, List::Domains, id, of("domain", None));
        }
        for (item, id) in task.depends_on.iter().enumerate() {
            look(&tasks, List::Tasks, id, of("depends_on", Some(item)));
        }
        if let Some(id) = &task.successor {
            look(&tasks, List::Tasks, id, of("successor", None));
        }
    }
    found
}

/// Each circle of dependencies, once.
fn circles(file: &TaskFile) -> Vec<Finding> {
    let mut numbers = BTreeMap::new();
    for (number, task) in file.tasks.iter().enumerate() {
        numbers.entry(task.id.as_str()).or_insert(number);
    }
    let mut found = Vec::new();
    // Where each task stands on the way.
    let mut places = BTreeMap::new();
    let mut is_seen = vec![false; file.tasks.len()];
    for start in 0..file.tasks.len() {
        if is_seen[start] {
            continue;
        }
        is_seen[start] = true;
        // The way from the start, each task with its next dependency to look at.
        let mut way = vec![(start, 0)];
        places.insert(start, 0);
        while let Some((task, next)) = way.last_mut() {
            let (task, item) = (*task, *next);
            let Some(id) = file.tasks[task].depends_on.get(item) else {
                places.remove(&task);
                way.pop();
                continue;
            };
            *next += 1;
            let Some(number) = numbers.get(id.as_str()).copied() else {
                continue;
            };
            if let Some(first) = places.get(&number).copied() {
                let circle = way[first..].iter().map(|(one, _)| *one).chain([number]);
                let circle: Vec<String> = circle
                    .map(|one| format!("`{}`", visible(&file.tasks[one].id)))
                    .collect();
                let text = format!("the dependencies close a circle: {}", circle.join(", "));
                let place = at(List::Tasks, task, "depends_on", Some(item));
                found.push(Finding::new(place, text));
            } else if !is_seen[number] {
                is_seen[number] = true;
                places.insert(number, way.len());
                way.push((number, 0));
            }
        }
    }
    found
}

/// Each task whose status needs a dependency that never was done.
fn too_early(file: &TaskFile, were_done: &BTreeSet<String>) -> Vec<Finding> {
    let mut tasks = BTreeMap::new();
    for task in &file.tasks {
        tasks.entry(task.id.as_str()).or_insert(task);
    }
    // The successor of a task that was done counts as that task does.
    let mut were_done = were_done.clone();
    let mut next: Vec<String> = were_done.iter().cloned().collect();
    while let Some(id) = next.pop() {
        let successor = tasks.get(id.as_str()).and_then(|one| one.successor.clone());
        next.extend(successor.filter(|one| were_done.insert(one.clone())));
    }
    let mut found = Vec::new();
    for (entry, task) in file.tasks.iter().enumerate() {
        if !needs_its_dependencies(task) {
            continue;
        }
        let open = task
            .depends_on
            .iter()
            .filter_map(|id| tasks.get(id.as_str()));
        let open: Vec<String> = open
            .filter(|one| !one.is_done() && !were_done.contains(&one.id))
            .map(|one| format!("`{}` is {}", visible(&one.id), state(one)))
            .collect();
        if !open.is_empty() {
            let text = format!(
                "the dependencies do not allow the status `{}`: {}, and was never closed as `done`",
                task.status.name(),
                open.join(" and ")
            );
            found.push(Finding {
                needs_the_history: true,
                ..Finding::new(at(List::Tasks, entry, "status", None), text)
            });
        }
    }
    found
}

/// Whether a worker did the task, or does it now.
fn needs_its_dependencies(task: &Task) -> bool {
    match task.status {
        Status::Todo => false,
        Status::Doing | Status::Review => true,
        Status::Closed => task.outcome == Some(Outcome::Done),
    }
}

/// The status of a task, with the outcome of a closed one.
fn state(task: &Task) -> String {
    let status = task.status.name();
    task.outcome.filter(|_| !task.is_open()).map_or_else(
        || format!("`{status}`"),
        |outcome| format!("`{status}` as `{}`", outcome.name()),
    )
}
