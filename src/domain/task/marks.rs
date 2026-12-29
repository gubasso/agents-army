//! A copy of a task file where each comment and each anchor has a name of its own. A
//! change of the copy then shows which of them it touches, also where two are equal.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use yaml_edit::{SyntaxKind, lex};

use super::node::{Node, Value, parse};

/// A comment that a change takes away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    /// Its line in the text before the change.
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Marks {
    /// The copy, with each part in its old line.
    pub text: String,
    unmarked: String,
    comments: Vec<(usize, Comment)>,
    /// The line of each anchor.
    anchors: Vec<usize>,
}

/// How often each alias stands in a text, by the name in the copy.
pub type Aliases = BTreeMap<String, usize>;

/// The aliases of a text.
pub fn aliases(text: &str) -> Aliases {
    let mut aliases = Aliases::new();
    for (kind, alias) in lex(text) {
        if kind == SyntaxKind::REFERENCE {
            *aliases.entry(alias[1..].to_owned()).or_default() += 1;
        }
    }
    aliases
}

/// The numbers of the lines that start with `%`. The library changes no such text.
pub fn directives(text: &[u8]) -> Vec<usize> {
    let text = text.strip_prefix("\u{feff}".as_bytes()).unwrap_or(text);
    let lines = text.split(|byte| *byte == b'\n').zip(1..);
    let has_one = |line: &[u8]| {
        let mut parts = line.split(|byte| *byte == b'\r');
        parts.any(|part| part.starts_with(b"%"))
    };
    let own = lines.filter(|(line, _)| has_one(line));
    own.map(|(_, number)| number).collect()
}

const PROBE: &str = "agents-army-probe";

impl Marks {
    pub fn of(text: &str) -> Self {
        let mut marks = Self {
            unmarked: text.to_owned(),
            ..Self::default()
        };
        let mut place = 0;
        // A second anchor with one name counts from there on.
        let mut names = BTreeMap::new();
        let mut line = 1;
        for (kind, part) in lex(text) {
            match kind {
                SyntaxKind::COMMENT => {
                    let _ = write!(marks.text, "#{}", marks.comments.len());
                    let text = part.trim_end().to_owned();
                    marks.comments.push((place, Comment { line, text }));
                }
                SyntaxKind::ANCHOR => {
                    let number = marks.anchors.len();
                    let _ = write!(marks.text, "&a{number}");
                    names.insert(&part[1..], number);
                    marks.anchors.push(line);
                }
                SyntaxKind::REFERENCE if names.contains_key(&part[1..]) => {
                    let _ = write!(marks.text, "*a{}", names[&part[1..]]);
                }
                _ => marks.text += part,
            }
            line += part.matches('\n').count();
            place += part.len();
        }
        marks
    }

    pub const fn is_empty(&self) -> bool {
        self.comments.is_empty() && self.anchors.is_empty()
    }

    /// The comments that a changed copy does not hold.
    pub fn gone(&self, changed: &str) -> Vec<Comment> {
        let comments = lex(changed).into_iter();
        let comments = comments.filter(|(kind, _)| *kind == SyntaxKind::COMMENT);
        let stay: BTreeSet<&str> = comments.map(|(_, text)| text.trim_end()).collect();
        let all = self.comments.iter().enumerate();
        let gone = all.filter(|(number, _)| !stay.contains(format!("#{number}").as_str()));
        gone.map(|(_, comment)| comment)
            .filter(|(place, comment)| self.is_no_value(*place, comment))
            .map(|(_, comment)| comment.clone())
            .collect()
    }

    /// Whether the values stay without this comment. The library takes a few lines of
    /// a block for one.
    fn is_no_value(&self, place: usize, comment: &Comment) -> bool {
        let mut other = self.unmarked.clone();
        other.replace_range(place..place + comment.text.len(), "#");
        parse(other.as_bytes()) == parse(self.unmarked.as_bytes())
    }

    /// The line of the anchor with this name in the copy.
    pub fn line_of(&self, anchor: &str) -> Option<usize> {
        let number: usize = anchor.strip_prefix('a')?.parse().ok()?;
        self.anchors.get(number).copied()
    }

    /// The first anchor whose aliases a change of the copy alters: `dropped` holds the
    /// aliases that go with their own field, and each other one has to stay.
    pub fn moved(&self, changed: &str, dropped: &Aliases) -> Option<usize> {
        let count = |all: &Aliases, name: &str| all.get(name).copied().unwrap_or_default();
        let (before, after) = (aliases(&self.text), aliases(changed));
        let anchors: BTreeSet<&str> = lex(changed)
            .into_iter()
            .filter(|(kind, _)| *kind == SyntaxKind::ANCHOR)
            .map(|(_, anchor)| &anchor[1..])
            .collect();
        let moved = before.iter().filter(|(name, number)| {
            let left = count(&after, name);
            left + count(dropped, name) < **number || left > 0 && !anchors.contains(name.as_str())
        });
        moved.filter_map(|(name, _)| self.line_of(name)).min()
    }

    /// The last anchor with an alias whose value is another one in a changed copy. An
    /// anchor before it can hold it, and its own aliases do not all take that value.
    pub fn altered(&self, changed: &str) -> Option<usize> {
        let names: Vec<String> = aliases(changed).into_keys().collect();
        let (before, after) = (values(&self.text, &names)?, values(changed, &names)?);
        let pairs = names.iter().zip(before.iter().zip(&after));
        let altered = pairs.filter(|(_, (before, after))| !is_same(before, after));
        altered.filter_map(|(name, _)| self.line_of(name)).max()
    }
}

/// The value of each of these anchors at the end of a text.
fn values(text: &str, names: &[String]) -> Option<Vec<Node>> {
    let names: Vec<String> = names.iter().map(|name| format!("*{name}")).collect();
    let probe = format!("{text}\n{PROBE}: [{}]\n", names.join(", "));
    let Value::Map(fields) = parse(probe.as_bytes()).ok()?.value else {
        return None;
    };
    match fields.into_iter().next_back()?.1.value {
        Value::List(values) => Some(values),
        _ => None,
    }
}

/// Whether two values are equal, wherever they stand.
fn is_same(one: &Node, other: &Node) -> bool {
    match (&one.value, &other.value) {
        (Value::List(one), Value::List(other)) => {
            one.len() == other.len() && one.iter().zip(other).all(|(a, b)| is_same(a, b))
        }
        (Value::Map(one), Value::Map(other)) => {
            let mut pairs = one.iter().zip(other);
            one.len() == other.len()
                && pairs.all(|(a, b)| a.0.name == b.0.name && is_same(&a.1, &b.1))
        }
        (one, other) => one == other,
    }
}
