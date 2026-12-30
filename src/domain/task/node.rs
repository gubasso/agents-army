//! A YAML text as values, each with its line. A problem of one value then hides no
//! problem of another one.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_saphyr::budget::BudgetBreach;
use serde_saphyr::{DuplicateKeyPolicy, Error, Spanned};

use super::problem::Problem;

#[derive(Debug, PartialEq)]
pub struct Node {
    pub line: usize,
    pub value: Value,
}

#[derive(Debug, PartialEq)]
pub enum Value {
    Nothing,
    Text(String),
    Number(u64),
    /// A word such as `true`, or a number that is no whole one.
    Other,
    List(Vec<Node>),
    Map(Vec<(Key, Node)>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Key {
    pub line: usize,
    /// `None` where the key is no text.
    pub name: Option<String>,
}

/// How deep the values stand inside each other at most. The file needs four levels,
/// and each level takes a part of the stack.
const DEPTH: usize = 16;

/// The most bytes of a task file. The caller looks at the size.
pub const LARGEST: usize = 2 * 1024 * 1024;

/// The most values of a file. An alias counts as everything that it repeats, each time.
const VALUES: usize = 200_000;

/// The most text of a file, counted in the same way, with the names of the fields and the
/// full names of the tags.
const TEXT_IN_MIB: usize = 16;

/// The parser also counts the name of each field as a value. A file has fewer names than
/// values, so this refuses no file with up to `VALUES`, and each one with twice as many.
const COUNTED: usize = VALUES * 2;

/// The parser counts what the contract counts. It refuses no file with up to `TEXT_IN_MIB`,
/// and each one with more than twice as much.
const COUNTED_IN_MIB: usize = TEXT_IN_MIB * 2;

/// The most parts that aliases can repeat. A repeated field with an empty list has three:
/// its name, the start of the list, and its end. No value has more, so a file with up to
/// `VALUES` never reaches it. An alias and the sign before the next one have three bytes, so
/// aliases of single values never reach it either.
const REPEATED: usize = LARGEST / 3;

/// The most parts that the parser keeps a second time for the anchors around them. Three
/// lists and mappings stand around each field of a task. The field has 8 such copies where
/// it, its name, and they have an anchor, and 12 where it holds an empty list. The task
/// itself has 6. The smallest task with its three lists has the most copies for each value:
/// 82 for 9 values, so 200,000 values have at most 1,822,222.
const KEPT: usize = 1_850_000;

/// The most text that the parser keeps a second time for the anchors around it. In a task
/// file, a text has at most the four lists and mappings around it, and an anchor of its own.
const KEPT_TEXT_IN_MIB: usize = COUNTED_IN_MIB * 5;

/// The one value of a text, or where the text is no YAML.
pub fn parse(text: &[u8]) -> Result<Node, Problem> {
    let text = std::str::from_utf8(text).map_err(|error| {
        let before = &text[..error.valid_up_to()];
        let line = before.split(|byte| *byte == b'\n').count();
        Problem::new(line, "the text is no UTF-8")
    })?;
    let text = &with_remarks(text);
    let options = serde_saphyr::options! {
        with_snippet: false,
        strict_booleans: true,
        // The reader names each repeated key beside every other problem.
        duplicate_keys: DuplicateKeyPolicy::PassThrough,
        budget: serde_saphyr::budget! {
            max_depth: DEPTH,
            flow_nesting_limit: DEPTH,
            max_recorded_anchor_events: KEPT,
            max_recorded_anchor_bytes: KEPT_TEXT_IN_MIB * 1024 * 1024,
            max_total_scalar_bytes: COUNTED_IN_MIB * 1024 * 1024,
            // The number of the values and the size of the file bound each of these.
            max_events: usize::MAX,
            max_nodes: COUNTED,
            max_aliases: usize::MAX,
            max_anchors: usize::MAX,
            max_merge_keys: usize::MAX,
            enforce_alias_anchor_ratio: false,
        },
        alias_limits: serde_saphyr::alias_limits! { max_total_replayed_events: REPEATED },
    };
    serde_saphyr::from_str_with_options::<Spanned<Value>>(text, options)
        .map(node)
        .map_err(|error| {
            let line = error.location().map_or(1, |place| line_of(place.line()));
            Problem::new(line, cause(&error))
        })
}

/// The same text, where each line with a `%` before the first value is a comment. The
/// parser refuses some of them, and it has no option for that. Only a tag that the parser
/// takes keeps its line, because a value can use it.
fn with_remarks(text: &str) -> Cow<'_, str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let is_empty = |rest: &str| {
        let rest = rest.trim_start_matches([' ', '\t']);
        rest.is_empty() || rest.starts_with(['#', '\r', '\n'])
    };
    let (mut remarks, mut tags, mut handles) = (Vec::new(), Vec::new(), BTreeSet::new());
    let mut is_begun = false;
    let mut start = 0;
    for line in text.split_inclusive(['\r', '\n']) {
        let after_the_mark = line.strip_prefix("---").filter(|_| !is_begun);
        if line.starts_with('%') {
            let handle = tag_of(line).filter(|_| !is_begun);
            if handle.is_some_and(|handle| handles.insert(handle)) {
                tags.push(start);
            } else {
                remarks.push(start);
            }
        } else if let Some(rest) = after_the_mark {
            is_begun = true;
            if !is_empty(rest) {
                break;
            }
        } else if !is_empty(line) {
            break;
        }
        start += line.len();
    }
    // A tag needs the mark after it.
    if !is_begun {
        remarks.append(&mut tags);
    }
    let mut text = Cow::Borrowed(text);
    for place in remarks {
        text.to_mut().replace_range(place..=place, "#");
    }
    text
}

