//! The new text of a task file. Only the lines of a change are new, so the comments
//! of a person, the order of their fields, and the style of their texts stay.

use std::str::FromStr as _;

use yaml_edit::{Mapping, Sequence, SyntaxKind, YamlFile, YamlNode, lex};

use super::marks::{Aliases, Comment, Marks, aliases};
use super::{Domain, Task, TaskFile, Track};

/// A file with no entry.
const EMPTY: &str = "version: 1\ntracks: []\ntasks: []\n";

/// Why a text cannot take a change.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoText {
    /// The text has a form that the library cannot change.
    #[error("{0}")]
    Form(String),
    /// Another entry takes a value from the anchor in this line.
    #[error("the change alters another entry through an anchor")]
    Anchor(usize),
}

/// A new text that nobody read yet.
#[derive(Debug)]
pub struct Written {
    pub text: String,
    /// The comments that are not in the new text any more, in the order of the lines.
    pub gone: Vec<Comment>,
    /// The copies of the old and of the new text.
    marks: Marks,
    changed: String,
}

impl Written {
    /// The line of the anchor that makes the new text hold other values than the
    /// wanted ones, if one does.
    pub fn altered_anchor(&self) -> Option<usize> {
        self.marks.altered(&self.changed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value<'a> {
    Text(&'a str),
    List(Vec<String>),
}

/// The fields that an entry has, in the order of the contract. The first one is
/// its id.
type Fields<'a> = Vec<(&'static str, Value<'a>)>;

/// Change a text that holds the old file, so that it holds the new one. The caller
/// makes sure of that with the reader. An owner with no file has no old text.
pub fn write(text: Option<&str>, old: &TaskFile, new: &TaskFile) -> Result<Written, NoText> {
    let text = text.unwrap_or(EMPTY);
    let marks = Marks::of(text);
    let mut changed = String::new();
    // The change of the copy comes first, because it finds an anchor.
    if !marks.is_empty() {
        let mut dropped = Aliases::new();
        changed = with_the_change(&marks.text, old, new, &mut dropped).map_err(|error| {
            let line = match &error {
                NoChangedText::Merged(anchor) => marks.line_of(anchor),
                NoChangedText::Form(_) => None,
            };
            line.map_or_else(|| error.into(), NoText::Anchor)
        })?;
        if let Some(line) = marks.moved(&changed, &dropped) {
            return Err(NoText::Anchor(line));
        }
    }
    let text = with_the_change(text, old, new, &mut Aliases::new())?;
    Ok(Written {
        text,
        gone: marks.gone(&changed),
        marks,
        changed,
    })
}

/// Why one text did not change.
enum NoChangedText {
    Form(String),
    /// The entry takes a field from this anchor, so the field cannot go.
    Merged(String),
}

impl From<NoChangedText> for NoText {
    fn from(error: NoChangedText) -> Self {
        Self::Form(match error {
            NoChangedText::Form(why) => why,
            NoChangedText::Merged(anchor) => format!("a field comes from the anchor `&{anchor}`"),
        })
    }
}

/// The text after the change. `dropped` gets each alias that goes with its field.
fn with_the_change(
    text: &str,
    old: &TaskFile,
    new: &TaskFile,
    dropped: &mut Aliases,
) -> Result<String, NoChangedText> {
    let text = prepared(text, old, new)?;
    let whole = whole_of(&text)?;
    let root = root_of(&whole)?;
    change_entries(
        &root,
        "domains",
        (&old.domains, &new.domains),
        of_a_domain,
        dropped,
    )?;
    change_entries(
        &root,
        "tracks",
        (&old.tracks, &new.tracks),
        of_a_track,
        dropped,
    )?;
    change_entries(&root, "tasks", (&old.tasks, &new.tasks), of_a_task, dropped)?;
    Ok(whole.to_string())
}

/// The whole text. A comment above the line `---`, or below a last `...`, belongs to no
/// document of the library.
fn whole_of(text: &str) -> Result<YamlFile, NoChangedText> {
    YamlFile::from_str(text).map_err(|error| NoChangedText::Form(error.to_string()))
}

fn root_of(whole: &YamlFile) -> Result<Mapping, NoChangedText> {
    let document = whole.document();
    document
        .and_then(|document| document.as_mapping())
        .ok_or_else(|| missing("no mapping", "file"))
}

/// The same text in a form where the library keeps each comment that has to stay. A
/// value that a new one replaces stands in the line of its field, and a comment above
/// the first field of an entry that goes stands above the entry.
fn prepared(text: &str, old: &TaskFile, new: &TaskFile) -> Result<String, NoChangedText> {
    let root = root_of(&whole_of(text)?)?;
    let mut places = touched(&root, "domains", (&old.domains, &new.domains), of_a_domain);
    places.extend(touched(
        &root,
        "tracks",
        (&old.tracks, &new.tracks),
        of_a_track,
    ));
    places.extend(touched(&root, "tasks", (&old.tasks, &new.tasks), of_a_task));
    places.sort_unstable();
    let mut text = text.to_owned();
    for (start, end) in places.into_iter().rev() {
        match end {
            Some(end) => to_one_line(&mut text, start, end),
            None => free_the_comments(&mut text, start),
        }
    }
    Ok(text)
}

fn to_one_line(text: &mut String, start: usize, end: usize) {
    let field = text[..start].trim_end();
    let is_below = field.ends_with(':') && text[field.len()..start].contains('\n');
    if is_below {
        text.replace_range(field.len()..end, " x");
    } else if text[start..end].contains('\n') {
        text.replace_range(start..end, "x");
    }
}

/// Put the comments between the dash of an entry and its first field above the dash.
fn free_the_comments(text: &mut String, first_field: usize) {
    let mut place = 0;
    let mut dash = None;
    let mut comments = Vec::new();
    for (kind, part) in lex(&text[..first_field]) {
        match kind {
            SyntaxKind::DASH => {
                dash = Some(place);
                comments.clear();
            }
            SyntaxKind::COMMENT => comments.push((place, part.to_owned())),
            _ => {}
        }
        place += part.len();
    }
    let Some(dash) = dash else { return };
    for (place, comment) in comments.iter().rev() {
        text.replace_range(*place..place + comment.len(), "");
    }
    let line = text[..dash].rfind('\n').map_or(0, |end| end + 1);
    let indent = text[line..dash].to_owned();
    let above = comments.iter();
    let above: Vec<String> = above.map(|(_, one)| format!("{indent}{one}\n")).collect();
    text.insert_str(line, &above.concat());
}

/// The place of each text that a new one replaces, but not of a block, and the start of
/// the first field of each entry that goes.
fn touched<T: PartialEq>(
    root: &Mapping,
    name: &str,
    (old, new): (&[T], &[T]),
    fields: fn(&T) -> Fields<'_>,
) -> Vec<(usize, Option<usize>)> {
    let mut places = Vec::new();
    let Some(list) = root.get_sequence(name) else {
        return places;
    };
    for step in steps(&ids(old, fields), &ids(new, fields)) {
        let (from, to) = match step {
            Step::Keep(from, to) if old[from] != new[to] => (from, to),
            Step::Remove(from) => {
                let entry = list.get(from);
                places.extend(entry.map(|entry| (entry.byte_range().start as usize, None)));
                continue;
            }
            _ => continue,
        };
        let entry = list.get(from);
        let Some(entry) = entry.as_ref().and_then(|entry| entry.as_mapping()) else {
            continue;
        };
        let new = fields(&new[to]);
        for (name, value) in fields(&old[from]) {
            let is_new = new
                .iter()
                .any(|(other, new)| *other == name && *new != value);
            if let Some(YamlNode::Scalar(text)) = entry.get(name).filter(|_| is_new)
                && !text.to_string().starts_with(['|', '>'])
            {
                let place = text.byte_range();
                places.push((place.start as usize, Some(place.end as usize)));
            }
        }
    }
    places
}

fn missing(what: &str, of: &str) -> NoChangedText {
    NoChangedText::Form(format!("the text has {what} for `{of}`"))
}

fn drop_of(node: Option<YamlNode>, dropped: &mut Aliases) {
    let text = node.map_or_default(|node| node.to_string());
    for (name, count) in aliases(&text) {
        *dropped.entry(name).or_default() += count;
    }
}

/// The id of each entry.
fn ids<T>(entries: &[T], fields: fn(&T) -> Fields<'_>) -> Vec<String> {
    let ids = entries.iter().map(|one| match fields(one).first() {
        Some((_, Value::Text(id))) => (*id).to_owned(),
        _ => String::new(),
    });
    ids.collect()
}

/// One step from an old list to a new one, with the place in the list at that moment.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// The entry stays: its place in the old list, and in the new one.
    Keep(usize, usize),
    /// An entry of the new list comes in.
    Insert(usize),
    /// The entry at this place of the old list goes.
    Remove(usize),
}

/// The steps from one list to another one, from the first place on. An entry comes in
/// before another one goes, so a list keeps its style.
fn steps<T: PartialEq>(old: &[T], new: &[T]) -> Vec<Step> {
    let (mut from, mut to) = (0, 0);
    let mut steps = Vec::new();
    while from < old.len() || to < new.len() {
        match (old.get(from), new.get(to)) {
            (Some(one), Some(other)) if one == other => {
                steps.push(Step::Keep(from, to));
                from += 1;
                to += 1;
            }
            (Some(one), next)
                if !new[to..].contains(one)
                    && next.is_none_or(|next| old[from..].contains(next)) =>
            {
                steps.push(Step::Remove(from));
                from += 1;
            }
            (_, Some(_)) => {
                steps.push(Step::Insert(to));
                to += 1;
            }
            _ => break,
        }
    }
    steps
}

/// Change the entries of one list of the file.
fn change_entries<T: PartialEq>(
    root: &Mapping,
    name: &'static str,
    (old, new): (&[T], &[T]),
    fields: fn(&T) -> Fields<'_>,
    dropped: &mut Aliases,
) -> Result<(), NoChangedText> {
    if old == new {
        return Ok(());
    }
    let block = || {
        let list = Sequence::new();
        for one in new {
            list.push(mapping_of(&fields(one)));
        }
        list
    };
    let Some(list) = root.get_sequence(name) else {
        // Only the list of the domains can be missing.
        let _ = root.insert_before("tracks", name, Sequence::new_flow());
        root.set(name, block());
        return Ok(());
    };
    // A list in one line, `[]`, would take each entry in that line.
    if list.is_empty() && !list.to_string().contains('#') {
        root.set(name, block());
        return Ok(());
    }
    let mut place = 0;
    for step in steps(&ids(old, fields), &ids(new, fields)) {
        match step {
            Step::Keep(from, to) => {
                if old[from] != new[to] {
                    let entry = list.get(place);
                    let entry = entry.as_ref().and_then(|entry| entry.as_mapping());
                    let entry = entry.ok_or_else(|| missing("no entry", name))?;
                    change_fields(entry, &fields(&old[from]), &fields(&new[to]), dropped)?;
                }
                place += 1;
            }
            Step::Insert(to) => {
                put(&list, place, mapping_of(&fields(&new[to])));
                place += 1;
            }
            Step::Remove(_) => {
                drop_of(list.get(place), dropped);
                list.remove(place)
                    .ok_or_else(|| missing("no entry", name))?;
            }
        }
    }
    Ok(())
}

/// Change the fields of one entry that differ.
fn change_fields(
    entry: &Mapping,
    old: &Fields<'_>,
    new: &Fields<'_>,
    dropped: &mut Aliases,
) -> Result<(), NoChangedText> {
    for (name, _) in old {
        if new.iter().all(|(other, _)| other != name) {
            drop_of(entry.get(*name), dropped);
            if entry.remove(*name).is_none() {
                return Err(not_its_own(entry, name));
            }
        }
    }
    for (name, value) in new {
        let known = old.iter().find(|(other, _)| other == name);
        let known = known.map(|(_, value)| value);
        if known == Some(value) {
            continue;
        }
        match (value, known, entry.get_sequence(*name)) {
            (Value::List(all), Some(Value::List(before)), Some(list)) => {
                change_list(&list, before, all, dropped)?;
            }
            (value, ..) => {
                drop_of(entry.get(*name), dropped);
                match value {
                    Value::Text(text) => entry.set(*name, *text),
                    Value::List(all) => entry.set(*name, list_of(all)),
                }
            }
        }
    }
    Ok(())
}

/// The error of a field that the entry shows and does not hold itself.
fn not_its_own(entry: &Mapping, name: &str) -> NoChangedText {
    let merged = entry.get("<<").map_or_default(|node| node.to_string());
    let anchor = aliases(&merged).into_keys().next();
    anchor.map_or_else(|| missing("no field", name), NoChangedText::Merged)
}

fn change_list(
    list: &Sequence,
    old: &[String],
    new: &[String],
    dropped: &mut Aliases,
) -> Result<(), NoChangedText> {
    let mut place = 0;
    for step in steps(old, new) {
        match step {
            Step::Keep(..) => place += 1,
            Step::Insert(to) => {
                put(list, place, new[to].as_str());
                place += 1;
            }
            Step::Remove(_) => {
                drop_of(list.get(place), dropped);
                let gone = list.remove(place);
                gone.ok_or_else(|| missing("no value", "a list"))?;
            }
        }
    }
    Ok(())
}

fn put(list: &Sequence, place: usize, value: impl yaml_edit::AsYaml) {
    if place == list.len() {
        list.push(value);
    } else {
        list.insert(place, value);
    }
}

fn mapping_of(fields: &Fields<'_>) -> Mapping {
    let mapping = Mapping::new();
    for (name, value) in fields {
        match value {
            Value::Text(text) => mapping.set(*name, *text),
            Value::List(all) => mapping.set(*name, list_of(all)),
        }
    }
    mapping
}

/// A list in one line, as in the contract.
fn list_of(all: &[String]) -> Sequence {
    let list = Sequence::new_flow();
    for one in all {
        list.push(one.as_str());
    }
    list
}

fn those_there<'a>(
    fields: impl IntoIterator<Item = (&'static str, Option<Value<'a>>)>,
) -> Fields<'a> {
    let fields = fields.into_iter();
    fields
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
}

