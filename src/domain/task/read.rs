//! The task file as a person or the program wrote it.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;

use super::node::{Key, Node, Value, parse};
use super::path::{is_full, shortest};
use super::problem::{List, Place, Problem, check};
use super::restart::Reading;
use super::{Domain, Entry, Outcome, Status, Task, TaskFile, Track, VERSION, is_slug};
use crate::domain::text::visible;

/// A file with no problem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub file: TaskFile,
    /// Whether a status counts as allowed only because nobody can read the history.
    pub needs_the_history: bool,
}

/// A file with a problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    /// Every problem at once, in the order of the lines.
    pub problems: Vec<Problem>,
    /// What the file says, where each value has its right form. A command can then
    /// correct the problem.
    pub file: Option<TaskFile>,
    /// What it says about the entries `reboot`.
    pub reading: Reading,
}

/// Read a file and run each check. `were_done` holds each task that was closed as `done` at some
/// time, or `None` where the history cannot be read.
pub fn read(text: &[u8], were_done: Option<&BTreeSet<String>>) -> Result<Checked, Box<Wrong>> {
    let mut reader = Reader {
        problems: Vec::new(),
        lines: BTreeMap::new(),
        were_done: were_done.cloned().unwrap_or_default(),
        unsure: BTreeSet::new(),
        has_each_task: true,
    };
    let file = match parse(text) {
        Ok(root) => reader.file(root),
        Err(problem) => {
            return Err(Box::new(Wrong {
                problems: vec![problem],
                file: None,
                reading: Reading::default(),
            }));
        }
    };
    let (undecided, found): (Vec<_>, Vec<_>) = check(&file, &reader.were_done)
        .into_iter()
        .partition(|one| one.needs_the_history && were_done.is_none());
    let mut problems = std::mem::take(&mut reader.problems);
    let has_its_form = problems.is_empty();
    problems.extend(
        found
            .into_iter()
            .map(|one| Problem::new(reader.line_of(one.place), one.text)),
    );
    problems.sort_by_key(|one| one.line);
    if problems.is_empty() {
        Ok(Checked {
            file,
            needs_the_history: !undecided.is_empty(),
        })
    } else {
        let is_sure = |task| !reader.unsure.contains(&task);
        Err(Box::new(Wrong {
            problems,
            reading: Reading::of(&file, is_sure, reader.has_each_task),
            file: has_its_form.then_some(file),
        }))
    }
}

/// It goes on after each problem, with a value that causes no other one.
struct Reader {
    problems: Vec<Problem>,
    lines: BTreeMap<Place, usize>,
    /// With each task whose status cannot be read, because nobody knows whether it
    /// is done.
    were_done: BTreeSet<String>,
    /// The number of each task with a problem in `waits_for`.
    unsure: BTreeSet<usize>,
    /// Whether each entry of `tasks` is a task.
    has_each_task: bool,
}

/// The fields of one entry.
struct Fields {
    list: List,
    entry: usize,
    /// The line where the entry starts.
    line: usize,
    values: Vec<(Key, Node)>,
}

impl Reader {
    fn report(&mut self, line: usize, text: impl Into<String>) {
        self.problems.push(Problem::new(line, text));
    }

    fn line_of(&self, place: Place) -> usize {
        let field = Place {
            item: None,
            ..place
        };
        let line = self.lines.get(&place).or_else(|| self.lines.get(&field));
        line.copied().unwrap_or(1)
    }

    fn file(&mut self, root: Node) -> TaskFile {
        let Value::Map(mut values) = root.value else {
            let text = "the file holds no mapping with `version`, `tracks`, and `tasks`";
            self.report(root.line, text);
            return TaskFile::default();
        };
        self.names(&mut values, "the file");
        match take(&mut values, "version") {
            Some((_, node)) if node.value == Value::Number(VERSION) => {}
            Some((_, node)) => self.report(node.line, "`version` is not 1"),
            None => self.report(1, "the file has no `version`"),
        }
        let domains = self.entries(&mut values, List::Domains, "domains", false);
        let tracks = self.entries(&mut values, List::Tracks, "tracks", true);
        let tasks = self.entries(&mut values, List::Tasks, "tasks", true);
        for (key, _) in values {
            let name = key.name.unwrap_or_default();
            self.report(
                key.line,
                format!("the file has no field `{}`", visible(&name)),
            );
        }
        let mut file = TaskFile::default();
        self.has_each_task &= tasks.is_some();
        let (has_domains, has_tracks) = (domains.is_some(), tracks.is_some());
        for fields in domains.unwrap_or_default() {
            file.domains.push(self.domain(fields));
        }
        for fields in tracks.unwrap_or_default() {
            file.tracks.push(self.track(fields));
        }
        for fields in tasks.unwrap_or_default() {
            file.tasks.push(self.task(fields));
        }
        // Without the list, each name in it looks unknown.
        if !has_domains {
            file.tracks.iter_mut().for_each(|one| one.domain = None);
            file.tasks.iter_mut().for_each(|one| one.domain = None);
        }
        if !has_tracks {
            file.tasks.iter_mut().for_each(|one| one.track = None);
        }
        file
    }