/// The name that a line gives to a tag, where the parser takes the line.
fn tag_of(line: &str) -> Option<&str> {
    let mut words = line.split([' ', '\t']);
    let is_a_tag = words.next() == Some("%TAG");
    let handle = words.find(|word| !word.is_empty())?;
    let is_taken = || serde_saphyr::from_str::<u8>(&format!("{line}\n--- 0\n")).is_ok();
    (is_a_tag && is_taken()).then_some(handle)
}

/// Why nobody can read a text, in words for the person who wrote it. The texts of
/// the library talk to a programmer.
fn cause(error: &Error) -> String {
    let deep = || format!("the values stand more than {DEPTH} levels deep. Take brackets out");
    let too_many = "the file holds more than 200,000 values, where an alias counts as each value \
                    that it repeats"
        .to_owned();
    let cause = match error {
        Error::AliasError { error, .. } => return cause(error),
        // The parser has a limit of its own.
        Error::ExternalMessage { msg, .. } if msg.contains("recursion limit") => return deep(),
        Error::ExternalMessage { msg, .. } => return format!("the text is no right YAML: {msg}"),
        Error::MultipleDocuments { .. } => {
            "the file holds a second document. Take the line `---` between them out"
        }
        Error::UnknownAnchor { .. } => "no anchor before this line has the name of the alias",
        Error::RecursiveReferencesRequireWeakTypes { .. } => {
            "an alias stands inside its own anchor"
        }
        Error::MergeValueNotMapOrSeqOfMaps { .. } => "`<<` takes only the fields of an anchor",
        Error::AliasReplayLimitExceeded { .. } | Error::AliasReplayStackDepthExceeded { .. } => {
            return too_many;
        }
        Error::Budget { breach, .. } => match breach {
            BudgetBreach::Depth { .. } => return deep(),
            BudgetBreach::Nodes { .. } => return too_many,
            BudgetBreach::ScalarBytes { .. } => {
                return format!(
                    "the file holds more than {TEXT_IN_MIB} MiB of text, where an alias counts \
                     as each text that it repeats"
                );
            }
            BudgetBreach::RecordedAnchorBytes { .. } => {
                "the anchors hold more text inside each other than the program takes"
            }
            _ => "the anchors hold more values inside each other than the program takes",
        },
        _ => "the text is no right YAML",
    };
    cause.to_owned()
}

fn line_of(line: u64) -> usize {
    // A value that no line holds, such as the one of an empty text, has line 0.
    usize::try_from(line).unwrap_or(usize::MAX).max(1)
}

fn node(value: Spanned<Value>) -> Node {
    Node {
        line: line_of(value.referenced.line()),
        value: value.value,
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(AnyValue)
    }
}

struct AnyValue;