fn if_any(text: Option<&String>) -> Option<Value<'_>> {
    text.map(|text| Value::Text(text))
}

fn of_a_domain(domain: &Domain) -> Fields<'_> {
    those_there([
        ("id", Some(Value::Text(&domain.id))),
        ("summary", Some(Value::Text(&domain.summary))),
    ])
}

fn of_a_track(track: &Track) -> Fields<'_> {
    those_there([
        ("id", Some(Value::Text(&track.id))),
        ("domain", if_any(track.domain.as_ref())),
        ("summary", Some(Value::Text(&track.summary))),
        ("branch", if_any(track.branch.as_ref())),
        ("dir", Some(Value::Text(&track.dir))),
    ])
}

fn of_a_task(task: &Task) -> Fields<'_> {
    let waits = task.waits_for.iter().map(ToString::to_string).collect();
    let waits = (!task.waits_for.is_empty()).then_some(Value::List(waits));
    those_there([
        ("id", Some(Value::Text(&task.id))),
        ("track", if_any(task.track.as_ref())),
        ("domain", if_any(task.domain.as_ref())),
        ("branch", if_any(task.branch.as_ref())),
        ("agent", if_any(task.agent.as_ref())),
        ("summary", Some(Value::Text(&task.summary))),
        ("order", Some(Value::Text(&task.order))),
        ("done_when", Some(Value::Text(&task.done_when))),
        ("status", Some(Value::Text(task.status.name()))),
        ("depends_on", Some(Value::List(task.depends_on.clone()))),
        ("touches", Some(Value::List(task.touches.clone()))),
        ("waits_for", waits),
        ("session", if_any(task.session.as_ref())),
        ("dir", if_any(task.dir.as_ref())),
        ("note", if_any(task.note.as_ref())),
        ("outcome", task.outcome.map(|one| Value::Text(one.name()))),
        ("closed_at", if_any(task.closed_at.as_ref())),
        ("successor", if_any(task.successor.as_ref())),
    ])
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;
    use proptest::test_runner::RngSeed;

    use super::super::change::{DomainFields, TaskChange, TaskFields, TrackFields};
    use super::super::path::shortest;
    use super::super::problem::List;
    use super::super::read::read;
    use super::super::{Entry, Outcome};
    use super::*;

    const NOW: &str = "2026-12-28T09:12:00Z";

    fn own(text: &str) -> String {
        text.to_owned()
    }

    fn file_of(text: &str) -> TaskFile {
        read(text.as_bytes(), Some(&BTreeSet::new())).unwrap().file
    }

    /// The text after a change, which the reader takes as the wanted file.
    #[track_caller]
    fn after(text: Option<&str>, change: &TaskChange) -> String {
        let old = text.map_or_default(file_of);
        let new = change.apply(&old, NOW).unwrap().file;
        let text = write(text, &old, &new).unwrap().text;
        assert_eq!(file_of(&text), new, "{text}");
        text
    }

    /// A file that a person wrote, with comments, two styles of a list, and an own
    /// order of the fields.
    const BY_HAND: &str = "\
# The work of the shop.
version: 1
tracks: [] # none yet