    /// Report each field whose name is no text or stands there already, and take it out.
    /// The first one of a repeated field stays.
    fn names(&mut self, values: &mut Vec<(Key, Node)>, of: &str) {
        let mut known = BTreeSet::new();
        values.retain(|(key, _)| {
            let text = match &key.name {
                None => format!("the name of a field of {of} is no text"),
                Some(name) if !known.insert(name.clone()) => {
                    format!("{of} has the field `{}` already", visible(name))
                }
                Some(_) => return true,
            };
            self.report(key.line, text);
            false
        });
    }

    /// The entries of a list, or `None` where the list cannot be read.
    fn entries(
        &mut self,
        values: &mut Vec<(Key, Node)>,
        list: List,
        name: &str,
        is_required: bool,
    ) -> Option<Vec<Fields>> {
        let Some((_, node)) = take(values, name) else {
            if is_required {
                self.report(1, format!("the file has no list `{name}`"));
                return None;
            }
            return Some(Vec::new());
        };
        let Value::List(nodes) = node.value else {
            self.report(node.line, format!("`{name}` is no list"));
            return None;
        };
        let mut entries = Vec::new();
        for Node { line, value } in nodes {
            if let Value::Map(mut values) = value {
                self.names(&mut values, &format!("the {}", list.one()));
                entries.push(Fields {
                    list,
                    entry: entries.len(),
                    line,
                    values,
                });
            } else {
                self.report(line, format!("the {} has no fields", list.one()));
                self.has_each_task &= list != List::Tasks;
            }
        }
        Some(entries)
    }

    fn domain(&mut self, mut fields: Fields) -> Domain {
        let domain = Domain {
            id: self.id(&mut fields),
            summary: self.required(&mut fields, "summary"),
        };
        self.no_other(fields);
        domain
    }

    fn track(&mut self, mut fields: Fields) -> Track {
        let track = Track {
            id: self.id(&mut fields),
            domain: self.reference(&mut fields, "domain"),
            summary: self.line(&mut fields, "summary"),
            branch: self.optional(&mut fields, "branch"),
            dir: self.required(&mut fields, "dir"),
        };
        self.of_a_folder(&fields, &track.id, Some(&track.dir));
        self.no_other(fields);
        track
    }

    fn task(&mut self, mut fields: Fields) -> Task {
        let of = &mut fields;
        let id = self.id(of);
        let status = self.word(of, "status", Status::parse, &Status::ALL.map(Status::name));
        let outcome = self.word_if_any(
            of,
            "outcome",
            Outcome::parse,
            &Outcome::ALL.map(Outcome::name),
        );
        let mut task = Task {
            track: self.reference(of, "track"),
            domain: self.reference(of, "domain"),
            branch: self.optional(of, "branch"),
            agent: self.optional(of, "agent"),
            summary: self.line(of, "summary"),
            order: self.required(of, "order"),
            done_when: self.required(of, "done_when"),
            status: status.unwrap_or(Status::Closed),
            depends_on: self.references(of, "depends_on"),
            touches: self.paths(of, &id),
            waits_for: self.waits_for(of),
            session: self.optional(of, "session"),
            dir: self.optional(of, "dir"),
            note: self.optional(of, "note"),
            outcome: outcome.unwrap_or_default(),
            closed_at: self.time(of, "closed_at"),
            successor: self.reference(of, "successor"),
            id,
        };
        self.of_a_folder(&fields, &task.id, task.dir.as_deref());
        let is_known = status.is_some() && outcome.is_ok();
        if is_known {
            self.of_the_status(&fields, &task);
        }
        if !is_known || task.status == Status::Closed && task.outcome.is_none() {
            // A cut task needs nothing, and it counts as done for the tasks after it.
            task.status = Status::Closed;
            task.outcome = Some(Outcome::Cut);
            self.were_done.insert(task.id.clone());
        }
        self.no_other(fields);
        task
    }

