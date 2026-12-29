//! Which tasks can start, what each other one waits for, and what the lists show.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::history::History;
use super::path::shortest;
use super::{Entry, Status, Task, TaskFile};

/// What the program knows about a question that a task waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Answered,
    Open,
    /// No question has the id.
    Unknown,
    /// Its record is there, and nobody can read it.
    Damaged,
}

/// A task or an entry of `waits_for` that a task waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocker {
    pub id: String,
    /// Why it cannot settle without a new step.
    pub cause: Option<String>,
}

/// A task with what the program computes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedTask {
    /// Its domain is the one that counts.
    pub task: Task,
    pub ready: bool,
    pub blocked_by: Vec<Blocker>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedDomain {
    pub id: String,
    pub summary: String,
    /// The number of its open tasks.
    pub open: usize,
}

/// The tasks that a caller wants to see. An empty part takes each one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub statuses: Vec<Status>,
    pub track: Option<String>,
    pub domain: Option<String>,
}

/// The tasks that can start, and what waits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyTasks {
    /// Each track with a ready task.
    pub tracks: Vec<ReadyTrack>,
    pub no_track: Vec<ReadyTask>,
    pub blocked: Vec<BlockedTask>,
    pub shared_paths: Vec<SharedPath>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyTrack {
    pub id: String,
    pub dir: String,
    /// The running session that gets the next task.
    pub worker: Option<String>,
    pub ready: Vec<ReadyTask>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyTask {
    pub id: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedTask {
    pub id: String,
    pub by: Vec<Blocker>,
}

/// A path that tasks of several tracks change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedPath {
    pub path: String,
    pub tracks: Vec<String>,
}

/// A checked file, with what the program knows beside it.
pub struct Tasks<'a> {
    pub file: &'a TaskFile,
    pub decision: &'a dyn Fn(&str) -> Decision,
}

impl Tasks<'_> {
    /// What a task waits for now.
    pub fn blockers(&self, task: &Task) -> Vec<Blocker> {
        let entries = || task.waits_for.iter().filter_map(|entry| self.open(entry));
        match task.status {
            Status::Todo => {
                let before = task.depends_on.iter().filter_map(|id| self.not_done(id));
                before.chain(entries()).collect()
            }
            Status::Doing => entries().collect(),
            Status::Review | Status::Closed => Vec::new(),
        }
    }

    pub fn is_ready(&self, task: &Task) -> bool {
        task.status == Status::Todo && self.blockers(task).is_empty()
    }

    fn not_done(&self, id: &str) -> Option<Blocker> {
        let task = self.file.task(id);
        if task.is_some_and(Task::is_done) {
            return None;
        }
        // A closed task ends as `done` only after a new step.
        let outcome = task.filter(|task| !task.is_open());
        let outcome = outcome.and_then(|task| task.outcome);
        Some(Blocker {
            id: id.to_owned(),
            cause: outcome.map(|outcome| outcome.name().to_owned()),
        })
    }

    fn open(&self, entry: &Entry) -> Option<Blocker> {
        let cause = match entry {
            Entry::Decision(id) => match (self.decision)(id) {
                Decision::Answered => return None,
                Decision::Open => None,
                Decision::Unknown => Some("no question has this id"),
                Decision::Damaged => Some("the record of the question is damaged"),
            },
            // The program keeps no script yet.
            Entry::Script(_) => Some("no script has this id"),
            Entry::Reboot => None,
        };
        Some(Blocker {
            id: entry.to_string(),
            cause: cause.map(str::to_owned),
        })
    }

    /// Each domain, in the order of the file.
    pub fn domains(&self) -> Vec<ListedDomain> {
        let open = |id: &str| {
            let open = self.file.tasks.iter().filter(|task| task.is_open());
            open.filter(|task| self.file.domain_of(task) == Some(id))
                .count()
        };
        let domains = self.file.domains.iter().map(|domain| ListedDomain {
            id: domain.id.clone(),
            summary: domain.summary.clone(),
            open: open(&domain.id),
        });
        domains.collect()
    }

    /// The tasks that fit a filter, by status, and then in the order of the file.
    pub fn list(&self, filter: &Filter) -> Vec<ListedTask> {
        let fits = |task: &&Task| {
            let has = |wanted: &Option<String>, own: Option<&str>| {
                wanted.is_none() || wanted.as_deref() == own
            };
            (filter.statuses.is_empty() || filter.statuses.contains(&task.status))
                && has(&filter.track, task.track.as_deref())
                && has(&filter.domain, self.file.domain_of(task))
        };
        let mut tasks: Vec<&Task> = self.file.tasks.iter().filter(fits).collect();
        tasks.sort_by_key(|task| task.status);
        let listed = tasks.into_iter().map(|task| ListedTask {
            ready: self.is_ready(task),
            blocked_by: self.blockers(task),
            task: Task {
                domain: self.file.domain_of(task).map(str::to_owned),
                ..task.clone()
            },
        });
        listed.collect()
    }

    /// The ready tasks by track. `is_running` says whether a session runs.
    pub fn ready(&self, history: &History, is_running: &dyn Fn(&str) -> bool) -> ReadyTasks {
        let ready = |track: Option<&str>| -> Vec<ReadyTask> {
            let own = self.file.tasks.iter();
            let own = own.filter(|task| task.track.as_deref() == track && self.is_ready(task));
            own.map(|task| ReadyTask {
                id: task.id.clone(),
                summary: task.summary.clone(),
            })
            .collect()
        };
        let tracks = self.file.tracks.iter().map(|track| ReadyTrack {
            id: track.id.clone(),
            dir: track.dir.clone(),
            worker: worker(self.file, &track.id, history, is_running).map(str::to_owned),
            ready: ready(Some(&track.id)),
        });
        let blocked = self.file.tasks.iter();
        let blocked = blocked.filter(|task| task.status == Status::Todo && !self.is_ready(task));
        ReadyTasks {
            tracks: tracks.filter(|track| !track.ready.is_empty()).collect(),
            no_track: ready(None),
            blocked: blocked
                .map(|task| BlockedTask {
                    id: task.id.clone(),
                    by: self.blockers(task),
                })
                .collect(),
            shared_paths: self.shared_paths(),
        }
    }

    /// The paths that the ready and the running tasks of two or more tracks change.
    fn shared_paths(&self) -> Vec<SharedPath> {
        let mut tracks: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for task in &self.file.tasks {
            let Some(track) = &task.track else {
                continue;
            };
            if task.status == Status::Doing || self.is_ready(task) {
                for path in task.touches.iter().filter_map(|path| shortest(path)) {
                    let own = tracks.entry(path).or_default();
                    if !own.contains(track) {
                        own.push(track.clone());
                    }
                }
            }
        }
        let shared = tracks.into_iter().filter(|(_, tracks)| tracks.len() > 1);
        shared
            .map(|(path, tracks)| SharedPath { path, tracks })
            .collect()
    }
}

