//! The output of `task`.

use serde::Serialize;

use super::table::{Cell, Color, is_for_a_person, table};
use crate::config::place;
use crate::domain::task::ready::{Blocker, ListedDomain, ReadyTask};
use crate::domain::task::{Status, Task};
use crate::domain::text::visible;
use crate::protocol::{Failure, FileProblem, ListedTasks, ShownReady};

/// Print the domains, and after them one line for each task with its status first.
pub fn list(listed: &ListedTasks, as_json: bool) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        tasks: Vec<Fields<'a>>,
        domains: &'a [ListedDomain],
    }
    #[derive(Serialize)]
    struct Fields<'a> {
        #[serde(flatten)]
        task: &'a Task,
        ready: bool,
        blocked_by: Vec<&'a str>,
    }
    super::warn(&listed.warnings);
    if as_json {
        let tasks = listed.tasks.iter().map(|one| Fields {
            task: &one.task,
            ready: one.ready,
            blocked_by: ids(&one.blocked_by),
        });
        return super::json(&Object {
            tasks: tasks.collect(),
            domains: &listed.domains,
        });
    }
    let domains = listed.domains.iter().map(|domain| {
        vec![
            Cell::plain(&domain.id),
            Cell::plain(&in_one_line(&domain.summary)),
            Cell::plain(&domain.open.to_string()),
        ]
    });
    let tasks = listed.tasks.iter().map(|one| {
        let or_none = |text: Option<&str>| Cell::plain(text.unwrap_or("-"));
        let task = &one.task;
        vec![
            Cell::colored(task.status.name(), color_of(task.status)),
            Cell::plain(&task.id),
            or_none(task.track.as_deref()),
            or_none(task.session.as_deref()),
            Cell::plain(&with_causes(&one.blocked_by)),
            Cell::plain(&task.summary),
        ]
    });
    super::text(&parts(&[domains.collect(), tasks.collect()]))
}

/// Print one line for each ready task, by track, then for each blocked one, and a
/// warning for each path that several tracks change.
pub fn ready(shown: &ShownReady, as_json: bool) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        tracks: Vec<Track<'a>>,
        no_track: Vec<&'a str>,
        blocked: Vec<Blocked<'a>>,
        shared_paths: &'a [crate::domain::task::ready::SharedPath],
    }
    #[derive(Serialize)]
    struct Track<'a> {
        id: &'a str,
        dir: &'a str,
        worker: Option<&'a str>,
        ready: Vec<&'a str>,
    }
    #[derive(Serialize)]
    struct Blocked<'a> {
        id: &'a str,
        by: Vec<&'a str>,
    }
    fn names(tasks: &[ReadyTask]) -> Vec<&str> {
        tasks.iter().map(|task| task.id.as_str()).collect()
    }
    super::warn(&shown.warnings);
    let tasks = &shown.tasks;
    if as_json {
        let tracks = tasks.tracks.iter().map(|track| Track {
            id: &track.id,
            dir: &track.dir,
            worker: track.worker.as_deref(),
            ready: names(&track.ready),
        });
        let blocked = tasks.blocked.iter().map(|task| Blocked {
            id: &task.id,
            by: ids(&task.by),
        });
        return super::json(&Object {
            tracks: tracks.collect(),
            no_track: names(&tasks.no_track),
            blocked: blocked.collect(),
            shared_paths: &tasks.shared_paths,
        });
    }
    let row = |track: [&str; 3], task: &ReadyTask| {
        let mut row = vec![Cell::colored("ready", Color::Green)];
        row.extend(track.map(Cell::plain));
        row.extend([Cell::plain(&task.id), Cell::plain(&task.summary)]);
        row
    };
    let mut ready = Vec::new();
    for track in &tasks.tracks {
        let worker = track.worker.as_deref().unwrap_or("-");
        let own = track.ready.iter();
        ready.extend(own.map(|task| row([&track.id, &track.dir, worker], task)));
    }
    ready.extend(tasks.no_track.iter().map(|task| row(["-"; 3], task)));
    let blocked = tasks.blocked.iter().map(|task| {
        vec![
            Cell::colored("blocked", Color::Yellow),
            Cell::plain(&task.id),
            Cell::plain(&with_causes(&task.by)),
        ]
    });
    super::text(&parts(&[ready, blocked.collect()]))?;
    let warnings = tasks.shared_paths.iter().map(|shared| {
        format!(
            "the tracks {} change `{}`, so a later merge can conflict",
            shared.tracks.join(", "),
            shared.path
        )
    });
    super::warn(&warnings.collect::<Vec<_>>());
    Ok(())
}

/// Print one line for each problem on stdout.
pub fn problems(problems: &[FileProblem], as_json: bool) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        problems: &'a [FileProblem],
    }
    if as_json {
        return super::json(&Object { problems });
    }
    super::text(&lines(problems))
}

/// Print such lines on stderr.
pub fn warn_of(problems: &[FileProblem]) {
    super::message(&lines(problems));
}

fn lines(problems: &[FileProblem]) -> String {
    let line = |one: &FileProblem| {
        let place = place(&visible(&one.file), one.line);
        format!("{place}: {}\n", visible(&one.text))
    };
    problems.iter().map(line).collect()
}

/// Several tables. In a terminal, an empty line stands between two of them.
fn parts(parts: &[Vec<Vec<Cell>>]) -> String {
    let parts = parts.iter().filter(|rows| !rows.is_empty());
    let parts: Vec<String> = parts.map(|rows| table(rows)).collect();
    parts.join(if is_for_a_person() { "\n" } else { "" })
}

fn ids(blockers: &[Blocker]) -> Vec<&str> {
    blockers.iter().map(|one| one.id.as_str()).collect()
}

/// What a task waits for, each one with its cause.
fn with_causes(blockers: &[Blocker]) -> String {
    if blockers.is_empty() {
        return "-".to_owned();
    }
    let shown = blockers.iter().map(|one| {
        let cause = one.cause.as_ref().map(|cause| format!(" ({cause})"));
        format!("{}{}", one.id, cause.unwrap_or_default())
    });
    shown.collect::<Vec<_>>().join(", ")
}

/// A text of several lines as one.
fn in_one_line(text: &str) -> String {
    text.lines().map(str::trim).collect::<Vec<_>>().join(" ")
}

const fn color_of(status: Status) -> Color {
    match status {
        Status::Todo => Color::Blue,
        Status::Doing => Color::Green,
        Status::Review => Color::Yellow,
        Status::Closed => Color::Gray,
    }
}