    /// Report each field that the status or the outcome needs.
    fn of_the_status(&mut self, fields: &Fields, task: &Task) {
        let needed: &[&'static str] = match (task.status, task.outcome) {
            (Status::Todo, _) => &[],
            (Status::Doing | Status::Review, _) => &["session", "dir"],
            (Status::Closed, Some(Outcome::Reshaped)) => &["outcome", "closed_at", "successor"],
            (Status::Closed, _) => &["outcome", "closed_at"],
        };
        for field in needed {
            // A value that cannot be read has its own problem.
            let place = fields.place(field);
            let is_empty = match *field {
                "session" => task.session.as_deref() == Some(""),
                "dir" => task.dir.as_deref() == Some(""),
                _ => false,
            };
            if !self.lines.contains_key(&place) {
                let word = task.outcome.filter(|_| *field == "successor");
                let word = word.map_or_else(|| task.status.name(), Outcome::name);
                let text = format!("the task has no `{field}`, which `{word}` needs");
                self.report(fields.line, text);
            } else if is_empty {
                self.report(self.line_of(place), format!("`{field}` is empty"));
            }
        }
    }

    /// Report each field that nobody took.
    fn no_other(&mut self, fields: Fields) {
        let one = fields.list.one();
        for (key, _) in fields.values {
            let name = key.name.unwrap_or_default();
            self.report(
                key.line,
                format!("a {one} has no field `{}`", visible(&name)),
            );
        }
    }

    /// Take a value, and keep its line.
    fn value(&mut self, fields: &mut Fields, name: &'static str) -> Option<Node> {
        let (key, node) = take(&mut fields.values, name)?;
        self.lines.insert(fields.place(name), key.line);
        Some(node)
    }

    fn missing(&mut self, fields: &Fields, name: &str) {
        let text = format!("the {} has no `{name}`", fields.list.one());
        self.report(fields.line, text);
    }

    /// The text of a value.
    fn text(&mut self, node: Node, name: &str) -> Option<String> {
        let what = match node.value {
            Value::Text(text) => return Some(text),
            Value::Nothing => "has no value",
            Value::Number(_) | Value::Other => "is no text. Put the value in quotes",
            Value::List(_) | Value::Map(_) => "is no text",
        };
        self.report(node.line, format!("`{name}` {what}"));
        None
    }

    fn optional(&mut self, fields: &mut Fields, name: &'static str) -> Option<String> {
        let node = self.value(fields, name)?;
        self.text(node, name)
    }

    /// A text that must be there. It is empty after a problem.
    fn required(&mut self, fields: &mut Fields, name: &'static str) -> String {
        let Some(node) = self.value(fields, name) else {
            self.missing(fields, name);
            return String::new();
        };
        let line = node.line;
        let text = self.text(node, name);
        if text.as_deref() == Some("") {
            self.report(line, format!("`{name}` is empty"));
        }
        text.unwrap_or_default()
    }

    /// A text in one line.
    fn line(&mut self, fields: &mut Fields, name: &'static str) -> String {
        let mut text = self.required(fields, name);
        // A block of one line ends with a line end too.
        if text.ends_with('\n') {
            text.pop();
        }
        if text.contains(['\n', '\r']) {
            let line = self.line_of(fields.place(name));
            self.report(line, format!("`{name}` has more than one line"));
        }
        text
    }

    fn id(&mut self, fields: &mut Fields) -> String {
        let text = self.required(fields, "id");
        if !text.is_empty() && !is_slug(&text) {
            let line = self.line_of(fields.place("id"));
            self.report(line, no_id(&text));
        }
        text
    }

    /// The id of another entry.
    fn reference(&mut self, fields: &mut Fields, name: &'static str) -> Option<String> {
        let id = self.optional(fields, name)?;
        if is_slug(&id) {
            return Some(id);
        }
        let line = self.line_of(fields.place(name));
        self.report(line, no_id(&id));
        None
    }

    /// Each value of a list, with its line.
    fn list(&mut self, fields: &mut Fields, name: &'static str) -> Option<Vec<(usize, String)>> {
        let node = self.value(fields, name)?;
        let Value::List(nodes) = node.value else {
            self.report(node.line, format!("`{name}` is no list"));
            return Some(Vec::new());
        };
        let mut texts = Vec::new();
        for node in nodes {
            let line = node.line;
            texts.extend(self.text(node, name).map(|text| (line, text)));
        }
        Some(texts)
    }

    /// The values of a list that must be there.
    fn required_list(&mut self, fields: &mut Fields, name: &'static str) -> Vec<(usize, String)> {
        self.list(fields, name).unwrap_or_else(|| {
            self.missing(fields, name);
            Vec::new()
        })
    }

    fn references(&mut self, fields: &mut Fields, name: &'static str) -> Vec<String> {
        let mut ids = Vec::new();
        for (line, id) in self.required_list(fields, name) {
            if is_slug(&id) {
                let item = Some(ids.len());
                let place = Place {
                    item,
                    ..fields.place(name)
                };
                self.lines.insert(place, line);
                ids.push(id);
            } else {
                self.report(line, no_id(&id));
            }
        }
        ids
    }