/// The running session that gets the next task of a track: of the ones with no task
/// in `doing`, the one that got a task of the track last. When none is free, it is
/// the one of all that got one last.
pub fn worker<'a>(
    file: &'a TaskFile,
    track: &str,
    history: &'a History,
    is_running: &dyn Fn(&str) -> bool,
) -> Option<&'a str> {
    let is_free = |session: &str| {
        let mut own = file.tasks.iter();
        !own.any(|task| task.status == Status::Doing && task.session.as_deref() == Some(session))
    };
    let own = file.tasks.iter().enumerate();
    let own = own.filter(|(_, task)| task.track.as_deref() == Some(track));
    let got = own.flat_map(|(place, task)| {
        let starts = history.of(&task.id).iter();
        let starts = starts.filter(|one| one.to == Status::Doing);
        let last = starts.clone().next_back().map(|one| one.at.as_str());
        let before =
            starts.filter_map(|one| Some((Some(one.at.as_str()), one.session.as_deref()?)));
        let now = task.session.as_deref().map(|session| (last, session));
        before
            .chain(now)
            .map(move |(at, session)| (at, place, session))
    });
    got.filter(|(_, _, session)| is_running(session))
        .max_by_key(|(at, place, session)| (is_free(session), *at, *place))
        .map(|(_, _, session)| session)
}

#[cfg(test)]
mod tests {
    use super::super::{Outcome, Track};
    use super::*;

    fn task(id: &str, status: Status, track: Option<&str>) -> Task {
        Task {
            id: id.to_owned(),
            track: track.map(str::to_owned),
            domain: None,
            branch: None,
            agent: None,
            summary: format!("The part {id}."),
            order: "Do it.".to_owned(),
            done_when: "It works.".to_owned(),
            status,
            depends_on: Vec::new(),
            touches: Vec::new(),
            waits_for: Vec::new(),
            session: None,
            dir: None,
            note: None,
            outcome: None,
            closed_at: None,
            successor: None,
        }
    }

    fn closed(id: &str, outcome: Outcome) -> Task {
        Task {
            outcome: Some(outcome),
            ..task(id, Status::Closed, None)
        }
    }

    fn decision(id: &str) -> Decision {
        match id {
            "d1" => Decision::Answered,
            "d2" => Decision::Open,
            "d3" => Decision::Damaged,
            _ => Decision::Unknown,
        }
    }

    /// What a task waits for, with the causes in brackets.
    fn waits(file: &TaskFile, id: &str) -> Vec<String> {
        let tasks = Tasks {
            file,
            decision: &decision,
        };
        let shown = |one: Blocker| match one.cause {
            Some(cause) => format!("{} ({cause})", one.id),
            None => one.id,
        };
        let blockers = tasks.blockers(file.task(id).unwrap());
        blockers.into_iter().map(shown).collect()
    }