tasks:
  # The first one.
  - id: north
    status: todo # not now
    summary: >
      A folded
      text.
    order: 'Do it.'   # slowly
    done_when: It works.
    # Both need it.
    depends_on: []
    touches:
      - src/a.rs
      - src/b.rs # the big one

  # The second one.
  - {id: south, status: todo, summary: x, order: x, done_when: x, depends_on: [north], touches: []}
# The end.
";

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_new_file_has_the_form_of_the_contract() {
        let add = TaskChange::AddTask {
            id: own("limit-the-search"),
            fields: TaskFields {
                summary: Some(own("Limit it: now.")),
                order: Some(own("First this.\nThen that.\n")),
                done_when: Some(own("yes")),
                touches: Some(vec![own("src/a b.rs"), own("src/[c], d.rs")]),
                waits_for: Some(vec![Entry::Decision(own("d12")), Entry::Reboot]),
                ..TaskFields::default()
            },
        };
        let text = after(None, &add);
        let task = "\
tasks:
  - id: limit-the-search
    summary: 'Limit it: now.'
    order: |
      First this.
      Then that.
    done_when: 'yes'
    status: todo
    depends_on: []
    touches: [src/a b.rs, \"src/[c], d.rs\"]
    waits_for: [decision:d12, reboot]
";
        assert_eq!(text, format!("version: 1\ntracks: []\n{task}"));
        let domain = TaskChange::AddDomain {
            id: own("search"),
            fields: DomainFields {
                summary: Some(own("The index.\nThe words.")),
            },
        };
        let domains = "\
domains:
  - id: search
    summary: |-
      The index.
      The words.
";
        let text = after(Some(&text), &domain);
        assert_eq!(text, format!("version: 1\n{domains}tracks: []\n{task}"));
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_change_leaves_each_other_line_as_it_is() {
        let edit = |id: &str, fields| TaskChange::EditTask {
            id: own(id),
            fields,
        };
        let summary = TaskFields {
            summary: Some(own("New.")),
            ..TaskFields::default()
        };
        let text = after(Some(BY_HAND), &edit("north", summary));
        let folded = "    summary: >\n      A folded\n      text.\n";
        assert_eq!(text, BY_HAND.replace(folded, "    summary: New.\n"));

        let touches = TaskFields {
            touches: Some(vec![own("src/b.rs"), own("src/c.rs")]),
            note: Some(own("Soon.")),
            ..TaskFields::default()
        };
        let text = after(Some(BY_HAND), &edit("north", touches));
        let list = "      - src/a.rs\n      - src/b.rs # the big one\n";
        let new = "      - src/b.rs # the big one\n      - src/c.rs\n    note: Soon.\n";
        assert_eq!(text, BY_HAND.replace(list, new));

        let cut = TaskChange::Close {
            id: own("north"),
            outcome: Outcome::Reshaped,
            successor: Some(own("south")),
        };
        // `south` would depend on itself, which the checks of the file refuse.
        let old = file_of(BY_HAND);
        let new = cut.apply(&old, NOW).unwrap().file;
        let text = write(Some(BY_HAND), &old, &new).unwrap().text;
        assert!(text.contains("status: closed # not now\n"), "{text}");
        assert!(
            text.contains("depends_on: [south], touches: []}\n"),
            "{text}"
        );

        let remove = TaskChange::Remove {
            list: List::Tasks,
            id: own("south"),
        };
        let text = after(Some(BY_HAND), &remove);
        let gone = BY_HAND.split_inclusive('\n');
        let gone: String = gone.filter(|line| !line.contains("south")).collect();
        assert_eq!(text, gone);
    }

    #[test]
    fn a_file_that_the_library_cannot_take_is_an_error() {
        let old = file_of("version: 1\ntracks: []\ntasks: []\n");
        let mut new = old.clone();
        new.tasks.push(Task::new("north", "x", "x", "x"));
        assert!(write(Some("a: [\n"), &old, &new).is_err());
        assert!(write(Some("- a\n"), &old, &new).is_err());
    }

    /// The lines and the texts of the comments that a change takes away.
    fn gone(text: &str, id: &str, fields: TaskFields) -> Vec<(usize, String)> {
        let old = file_of(text);
        let id = own(id);
        let new = TaskChange::EditTask { id, fields }
            .apply(&old, NOW)
            .unwrap();
        let written = write(Some(text), &old, &new.file).unwrap();
        assert_eq!(file_of(&written.text), new.file, "{}", written.text);
        let gone = written.gone.into_iter();
        gone.map(|one| (one.line, one.text)).collect()
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_new_value_keeps_the_comment_behind_the_old_one() {
        let rest = "    order: x\n    status: todo\n    done_when: x\n    depends_on: []\n    touches: []\n";
        for value in [
            "x",
            "'x'",
            "\"a\n      b\"",
            "a\n      b",
            "\n      a",
            "\n      'a'",
            "\n      a\n      b\n      c",
            "&own a\n      b",
            "'# a'",
        ] {
            let text = format!(
                "version: 1\ntracks: []\ntasks:\n  - id: north\n    summary: {value} # why\n{rest}"
            );
            let summary = TaskFields {
                summary: Some(own("New.")),
                ..TaskFields::default()
            };
            assert_eq!(gone(&text, "north", summary), [], "{text}");
        }
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn only_a_real_comment_goes_and_equal_ones_have_their_own_line() {
        let task = |id: &str| {
            format!(
                "  - status: todo # x\n    id: {id}\n    summary: x\n    order:\n      |\n      # no comment\n\
                 \x20   done_when: x\n    depends_on: []\n    touches: [] # x\n    note: |-\n      # text\n"
            )
        };
        let text = format!(
            "version: 1\ntracks: []\ntasks:\n{}{}",
            task("north"),
            task("south")
        );
        let note = TaskFields {
            note: Some(String::new()),
            ..TaskFields::default()
        };
        assert_eq!(gone(&text, "south", note), []);
        let old = file_of(&text);
        for (id, lines) in [("north", [4, 12]), ("south", [15, 23])] {
            let list = List::Tasks;
            let new = TaskChange::Remove { list, id: own(id) }.apply(&old, NOW);
            let written = write(Some(&text), &old, &new.unwrap().file).unwrap();
            let gone: Vec<usize> = written.gone.iter().map(|one| one.line).collect();
            assert_eq!(gone, lines);
        }
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_comment_above_the_first_field_stays() {
        let rest = "summary: x, order: x, done_when: x, status: todo, depends_on: [], touches: []}";
        let head = "version: 1\ntracks: []\ntasks:\n";
        for (entry, left) in [
            ("- # mine\n    {id: north, ", "  # mine\n"),
            (
                "-\n    # one\n\n    # - two\n    {id: north, ",
                "  # one\n  # - two\n",
            ),
            ("- &own # mine\n    {id: north, ", "  # mine\n"),
            ("- {id: north, # inside\n     ", ""),
        ] {
            let text = format!("{head}  {entry}{rest}\n  - {{id: south, {rest}\n");
            let list = List::Tasks;
            let id = own("north");
            let new = after(Some(&text), &TaskChange::Remove { list, id });
            assert_eq!(new, format!("{head}{left}  - {{id: south, {rest}\n"));
        }
    }

    #[test]
    fn the_steps_lead_from_one_list_to_the_other() {
        let lists = [
            "", "a", "ab", "ca", "abc", "cab", "xbz", "aab", "aba", "xyz",
        ];
        let lists = lists.map(|list| list.chars().collect::<Vec<char>>());
        for old in &lists {
            for new in &lists {
                let mut list = old.clone();
                let mut place = 0;
                for step in steps(old, new) {
                    match step {
                        Step::Keep(from, to) => {
                            assert_eq!(old[from], new[to]);
                            place += 1;
                        }
                        Step::Insert(to) => {
                            list.insert(place, new[to]);
                            place += 1;
                        }
                        Step::Remove(_) => {
                            list.remove(place);
                        }
                    }
                }
                assert_eq!(&list, new, "from {old:?}");
            }
        }
    }

    /// A text that a person can type, with each sign that YAML knows.
    fn words() -> impl Strategy<Value = String> {
        "[ \\-#:'\"|>&*!%@`{}\\[\\],?~\\\\.=0-9a-zé\n\t]{1,40}"
    }

    fn line() -> impl Strategy<Value = String> {
        prop_oneof![
            "[ \\-#:'\"|>&*!%@`{}\\[\\],?~\\\\0-9a-z]{1,30}",
            prop::sample::select(vec![
                "yes",
                "null",
                "~",
                "1e3",
                "0x1f",
                "2026-12-28",
                "- a",
                "a: b"
            ])
            .prop_map(own),
        ]
    }

    fn id() -> impl Strategy<Value = String> {
        prop::sample::select(vec!["north", "south", "west", "a1", "null", "true"]).prop_map(own)
    }

    fn or_nothing(text: impl Strategy<Value = String>) -> impl Strategy<Value = Option<String>> {
        prop_oneof![Just(None), Just(Some(String::new())), text.prop_map(Some)]
    }

    fn task_fields() -> impl Strategy<Value = TaskFields> {
        let path = line().prop_filter("a path", |path| shortest(path).is_some());
        let entry = prop::sample::select(vec![
            Entry::Reboot,
            Entry::Decision(own("d1")),
            Entry::Script(own("s2")),
        ]);
        (
            (or_nothing(line()), or_nothing(line()), or_nothing(words())),
            prop::option::of(line()),
            prop::option::of(words()),
            prop::option::of(words()),
            prop::option::of(prop::collection::vec(id(), 0..4)),
            prop::option::of(prop::collection::vec(path, 0..4)),
            prop::option::of(prop::collection::vec(entry, 0..3)),
        )
            .prop_map(
                |(optional, summary, order, done_when, needs, touches, waits)| TaskFields {
                    branch: optional.0,
                    agent: optional.1,
                    note: optional.2,
                    summary,
                    order,
                    done_when,
                    depends_on: needs,
                    touches,
                    waits_for: waits,
                    ..TaskFields::default()
                },
            )
    }

    fn change() -> impl Strategy<Value = TaskChange> {
        let list = prop::sample::select(vec![List::Domains, List::Tracks, List::Tasks]);
        let domain = || or_nothing(id());
        prop_oneof![
            3 => (id(), task_fields()).prop_map(|(id, fields)| TaskChange::AddTask {
                id,
                fields: TaskFields {
                    summary: fields.summary.or_else(|| Some(own("x"))),
                    order: fields.order.or_else(|| Some(own("x"))),
                    done_when: fields.done_when.or_else(|| Some(own("x"))),
                    ..fields
                },
            }),
            6 => (id(), task_fields())
                .prop_map(|(id, fields)| TaskChange::EditTask { id, fields }),
            1 => (id(), words()).prop_map(|(id, summary)| TaskChange::AddDomain {
                id,
                fields: DomainFields { summary: Some(summary) },
            }),
            1 => (id(), words()).prop_map(|(id, summary)| TaskChange::EditDomain {
                id,
                fields: DomainFields { summary: Some(summary) },
            }),
            1 => (id(), line(), words(), domain()).prop_map(|(id, summary, dir, domain)| {
                TaskChange::AddTrack {
                    id,
                    fields: TrackFields {
                        domain,
                        summary: Some(summary),
                        branch: None,
                        dir: Some(format!("/{dir}")),
                    },
                }
            }),
            1 => (id(), or_nothing(line()), domain()).prop_map(|(id, branch, domain)| {
                TaskChange::EditTrack {
                    id,
                    fields: TrackFields { domain, branch, ..TrackFields::default() },
                }
            }),
            2 => (list, id()).prop_map(|(list, id)| TaskChange::Remove { list, id }),
            1 => (id(), id()).prop_map(|(id, successor)| TaskChange::Close {
                id,
                outcome: Outcome::Reshaped,
                successor: Some(successor),
            }),
        ]
    }

    /// The comments outside each entry. One in an entry goes away with it.
    const COMMENTS: [&str; 5] = [
        "# The work of the shop.",
        "# none yet",
        "# The first one.",
        "# The second one.",
        "# The end.",
    ];

    proptest! {
        #![proptest_config(ProptestConfig {
            rng_seed: RngSeed::Fixed(20_261_229),
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        // VERIFIES tasks:writes-are-checked-first
        #[test]
        fn a_row_of_changes_gives_the_wanted_file_each_time(
            by_hand in any::<bool>(),
            changes in prop::collection::vec(change(), 1..12),
        ) {
            let mut text = by_hand.then(|| own(BY_HAND));
            let mut file = text.as_deref().map_or_default(file_of);
            for change in changes {
                let Ok(new) = change.apply(&file, NOW) else {
                    continue;
                };
                let new_text = write(text.as_deref(), &file, &new.file).unwrap().text;
                // The other checks belong to the caller, such as the one of a circle.
                let read = match read(new_text.as_bytes(), Some(&BTreeSet::new())) {
                    Ok(checked) => Some(checked.file),
                    Err(wrong) => {
                        prop_assert!(wrong.file.is_some(), "{:?}\n{}", wrong, new_text);
                        wrong.file
                    }
                };
                prop_assert_eq!(read.as_ref(), Some(&new.file), "{:?}\n{}", change, new_text);
                if by_hand {
                    for comment in COMMENTS {
                        prop_assert!(new_text.contains(comment), "{:?}\n{}", change, new_text);
                    }
                }
                text = Some(new_text);
                file = new.file;
            }
        }
    }
}