    /// The paths of a task, each one as the file names it.
    fn paths(&mut self, fields: &mut Fields, task: &str) -> Vec<String> {
        let mut paths = Vec::new();
        for (line, path) in self.required_list(fields, "touches") {
            if !path.is_empty() && shortest(&path).is_some() {
                paths.push(path);
                continue;
            }
            let (path, task) = (visible(&path), visible(task));
            let text = format!(
                "the path `{path}` in `touches` of the task `{task}` is no path in the project"
            );
            self.report(line, text);
        }
        paths
    }

    /// Report a folder that nobody can find from the task file.
    fn of_a_folder(&mut self, fields: &Fields, id: &str, dir: Option<&str>) {
        let Some(dir) = dir.filter(|dir| !dir.is_empty() && !is_full(dir)) else {
            return;
        };
        let line = self.line_of(fields.place("dir"));
        let (one, id, dir) = (fields.list.one(), visible(id), visible(dir));
        let text = format!(
            "the path `{dir}` in `dir` of the {one} `{id}` starts with neither `/` nor `~/`"
        );
        self.report(line, text);
    }

    fn waits_for(&mut self, fields: &mut Fields) -> Vec<Entry> {
        let mut entries = Vec::new();
        let problems = self.problems.len();
        for (line, text) in self.list(fields, "waits_for").unwrap_or_default() {
            match Entry::parse(&text) {
                Ok(entry) => entries.push(entry),
                Err(error) => {
                    let text = format!("`{}` in `waits_for` is wrong: {error}", visible(&text));
                    self.report(line, text);
                }
            }
        }
        if self.problems.len() > problems {
            self.unsure.insert(fields.entry);
        }
        entries
    }

    /// A time, in UTC as the program writes it.
    fn time(&mut self, fields: &mut Fields, name: &'static str) -> Option<String> {
        let text = self.optional(fields, name)?;
        if let Ok(time) = text.parse::<Timestamp>() {
            return Some(format!("{time:.0}"));
        }
        let line = self.line_of(fields.place(name));
        let text = format!("`{name}` is no date and time such as `2026-12-28T09:12:00Z`");
        self.report(line, text);
        None
    }

    /// One word of a list that must be there, or `None` after a problem.
    fn word<T>(
        &mut self,
        fields: &mut Fields,
        name: &'static str,
        parse: impl Fn(&str) -> Option<T>,
        words: &[&str],
    ) -> Option<T> {
        let word = self.word_if_any(fields, name, parse, words);
        if word.as_ref().is_ok_and(Option::is_none) {
            self.missing(fields, name);
        }
        word.ok().flatten()
    }

    /// One word of a list. The error says that the problem is reported.
    fn word_if_any<T>(
        &mut self,
        fields: &mut Fields,
        name: &'static str,
        parse: impl Fn(&str) -> Option<T>,
        words: &[&str],
    ) -> Result<Option<T>, ()> {
        let Some(node) = self.value(fields, name) else {
            return Ok(None);
        };
        let line = node.line;
        let text = self.text(node, name).ok_or(())?;
        if let Some(word) = parse(&text) {
            return Ok(Some(word));
        }
        let words: Vec<String> = words.iter().map(|word| format!("`{word}`")).collect();
        let (text, words) = (visible(&text), words.join(", "));
        self.report(
            line,
            format!("`{name}` is `{text}`, and not one of {words}"),
        );
        Err(())
    }
}

impl Fields {
    const fn place(&self, field: &'static str) -> Place {
        Place {
            list: self.list,
            entry: self.entry,
            field,
            item: None,
        }
    }
}

fn take(values: &mut Vec<(Key, Node)>, name: &str) -> Option<(Key, Node)> {
    let place = values
        .iter()
        .position(|(key, _)| key.name.as_deref() == Some(name))?;
    Some(values.remove(place))
}

