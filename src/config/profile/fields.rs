//! The check of a profile, one field after the other. A mistake of one field
//! hides no mistake of another one.

use std::collections::BTreeMap;

use regex::Regex;
use toml::Value;
use toml::de::DeTable;

use super::Profile;
use crate::config::check::{self, holds_a_secret, line_at};
use crate::config::key::nearest;
use crate::config::problem::Problem;
use crate::domain::path_pattern::is_full;
use crate::domain::version::Version;

/// One field, such as `message.way`.
#[derive(Debug)]
pub struct Field {
    pub path: &'static str,
    pub takes: Takes,
}

#[derive(Clone, Copy, Debug)]
pub enum Takes {
    Text,
    /// A text with a version, such as `1.2.3`.
    Version,
    /// A path that starts with `/` or `~/`.
    Path,
    /// A list with the names or the paths of programs. Only a path holds `*`.
    Programs,
    /// A program and its arguments.
    Command,
    /// A list of texts.
    List,
    /// The arguments of a command. One can be empty.
    Arguments,
    /// One text, or a list of texts.
    TextOrList,
    /// A regular expression with one group.
    Pattern,
    /// A whole number from 1.
    Count,
    /// A table with the name of one field and its value: a text, a number, true, or
    /// false.
    Pair,
    /// One of these texts.
    OneOf(&'static [&'static str]),
    /// A list of abilities: the names of the fields, of the tables, and of the
    /// events.
    Abilities,
}

impl Takes {
    fn name(self) -> String {
        match self {
            Self::Text => "a text that is not empty".to_owned(),
            Self::Version => "a version such as `1.2.3`".to_owned(),
            Self::Path => "a path that starts with `/` or `~/`".to_owned(),
            Self::Programs => {
                "a list of one or more names, or of paths that start with `/` or `~/`".to_owned()
            }
            Self::Command => {
                "a command, which is a list with a program and its arguments".to_owned()
            }
            Self::List | Self::Arguments => "a list of texts".to_owned(),
            Self::TextOrList => "a text or a list of texts".to_owned(),
            Self::Pattern => "a regular expression with one group".to_owned(),
            Self::Count => "a whole number from 1".to_owned(),
            Self::Pair => {
                "a table with one field and its value, which is a text, a number, true, or false"
                    .to_owned()
            }
            Self::OneOf(all) => format!("one of {}", all.join(", ")),
            Self::Abilities => "a list of fields and events".to_owned(),
        }
    }

    fn takes(self, value: &Value) -> bool {
        let is_text = |value: &Value| value.as_str().is_some_and(|text| !text.is_empty());
        let is_one_value = |value: &Value| match value {
            Value::Integer(_) | Value::Boolean(_) => true,
            Value::Float(number) => number.is_finite(),
            value => is_text(value),
        };
        let is_list = |value: &Value| value.as_array().is_some_and(|all| all.iter().all(is_text));
        match self {
            Self::Text => is_text(value),
            Self::Version => value.as_str().and_then(Version::find).is_some(),
            Self::Path => value.as_str().is_some_and(is_full),
            Self::Programs => {
                let is_program = |text: &str| is_full(text) || !text.contains(['/', '*']);
                is_list(value)
                    && value.as_array().is_some_and(|all| {
                        let mut all = all.iter().filter_map(Value::as_str).peekable();
                        all.peek().is_some() && all.all(is_program)
                    })
            }
            // An argument can be empty, and the name of a program cannot.
            Self::Command => value.as_array().is_some_and(|all| {
                all.first().is_some_and(is_text) && all.iter().all(Value::is_str)
            }),
            Self::List | Self::Abilities => is_list(value),
            Self::Arguments => value
                .as_array()
                .is_some_and(|all| all.iter().all(Value::is_str)),
            Self::TextOrList => {
                is_text(value)
                    || (is_list(value) && value.as_array().is_some_and(|all| !all.is_empty()))
            }
            Self::Pattern => value
                .as_str()
                .and_then(|text| Regex::new(text).ok())
                .is_some_and(|pattern| pattern.captures_len() == 2),
            Self::Count => value.as_integer().is_some_and(|number| number > 0),
            Self::Pair => value
                .as_table()
                .is_some_and(|all| all.len() == 1 && all.values().all(is_one_value)),
            Self::OneOf(all) => value.as_str().is_some_and(|text| all.contains(&text)),
        }
    }
}

/// The fields that a file sets, with their lines.
pub struct Given<'a> {
    origin: &'a str,
    fields: &'static [Field],
    values: &'a toml::Table,
    lines: BTreeMap<String, usize>,
    problems: Vec<Problem>,
}

/// The programs of one field at the top of a file, whatever else is wrong there.
pub fn programs(bytes: &[u8], field: &str) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(bytes);
    let (document, _) = DeTable::parse_recoverable(&text);
    let value = document.get_ref().get(field)?.get_ref();
    let texts = value.as_array()?.iter();
    let texts = texts.map(|one| one.get_ref().as_str().map(str::to_owned));
    let texts: Vec<String> = texts.collect::<Option<_>>()?;
    let is_right = Takes::Programs.takes(&Value::from(texts.clone()));
    is_right.then_some(texts)
}