impl<'de> Visitor<'de> for AnyValue {
    type Value = Value;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("a value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Nothing)
    }

    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Nothing)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        Value::deserialize(deserializer)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Value, E> {
        Ok(Value::Other)
    }

    fn visit_i64<E>(self, number: i64) -> Result<Value, E> {
        Ok(u64::try_from(number).map_or(Value::Other, Value::Number))
    }

    fn visit_u64<E>(self, number: u64) -> Result<Value, E> {
        Ok(Value::Number(number))
    }

    fn visit_i128<E>(self, _: i128) -> Result<Value, E> {
        Ok(Value::Other)
    }

    fn visit_u128<E>(self, _: u128) -> Result<Value, E> {
        Ok(Value::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Value, E> {
        Ok(Value::Other)
    }

    fn visit_bytes<E>(self, _: &[u8]) -> Result<Value, E> {
        Ok(Value::Other)
    }

    fn visit_str<E>(self, text: &str) -> Result<Value, E> {
        Ok(Value::Text(text.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Value, A::Error> {
        let mut nodes = Vec::new();
        while let Some(value) = list.next_element()? {
            nodes.push(node(value));
        }
        Ok(Value::List(nodes))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut fields = Vec::new();
        while let Some(key) = map.next_key::<Spanned<Value>>()? {
            let key = Key {
                line: line_of(key.referenced.line()),
                name: match key.value {
                    Value::Text(name) => Some(name),
                    _ => None,
                },
            };
            fields.push((key, node(map.next_value()?)));
        }
        Ok(Value::Map(fields))
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn field(line: usize, name: &str, at: usize, value: Value) -> (Key, Node) {
        let name = Some(name.to_owned());
        (Key { line, name }, Node { line: at, value })
    }

    #[test]
    fn each_value_has_its_line_and_its_kind() {
        let text = "a: 1\nb:\n  - x\n  - \"2\"\nc: yes\nd:\ne: 1.5\nf: |\n  one\n  two\n";
        let texts = [(3, "x"), (4, "2")].map(|(line, text)| Node {
            line,
            value: Value::Text(text.to_owned()),
        });
        let root = parse(text.as_bytes()).unwrap();
        let Value::Map(fields) = root.value else {
            panic!("{root:?}");
        };
        assert_eq!(fields[0], field(1, "a", 1, Value::Number(1)));
        assert_eq!(fields[1], field(2, "b", 3, Value::List(texts.into())));
        assert_eq!(fields[2], field(5, "c", 5, Value::Text("yes".to_owned())));
        assert_eq!(fields[3].0.line, 6);
        assert_eq!(fields[3].1.value, Value::Nothing);
        assert_eq!(fields[4], field(7, "e", 7, Value::Other));
        assert_eq!(fields[5].1.value, Value::Text("one\ntwo\n".to_owned()));
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_text_that_is_no_yaml_names_its_line() {
        for (text, lines) in [
            (&b"a: 1\nb: [x\n"[..], 2..=3),
            (b"a: 1\n---\nb: 2\n", 2..=3),
            (b"a: 1\nb: *x\n", 2..=2),
            (b"a: 1\nb: &x [*x]\n", 2..=2),
            (b"a: &x 1\n<<: *x\n", 1..=2),
            (b"a: \"x\n", 1..=2),
            (b"a: 1\n\tb: 2\n", 1..=2),
            (b"a: b: c\n", 1..=1),
            (b"a: 1\nb: \xff\n", 2..=2),
        ] {
            let problem = parse(text).unwrap_err();
            assert!(lines.contains(&problem.line), "{problem:?}");
            assert!(!problem.text.contains('\n'), "{problem:?}");
            // These are words of the library for a programmer.
            for word in ["Policy", "Options", "from_", "::", "<"] {
                let is_there = problem.text.contains(word) && !problem.text.contains("`<<`");
                assert!(!is_there, "{problem:?}");
            }
        }
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_few_lines_cannot_keep_the_program_busy() {
        // Each line repeats the last one ten times.
        let mut text = "a0: &a0 [1, 1, 1, 1, 1, 1, 1, 1, 1, 1]\n".to_owned();
        for number in 1..=8 {
            let last = vec![format!("*a{}", number - 1); 10].join(", ");
            let _ = writeln!(text, "a{number}: &a{number} [{last}]");
        }
        let problem = parse(text.as_bytes()).unwrap_err();
        assert!((3..=9).contains(&problem.line), "{problem:?}");
        assert!(problem.text.contains("200,000 values"), "{problem:?}");
        let long = format!(
            "a: &a {}\nb: [{}]\n",
            "x".repeat(70_000),
            "*a,".repeat(1700)
        );
        let problem = parse(long.as_bytes()).unwrap_err();
        assert_eq!(problem.line, 2);
        assert!(problem.text.contains("16 MiB of text"), "{problem:?}");
        let kept = format!(
            "{}{}{}",
            "&a [".repeat(15),
            "1,".repeat(150_000),
            "]".repeat(15)
        );
        let problem = parse(kept.as_bytes()).unwrap_err();
        assert!(problem.text.contains("the anchors"), "{problem:?}");
        // The parser copies only a text that differs from the one in the file.
        let held = format!(
            "{}&a \"\\t{}\",{}{}",
            "&a [".repeat(14),
            "x".repeat(60_000),
            "*a,".repeat(300),
            "]".repeat(14)
        );
        let problem = parse(held.as_bytes()).unwrap_err();
        assert!(
            problem.text.contains("the anchors hold more text"),
            "{problem:?}"
        );
        for one in ["[", "- ", "{a: ", "? "] {
            let problem = parse(one.repeat(100_000).as_bytes()).unwrap_err();
            assert_eq!(problem.line, 1);
            assert!(problem.text.contains("deep"), "{problem:?}");
        }
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn no_number_of_short_values_or_aliases_is_a_problem() {
        // Each of these is above a limit that the library has by itself.
        for text in [
            format!("a: &a x\nb: [{}]\n", "*a,".repeat(50_001)),
            format!("a: [{}]\n", "&a x,".repeat(50_001)),
            format!("[{}]\n", "1,".repeat(VALUES - 1)),
            format!("a: &a {{b: x}}\nc:\n{}", "- {<<: *a}\n".repeat(10_001)),
            // Each alias takes its text from the one before it.
            (1..100).fold("a: &a0 x\n".to_owned(), |text, number| {
                format!("{text}b{number}: [&a{number} x, *a{}]\n", number - 1)
            }),
        ] {
            let start = &text[..20];
            assert!(parse(text.as_bytes()).is_ok(), "{start}");
        }
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn each_line_with_a_percent_sign_before_the_values_is_no_problem() {
        let long = "x".repeat(2000);
        let words = "x ".repeat(20);
        for start in [
            "%YAML 1.2\n---\n".to_owned(),
            format!("%FOO {words}\n\n# x\n%{long}\n---\n"),
            format!("# x\n% {words}\n"),
            "%YAML 1.2\n".to_owned(),
            "\u{feff}%YAML 1.2\n%FOO\n".to_owned(),
            "%YAML 1.2\n%YAML 1.2\n%YAML x\n---\n".to_owned(),
            "---\n%YAML 1.2\n%TAG !x! y\n".to_owned(),
            "%FOO\n".repeat(3000),
            // A tag has no meaning here, or the library does not take it.
            "%TAG !x! y\n".to_owned(),
            format!("%TAG !x! {long}\n---\n"),
            "%TAG !x! y\n%TAG !x! z\n%TAG x\n%TAG\n--- # x\n".to_owned(),
        ] {
            let lines = start.lines().count();
            let root = parse(format!("{start}a: %x\nb: \"%y\"\n").as_bytes());
            let problem = root.unwrap_err();
            // The values keep their lines and their own signs.
            assert_eq!(problem.line, lines + 1, "{start:.20}");
            let root = parse(format!("{start}b: \"%y\"\n").as_bytes()).unwrap();
            let value = Value::Text("%y".to_owned());
            let wanted = vec![field(lines + 1, "b", lines + 1, value)];
            assert_eq!(root.value, Value::Map(wanted), "{start:.20}");
        }
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_text_with_a_percent_sign_stays_as_it_is() {
        // The first value starts on the line before the sign.
        for start in ["{b: \"x", "{b: 'x", "# x\r{b: \"x", "--- {b: \"x"] {
            let quote = if start.contains('"') { '"' } else { '\'' };
            let text = format!("{start}\n%y{quote}}}\n");
            let Value::Map(fields) = parse(text.as_bytes()).unwrap().value else {
                panic!("{text}");
            };
            assert_eq!(fields[0].1.value, Value::Text("x %y".to_owned()), "{text}");
        }
    }

    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn a_file_can_use_its_own_tag() {
        let own = "%TAG !x! tag:yaml.org,2002:\n";
        for start in ["---\n", "%FOO\n# x\n---\nb: 1\n", "--- # x\n"] {
            let text = format!("{own}{start}a: !x!str 1\n");
            let Value::Map(fields) = parse(text.as_bytes()).unwrap().value else {
                panic!("{text}");
            };
            let last = fields.last().unwrap();
            assert_eq!(last.1.value, Value::Text("1".to_owned()), "{text}");
        }
    }
}