fn no_id(text: &str) -> String {
    let text = visible(text);
    format!("`{text}` is no id, which has lowercase words with dashes")
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use proptest::prelude::*;

    use super::super::node::LARGEST;
    use super::*;

    const HEAD: &str = "version: 1\ntracks: []\ntasks:\n";

    /// A task in seven lines, with more lines after them.
    fn task(id: &str, status: &str, depends_on: &str, more: &str) -> String {
        format!(
            "  - id: {id}\n    summary: \"The part {id}.\"\n    order: \"Do it.\"\n    \
             done_when: \"It works.\"\n    status: {status}\n    depends_on: [{depends_on}]\n    \
             touches: []\n{more}"
        )
    }

    const RUNS: &str = "    session: robin\n    dir: ~/shop\n";
    const DONE: &str = "    outcome: done\n    closed_at: 2026-12-28T09:12:00Z\n";
    const CUT: &str = "    outcome: cut\n    closed_at: 2026-12-28T09:12:00Z\n";

    fn known(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    /// The line of each problem, and a word of its text.
    #[track_caller]
    fn has(text: &str, were_done: &[&str], expected: &[(usize, &str)]) {
        let problems = read(text.as_bytes(), Some(&known(were_done)));
        let problems = problems.err().map_or_else(Vec::new, |one| one.problems);
        let lines: Vec<usize> = problems.iter().map(|one| one.line).collect();
        let wanted: Vec<usize> = expected.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, wanted, "{problems:#?}\n{text}");
        for (problem, (_, word)) in problems.iter().zip(expected) {
            assert!(problem.text.contains(word), "{word}: {problem:?}");
        }
    }

    fn tasks(tasks: &[String]) -> String {
        format!("{HEAD}{}", tasks.concat())
    }

    #[test]
    fn each_field_of_the_contract_is_read() {
        let text = "\
version: 1
domains:
  - id: public-api
    summary: \"The public endpoints.\"
tracks:
  - id: limits
    domain: public-api
    summary: \"Limit the calls.\"
    branch: limits
    dir: ~/Projects/shop@limits
tasks:
  - id: limit-the-search
    track: limits
    domain: public-api
    branch: \"2\"
    agent: robin
    summary: |
      Limit the calls.
    order: |
      First this.
      Then that.
    done_when: yes
    status: closed
    depends_on: []
    touches: [src/http/limit.rs]
    waits_for: [\"decision:d12\", script:s7, reboot]
    session: worker-limit
    dir: ~/Projects/shop@limits
    note: \"Slowly.\"
    outcome: reshaped
    closed_at: 2026-12-28T11:12:00+02:00
    successor: limit-the-search
";
        let checked = read(text.as_bytes(), Some(&known(&[]))).unwrap();
        let text = |text: &str| Some(text.to_owned());
        assert_eq!(checked.file.domains[0].summary, "The public endpoints.");
        assert_eq!(
            checked.file.tracks,
            [Track {
                id: "limits".to_owned(),
                domain: text("public-api"),
                summary: "Limit the calls.".to_owned(),
                branch: text("limits"),
                dir: "~/Projects/shop@limits".to_owned(),
            }]
        );
        assert_eq!(
            checked.file.tasks,
            [Task {
                id: "limit-the-search".to_owned(),
                track: text("limits"),
                domain: text("public-api"),
                branch: text("2"),
                agent: text("robin"),
                summary: "Limit the calls.".to_owned(),
                order: "First this.\nThen that.\n".to_owned(),
                done_when: "yes".to_owned(),
                status: Status::Closed,
                depends_on: Vec::new(),
                touches: vec!["src/http/limit.rs".to_owned()],
                waits_for: vec![
                    Entry::Decision("d12".to_owned()),
                    Entry::Script("s7".to_owned()),
                    Entry::Reboot,
                ],
                session: text("worker-limit"),
                dir: text("~/Projects/shop@limits"),
                note: text("Slowly."),
                outcome: Some(Outcome::Reshaped),
                closed_at: text("2026-12-28T09:12:00Z"),
                successor: text("limit-the-search"),
            }]
        );
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_text_below_anchors_counts_like_each_other_text() {
        let status = "status: todo, depends_on: []";
        let start = "&root\nversion: 1\ntracks: []\ntasks: &tasks\n- &first\n  id: first\n";
        let rest = "  order: x\n  done_when: x\n  status: todo\n  depends_on: []\n  touches: []\n";
        // A block text, and one whose signs have more bytes than the file shows. The
        // file has almost 16 MiB with each alias written out.
        let texts = [
            (format!("|\n    {}", "x".repeat(20_000)), 400),
            (format!("\"{}\"", "\\L".repeat(10_000)), 270),
        ];
        for (text, count) in texts {
            let own = |number| {
                format!(
                    "- &t{number} {{id: t{number}, summary: x, order: *text, done_when: *text, \
                     {status}, touches: &p{number} [x]}}\n"
                )
            };
            let others: String = (0..count).map(own).collect();
            let text = format!("{start}  summary: &text {text}\n{rest}{others}");
            let checked = read(text.as_bytes(), None).unwrap();
            assert_eq!(checked.file.tasks.len(), count + 1);
        }
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_large_file_with_the_right_shape_has_no_problem() {
        let rest = "summary: x, order: x, done_when: x, status: todo, depends_on: []";
        let many = (0..11_500).map(|number| format!("- {{id: t{number}, {rest}, touches: []}}\n"));
        let many = format!("{HEAD}{}", many.collect::<Vec<_>>().concat());
        let aliases = "*a,".repeat(51_000);
        let one = format!("{HEAD}- {{id: north, {rest}, touches: [&a src/a.rs,{aliases}]}}\n");
        // Each value stands below four anchors.
        let values = "x,".repeat(199_900);
        let anchored = format!("&root\n{HEAD}").replace("tasks:", "tasks: &tasks");
        let below =
            format!("{anchored}- &north {{id: north, {rest}, touches: &paths [{values}]}}\n");
        for (text, count) in [(many, 11_500), (one, 1), (below, 1)] {
            let checked = read(text.as_bytes(), None).unwrap();
            assert_eq!(checked.file.tasks.len(), count);
        }
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn each_wrong_shape_names_its_line() {
        has("", &[], &[(1, "no mapping")]);
        has("tasks: []\n", &[], &[(1, "version"), (1, "tracks")]);
        let text = "version: 2\ntracks: 1\ntasks: []\nspeed: 1\n";
        has(text, &[], &[(1, "version"), (2, "tracks"), (4, "speed")]);
        has(&format!("{HEAD}  - north\n"), &[], &[(4, "task")]);

        let one = |from: &str, to: &str| tasks(&[task("north", "todo", "", "").replace(from, to)]);
        has(&one("north\n", "North Side\n"), &[], &[(4, "North Side")]);
        has(&one("\"The part north.\"", "\"\""), &[], &[(5, "empty")]);
        has(&one("part north.", "part\\nnorth."), &[], &[(5, "line")]);
        has(&one("    order: \"Do it.\"\n", ""), &[], &[(4, "`order`")]);
        has(&one("\"Do it.\"", "7"), &[], &[(6, "quotes")]);
        has(&one("\"Do it.\"", ""), &[], &[(6, "no value")]);
        has(&one("status: todo", "status: late"), &[], &[(8, "late")]);
        has(
            &one("depends_on: []", "depends_on: a"),
            &[],
            &[(9, "no list")],
        );
        for path in ["/etc", "~/etc", "src/../../etc", "''"] {
            let said = path.trim_matches('\'');
            let said = format!("the path `{said}` in `touches` of the task `north`");
            let text = one("touches: []", &format!("touches: [{path}]"));
            has(&text, &[], &[(10, &said)]);
        }
        has(
            &one("touches: []", "touches: []\n    dir: shop"),
            &[],
            &[(11, "the path `shop` in `dir` of the task `north`")],
        );
        has(
            "version: 1\ntracks:\n  - {id: login, summary: x,\n     dir: ../a}\ntasks: []\n",
            &[],
            &[(4, "the path `../a` in `dir` of the track `login`")],
        );
        has(
            &one("touches: []\n", "touches: []\n    speed: 1\n"),
            &[],
            &[(11, "speed")],
        );
        let more = |more: &str| tasks(&[task("north", "todo", "", more)]);
        has(&more("    waits_for: [later]\n"), &[], &[(11, "later")]);
        has(&more("    closed_at: today\n"), &[], &[(11, "closed_at")]);

        // A domain can have a text of several lines, and a track cannot.
        let summary = "summary: |\n      One.\n      Two.\n";
        let text = format!("version: 1\ndomains:\n  - id: a\n    {summary}tracks: []\ntasks: []\n");
        has(&text, &[], &[]);
        let text = format!("version: 1\ntracks:\n  - id: a\n    {summary}    dir: /a\ntasks: []\n");
        has(&text, &[], &[(4, "line")]);
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_status_needs_its_fields() {
        for (status, more, missing) in [
            ("doing", "", &["`session`", "`dir`"][..]),
            ("review", "    session: robin\n", &["`dir`"]),
            ("closed", "", &["`outcome`", "`closed_at`"]),
            (
                "closed",
                "    outcome: reshaped\n    closed_at: 2026-12-28T09:12:00Z\n",
                &["`successor`"],
            ),
        ] {
            let expected: Vec<_> = missing.iter().map(|word| (4, *word)).collect();
            has(&tasks(&[task("north", status, "", more)]), &[], &expected);
        }
        let empty = "    session: \"\"\n    dir: /a\n";
        has(
            &tasks(&[task("north", "doing", "", empty)]),
            &[],
            &[(11, "empty")],
        );
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn each_unknown_and_each_repeated_id_has_a_line() {
        let text = tasks(&[
            task("north", "todo", "", ""),
            task("south", "todo", "north, nowhere, never", ""),
            task("north", "todo", "", ""),
        ]);
        has(&text, &[], &[(16, "nowhere"), (16, "never"), (18, "north")]);
        let names = "    track: gone\n    domain: gone\n";
        let text = tasks(&[task("north", "todo", "", names)]);
        has(&text, &[], &[(11, "no track"), (12, "no domain")]);
        // A closed task keeps the name of a track that is gone, and only that.
        let text = tasks(&[task("north", "closed", "", &format!("{names}{CUT}"))]);
        has(&text, &[], &[(12, "no domain")]);
        // The ids of the other things are not in the file.
        let others = "    agent: gone\n    waits_for: [\"decision:d9\", \"script:s9\"]\n";
        has(&tasks(&[task("north", "todo", "", others)]), &[], &[]);
        // Each list has its own ids.
        let text = "version: 1\ndomains:\n  - {id: a, summary: x}\n  - {id: a, summary: x}\n\
                    tracks:\n  - {id: a, summary: x, dir: /a, domain: b}\n\
                    \x20 - {id: a, summary: x, dir: /a}\ntasks: []\n";
        has(text, &[], &[(4, "domain"), (6, "`b`"), (7, "track")]);
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_list_on_several_lines_names_the_line_of_the_entry() {
        let text = task("south", "todo", "", "")
            .replace("[]\n    touches", "\n      - north\n      - x\n    touches");
        let text = tasks(&[task("north", "todo", "", ""), text]);
        has(&text, &[], &[(18, "`x`")]);
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn each_circle_shows_once() {
        let text = tasks(&[
            task("a", "todo", "b", ""),
            task("b", "todo", "a", ""),
            task("c", "todo", "a, c", ""),
            task("d", "todo", "c", ""),
        ]);
        has(&text, &[], &[(16, "`a`, `b`, `a`"), (23, "`c`, `c`")]);
        // Two ways to one task are no circle.
        let text = tasks(&[
            task("a", "todo", "b, c", ""),
            task("b", "todo", "d", ""),
            task("c", "todo", "d", ""),
            task("d", "todo", "", ""),
        ]);
        has(&text, &[], &[]);
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_status_needs_dependencies_that_were_done() {
        let after = |status: &str, more: &str, first: (&str, &str)| {
            tasks(&[
                task("first", first.0, "", first.1),
                task("after", status, "first", more),
            ])
        };
        let todo = ("todo", "");
        for (status, more) in [("doing", RUNS), ("review", RUNS), ("closed", DONE)] {
            let text = after(status, more, todo);
            has(&text, &[], &[(15, "`first` is `todo`")]);
            // The owner opened the dependency again.
            has(&text, &["first"], &[]);
            let text = after(status, more, ("closed", CUT));
            has(&text, &[], &[(17, "`closed` as `cut`")]);
            has(&after(status, more, ("closed", DONE)), &[], &[]);
        }
        has(&after("todo", "", todo), &[], &[]);
        has(&after("closed", CUT, todo), &[], &[]);
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_successor_counts_as_the_task_that_was_done() {
        let to = |id: &str| {
            format!(
                "    outcome: reshaped\n    closed_at: 2026-12-28T09:12:00Z\n    successor: {id}\n"
            )
        };
        let text = tasks(&[
            task("a", "closed", "", &to("b")),
            task("b", "closed", "", &to("c")),
            task("c", "todo", "", ""),
            task("after", "closed", "c", DONE),
        ]);
        has(&text, &["a"], &[]);
        has(&text, &[], &[(35, "`c` is `todo`")]);
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_problem_causes_no_other_one() {
        let text = tasks(&[
            task("first", "late", "nowhere", ""),
            task("after", "doing", "first", RUNS),
        ]);
        has(&text, &[], &[(8, "late"), (9, "nowhere")]);
        let text = "version: 1\ndomains: 1\ntracks: 1\ntasks:\n".to_owned()
            + &task("north", "todo", "", "    track: a\n    domain: a\n");
        has(&text, &[], &[(2, "domains"), (3, "tracks")]);
    }

    // VERIFIES tasks:history-keeps-each-change
    #[test]
    fn without_the_history_only_its_own_case_stays_open() {
        let early = tasks(&[
            task("first", "todo", "", ""),
            task("after", "doing", "first", RUNS),
        ]);
        assert!(read(early.as_bytes(), None).unwrap().needs_the_history);
        let right = tasks(&[task("first", "todo", "", "")]);
        assert!(!read(right.as_bytes(), None).unwrap().needs_the_history);
        let circle = tasks(&[task("first", "doing", "first", RUNS)]);
        let problems = read(circle.as_bytes(), None).unwrap_err().problems;
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].text.contains("circle"), "{problems:?}");
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_repeated_field_hides_no_other_problem() {
        let more = "    order: \"Again.\"\n    7: x\n    ~: x\n    speed: 1\n";
        let text = tasks(&[task("north", "late", "", more)]);
        let expected = [
            (8, "late"),
            (11, "`order` already"),
            (12, "no text"),
            (13, "no text"),
            (14, "speed"),
        ];
        has(&text, &[], &expected);
        let text = format!("{}tasks: []\n", tasks(&[task("north", "late", "", "")]));
        has(&text, &[], &[(8, "late"), (11, "`tasks` already")]);
    }

    /// A line that a person can write, right or wrong.
    fn a_line() -> impl Strategy<Value = String> {
        let start = "(|  - |    |- |\t)";
        let key = "(id|status|depends_on|order|tasks|dir|[a-z~7<]{0,3})";
        let value = r"(todo|doing|\||&x \[a, b\]|\*x|\PC{0,8})";
        (start, key, value).prop_map(|(start, key, value)| format!("{start}{key}: {value}\n"))
    }

    /// Every list and mapping has an anchor, so the parser keeps the most copies. The names
    /// are aliases, because the file has at most 2 MiB.
    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_large_file_inside_both_limits_has_no_problem() {
        const FIELDS: [&str; 18] = [
            "id",
            "summary",
            "order",
            "done_when",
            "status",
            "depends_on",
            "touches",
            "waits_for",
            "track",
            "domain",
            "branch",
            "agent",
            "session",
            "dir",
            "note",
            "outcome",
            "closed_at",
            "successor",
        ];
        // The file, `version`, the three lists, a track, a domain, and each task.
        const TASKS: usize = (200_000 - 12) / (FIELDS.len() + 1);
        let mut text = "&r {version: &v 1, tracks: &t [&u {id: &a a, summary: &a x, dir: &a ~/x}], domains: &d [&e {id: &a a, summary: &a x}], tasks: &l [\n".to_owned();
        for number in 0..TASKS {
            text.push_str("&z {");
            for (place, field) in FIELDS.iter().enumerate() {
                let sign = char::from(b'A' + u8::try_from(place).unwrap());
                let value = match *field {
                    "id" => format!("&a t{number}"),
                    // The parser copies a text with an escape. Each of these has 1500 bytes.
                    "order" if number == 0 => format!("&o \"\\t{}\"", "x".repeat(1499)),
                    "order" => "*o".to_owned(),
                    "depends_on" | "touches" | "waits_for" => "&a []".to_owned(),
                    "status" if number == 0 => "&s closed".to_owned(),
                    "status" => "*s".to_owned(),
                    "outcome" if number == 0 => "&c reshaped".to_owned(),
                    "outcome" => "*c".to_owned(),
                    "closed_at" if number == 0 => "&m 2026-12-28T09:12:00Z".to_owned(),
                    "closed_at" => "*m".to_owned(),
                    "successor" => "&a t0".to_owned(),
                    "dir" => "&a ~/x".to_owned(),
                    _ => "&a a".to_owned(),
                };
                if number == 0 {
                    let _ = write!(text, "&{sign} {field}: {value},");
                } else {
                    let _ = write!(text, "*{sign} : {value},");
                }
            }
            text.push_str("},\n");
        }
        text.push_str("]}\n");
        assert!(text.len() <= LARGEST, "{}", text.len());
        let checked = read(text.as_bytes(), None);
        let problems = checked.as_ref().err().map(|wrong| wrong.problems.first());
        assert_eq!(problems, None);
        assert_eq!(checked.unwrap().file.tasks.len(), TASKS);
    }

    proptest! {
        // VERIFIES tasks:validate-names-each-problem
        #[test]
        fn each_problem_of_any_text_has_a_line_of_the_text(
            lines in proptest::collection::vec(a_line(), 0..12),
            has_a_head in any::<bool>(),
        ) {
            let head = if has_a_head { HEAD } else { "" };
            let text = format!("{head}{}", lines.concat());
            let last = text.lines().count() + 1;
            if let Err(wrong) = read(text.as_bytes(), None) {
                let problems = wrong.problems;
                prop_assert!(!problems.is_empty());
                for problem in problems {
                    prop_assert!((1..=last).contains(&problem.line), "{problem:?}\n{text}");
                    prop_assert!(!problem.text.contains('\n'), "{problem:?}\n{text}");
                }
            }
        }

        // VERIFIES tasks:validate-names-each-problem
        #[test]
        fn any_bytes_are_no_task_file_and_stop_nothing(
            text in proptest::collection::vec(any::<u8>(), 0..64),
        ) {
            prop_assert!(read(&text, None).is_err());
        }

        // VERIFIES tasks:validate-names-each-problem
        #[test]
        fn each_text_of_a_person_arrives_as_it_is(order in r"[\PC\n\t]{1,40}") {
            let quoted = serde_json::to_string(&order).unwrap();
            let text = tasks(&[task("north", "todo", "", "")]).replace("\"Do it.\"", &quoted);
            let checked = read(text.as_bytes(), None);
            prop_assert_eq!(&checked.unwrap().file.tasks[0].order, &order, "{}", text);
        }
    }
}