/// Read a profile, or name each mistake.
pub fn read<T: Profile>(origin: &str, bytes: &[u8]) -> Result<T, Vec<Problem>> {
    let of_the_file = |problem: Problem| problem.of_the_users_of(origin);
    let (document, values) =
        check::read(origin, bytes).map_err(|problem| vec![of_the_file(problem)])?;
    let mut given = Given {
        origin,
        fields: T::FIELDS,
        values: &values,
        lines: BTreeMap::new(),
        problems: Vec::new(),
    };
    given.walk("", document.get_ref(), &values, bytes);
    // A field with a mistake can be the reason why another one is missing.
    if given.problems.is_empty() {
        T::check(&mut given);
    }
    let mut problems = given.problems;
    if problems.is_empty() {
        return values.try_into().map_err(|_| {
            // The fields above say the same as the types, and a test compares them.
            let message = "the profile cannot be read".to_owned();
            vec![of_the_file(Problem::of_everything(
                origin,
                None,
                message,
                "correct the text",
            ))]
        });
    }
    problems.sort_by_key(|problem| problem.line);
    Err(problems)
}

impl Given<'_> {
    fn walk(&mut self, above: &str, table: &DeTable<'_>, values: &toml::Table, bytes: &[u8]) {
        for (name, place) in table {
            let Some(value) = values.get(name.get_ref().as_ref()) else {
                continue;
            };
            let path = format!("{above}{}", name.get_ref());
            let line = line_at(bytes, name.span().start);
            self.lines.insert(path.clone(), line);
            let is_table = self.is_a_table(&path);
            if let Some(field) = self.fields.iter().find(|field| field.path == path) {
                self.field(field, line, value);
            } else if !is_table {
                self.unknown(above, name.get_ref(), line);
            } else if let (Some(table), Some(values)) =
                (place.get_ref().as_table(), value.as_table())
            {
                self.walk(&format!("{path}."), table, values, bytes);
            } else {
                self.add(Some(line), format!("`{path}` takes a table"), &path);
            }
        }
    }

    fn is_a_table(&self, path: &str) -> bool {
        let below = format!("{path}.");
        self.fields
            .iter()
            .any(|field| field.path.starts_with(&below))
    }

    fn field(&mut self, field: &Field, line: usize, value: &Value) {
        let path = field.path;
        if holds_a_secret(value) {
            let message = format!("`{path}` holds a secret, and a profile takes none");
            self.add(Some(line), message, path);
        } else if !field.takes.takes(value) {
            self.add(
                Some(line),
                format!("`{path}` takes {}", field.takes.name()),
                path,
            );
        } else if matches!(field.takes, Takes::Abilities) {
            let all = value.as_array().into_iter().flatten();
            for name in all.filter_map(Value::as_str) {
                let is_known = self.is_a_table(name)
                    || self.fields.iter().any(|field| {
                        let event = field.path.strip_prefix("events.");
                        field.path == name || event == Some(name)
                    });
                if !is_known {
                    let message =
                        format!("`{path}` holds `{name}`, which is no field and no event");
                    self.add(Some(line), message, path);
                }
            }
        }
    }

    fn unknown(&mut self, above: &str, name: &str, line: usize) {
        let below = self
            .fields
            .iter()
            .filter_map(|field| field.path.strip_prefix(above));
        let mut known: Vec<String> = Vec::new();
        for path in below {
            let name = path.split('.').next().unwrap_or(path);
            if !known.iter().any(|one| one == name) {
                known.push(name.to_owned());
            }
        }
        let fix = nearest(&known, name).map_or_else(
            || format!("remove `{above}{name}`"),
            |near| format!("rename `{above}{name}` to `{above}{near}`"),
        );
        let known = known.join(", ");
        let message = format!("`{above}{name}` is an unknown field. The known ones there: {known}");
        self.push(Some(line), message, &fix);
    }

    fn add(&mut self, line: Option<usize>, message: String, path: &str) {
        self.push(line, message, &format!("correct `{path}`"));
    }

    fn push(&mut self, line: Option<usize>, message: String, fix: &str) {
        let problem = Problem::of_everything(self.origin, line, message, fix);
        self.problems.push(problem.of_the_users_of(self.origin));
    }

    /// Whether the file sets a field or a table.
    pub fn has(&self, path: &str) -> bool {
        self.lines.contains_key(path)
    }

    pub fn value(&self, path: &str) -> Option<&Value> {
        let mut names = path.split('.');
        let first = self.values.get(names.next()?)?;
        names.try_fold(first, |value, name| value.get(name))
    }

    /// Whether a field has this text.
    pub fn is(&self, path: &str, text: &str) -> bool {
        self.value(path).and_then(Value::as_str) == Some(text)
    }

    /// Every profile needs the field.
    pub fn must_have(&mut self, path: &str) {
        if !self.has(path) {
            let message = format!("the field `{path}` is missing");
            self.push(None, message, &format!("add `{path}`"));
        }
    }

    /// The field at `because` needs another one.
    pub fn needs(&mut self, because: &str, path: &str) {
        if self.has(because) && !self.has(path) {
            let line = self.lines.get(because).copied();
            let message = format!("`{because}` needs the field `{path}`, which is missing");
            self.push(line, message, &format!("add `{path}`"));
        }
    }

    /// A field that is right alone has a mistake beside another one.
    pub fn refuse(&mut self, path: &str, why: &str, fix: &str) {
        let line = self.lines.get(path).copied();
        self.push(line, why.to_owned(), fix);
    }

    /// A word in braces that has no value in this command.
    pub fn refuses_the_word(&mut self, path: &str, word: &str) {
        let word = format!("{{{word}}}");
        let parts = self.value(path).and_then(Value::as_array);
        let mut parts = parts.into_iter().flatten().filter_map(Value::as_str);
        if parts.any(|part| part.contains(&word)) {
            let line = self.lines.get(path).copied();
            let message = format!("`{path}` holds `{word}`, which has no value there");
            self.add(line, message, path);
        }
    }
}