    // VERIFIES tasks:readiness-is-computed
    #[test]
    fn a_task_waits_for_each_thing_that_is_not_settled() {
        let mut waiting = task("waiting", Status::Todo, None);
        waiting.depends_on = ["open", "done", "cut"].map(str::to_owned).into();
        let entries = [
            "decision:d1",
            "decision:d2",
            "decision:d3",
            "decision:d4",
            "script:s1",
            "reboot",
        ];
        waiting.waits_for = entries.map(|text| Entry::parse(text).unwrap()).into();
        let mut file = TaskFile {
            tasks: vec![
                waiting,
                task("open", Status::Review, None),
                closed("done", Outcome::Done),
                closed("cut", Outcome::Cut),
            ],
            ..TaskFile::default()
        };
        let entries = [
            "decision:d2",
            "decision:d3 (the record of the question is damaged)",
            "decision:d4 (no question has this id)",
            "script:s1 (no script has this id)",
            "reboot",
        ];
        let all = [&["open", "cut (cut)"][..], &entries].concat();
        assert_eq!(waits(&file, "waiting"), all);
        // Its dependencies let it start, and an entry can come later.
        file.tasks[0].status = Status::Doing;
        assert_eq!(waits(&file, "waiting"), entries);
        for status in [Status::Review, Status::Closed] {
            file.tasks[0].status = status;
            assert_eq!(waits(&file, "waiting"), Vec::<String>::new());
        }
        assert_eq!(waits(&file, "open"), Vec::<String>::new());
    }

    fn history(text: &str) -> History {
        serde_json::from_str(text).unwrap()
    }

    // VERIFIES tasks:worker-stays-in-its-track
    #[test]
    fn the_worker_of_a_track_is_the_last_free_one() {
        let with = |id: &str, status, session: &str| Task {
            session: Some(session.to_owned()),
            ..task(id, status, Some("login"))
        };
        let start = |at: &str, session: &str| {
            format!(
                r#"[{{"at":"2026-12-28T0{at}:00:00Z","by":"c","from":"todo","to":"doing","session":"{session}"}}]"#
            )
        };
        let mut file = TaskFile {
            tasks: vec![
                with("one", Status::Review, "robin"),
                with("two", Status::Review, "wren"),
                with("three", Status::Doing, "lark"),
                task("four", Status::Closed, Some("login")),
                with("other", Status::Review, "crow"),
            ],
            ..TaskFile::default()
        };
        file.tasks[4].track = Some("docs".to_owned());
        let times = history(&format!(
            r#"{{"changes":{{"one":{},"two":{},"three":{},"four":{}}}}}"#,
            start("3", "robin"),
            start("2", "wren"),
            start("4", "lark"),
            start("1", "finch")
        ));
        let worker = |running: &[&str]| {
            let runs = |name: &str| running.contains(&name);
            worker(&file, "login", &times, &runs).map(str::to_owned)
        };
        let is = |name: &str| Some(name.to_owned());
        assert_eq!(
            worker(&["robin", "wren", "lark", "finch", "crow"]),
            is("robin")
        );
        assert_eq!(worker(&["wren", "lark", "finch"]), is("wren"));
        // A closed task names no session, and its history does.
        assert_eq!(worker(&["lark", "finch"]), is("finch"));
        assert_eq!(worker(&["lark", "crow"]), is("lark"));
        assert_eq!(worker(&["crow"]), None);
    }

    // VERIFIES tasks:ready-tasks-by-track
    #[test]
    fn only_a_ready_or_a_running_task_shares_a_path() {
        let on = |id: &str, status, track: Option<&str>| Task {
            touches: vec!["src/a.rs".to_owned()],
            ..task(id, status, track)
        };
        let shared = |tasks: Vec<Task>| {
            let track = |id: &str| Track {
                id: id.to_owned(),
                domain: None,
                summary: "x".to_owned(),
                branch: None,
                dir: "/a".to_owned(),
            };
            let file = TaskFile {
                tracks: vec![track("one"), track("two")],
                tasks,
                ..TaskFile::default()
            };
            let tasks = Tasks {
                file: &file,
                decision: &decision,
            };
            let ready = tasks.ready(&History::default(), &|_| false);
            let paths = ready.shared_paths.into_iter();
            paths.map(|one| one.tracks.join(" ")).collect::<Vec<_>>()
        };
        let first = || on("first", Status::Todo, Some("one"));
        let other = |status| shared(vec![first(), on("other", status, Some("two"))]);
        assert_eq!(other(Status::Todo), ["one two"]);
        assert_eq!(other(Status::Doing), ["one two"]);
        assert_eq!(other(Status::Review), Vec::<String>::new());
        assert_eq!(other(Status::Closed), Vec::<String>::new());
        let same = on("other", Status::Todo, Some("one"));
        assert_eq!(shared(vec![first(), same]), Vec::<String>::new());
        let none = on("other", Status::Todo, None);
        assert_eq!(shared(vec![first(), none]), Vec::<String>::new());
        let mut other_form = on("other", Status::Todo, Some("two"));
        other_form.touches = vec!["./src/b/..//a.rs".to_owned()];
        assert_eq!(shared(vec![first(), other_form]), ["one two"]);
        let mut blocked = on("other", Status::Todo, Some("two"));
        blocked.waits_for = vec![Entry::Reboot];
        assert_eq!(shared(vec![first(), blocked]), Vec::<String>::new());
    }
}
