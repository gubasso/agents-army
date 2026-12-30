//! The check of `agents.list`, one entry after the other.

use std::collections::BTreeMap;

use toml::Spanned;
use toml::de::DeValue;

use super::check::{holds_a_secret, line_at};
use super::key::nearest;
use super::profile::is_name;
use crate::domain::enabled::{Enabled, is_id, is_program};

/// The fields of an entry.
const FIELDS: [&str; 4] = ["id", "command", "profile", "args"];

/// The entries of a list, with the line of each id.
#[derive(Debug, Default)]
pub struct List {
    pub entries: Vec<Enabled>,
    pub lines: BTreeMap<String, usize>,
    /// The line of the first entry.
    pub line: Option<usize>,
    pub mistakes: Vec<Mistake>,
}

/// What is wrong in one entry, and what corrects it.
#[derive(Debug, PartialEq, Eq)]
pub struct Mistake {
    pub line: usize,
    pub message: String,
    pub fix: String,
}

impl List {
    /// Read the list. `line` is the one of its key.
    pub fn read(line: usize, place: &DeValue<'_>, value: &toml::Value, bytes: &[u8]) -> Self {
        let mut list = Self::default();
        let (Some(places), Some(values)) = (place.as_array(), value.as_array()) else {
            list.add(line, "takes a list of tables", "correct `agents.list`");
            return list;
        };
        if values.is_empty() {
            let fix = "add an entry with an `id` and a `command`";
            list.add(line, "has no entry, so no session can open", fix);
        }
        for (place, value) in places.iter().zip(values) {
            let line = line_at(bytes, place.span().start);
            list.line = list.line.or(Some(line));
            list.entry(line, place, value, bytes);
        }
        list
    }

    /// The line of the first field that holds a secret. `line` is the one of the key.
    pub fn line_of_a_secret(
        line: usize,
        place: &DeValue<'_>,
        value: &toml::Value,
        bytes: &[u8],
    ) -> usize {
        let entries = place.as_array().into_iter().flatten();
        let mut entries = entries.zip(value.as_array().into_iter().flatten());
        let Some((place, value)) = entries.find(|(_, value)| holds_a_secret(value)) else {
            return line;
        };
        let fields = place.get_ref().as_table().into_iter().flatten();
        let mut fields = fields.map(|(name, _)| name);
        let field = fields.find(|name| {
            let value = value.get(name.get_ref().as_ref());
            value.is_some_and(holds_a_secret)
        });
        line_at(
            bytes,
            field.map_or_else(|| place.span(), Spanned::span).start,
        )
    }

    fn add(&mut self, line: usize, what: &str, fix: &str) {
        self.mistakes.push(Mistake {
            line,
            message: format!("`agents.list` {what}"),
            fix: fix.to_owned(),
        });
    }

    fn entry(
        &mut self,
        line: usize,
        place: &Spanned<DeValue<'_>>,
        value: &toml::Value,
        bytes: &[u8],
    ) {
        let (Some(places), Some(values)) = (place.get_ref().as_table(), value.as_table()) else {
            self.add(line, "takes a list of tables", "correct `agents.list`");
            return;
        };
        let line_of = |field: &str| {
            let mut names = places.iter().map(|(name, _)| name);
            let name = names.find(|name| name.get_ref() == field);
            name.map_or(line, |name| line_at(bytes, name.span().start))
        };
        let before = self.mistakes.len();
        for name in values
            .keys()
            .filter(|name| !FIELDS.contains(&name.as_str()))
        {
            let known = FIELDS.map(str::to_owned);
            let fix = nearest(&known, name).map_or_else(
                || format!("remove `{name}`"),
                |near| format!("rename `{name}` to `{near}`"),
            );
            let what = format!(
                "holds the unknown field `{name}`. The known ones there: {}",
                FIELDS.join(", ")
            );
            self.add(line_of(name), &what, &fix);
        }
        let text = |field: &str| values.get(field).and_then(toml::Value::as_str);
        let id = text("id").filter(|id| is_id(id));
        match id {
            Some(id) if self.lines.contains_key(id) => {
                let what = format!("holds two entries with the id `{id}`");
                self.add(line_of("id"), &what, "give this entry another id");
            }
            Some(id) => {
                self.lines.insert(id.to_owned(), line_of("id"));
            }
            None => {
                let what = "needs an `id` of 1 to 64 characters of `a-z`, `0-9`, and `-` in each \
                            entry";
                self.add(line_of("id"), what, "correct the `id` of this entry");
            }
        }
        let command = values.get("command").and_then(command_of);
        if command.is_none() {
            let what = "needs a `command` in each entry: a list of texts that starts with the \
                        name of a program, or with a path that starts with `/` or `~/`, and that holds \
                        no NUL character. The first text holds no word in braces";
            self.add(
                line_of("command"),
                what,
                "correct the `command` of this entry",
            );
        }
        let profile = text("profile").filter(|name| is_name(name));
        if values.contains_key("profile") && profile.is_none() {
            let what = "takes the name of an agent profile as `profile`";
            self.add(
                line_of("profile"),
                what,
                "correct the `profile` of this entry",
            );
        }
        let args = values
            .get("args")
            .map_or_else(|| Some(Vec::new()), words_of);
        if args.is_none() {
            let what = "takes a list of texts with no NUL character as `args`";
            self.add(line_of("args"), what, "correct the `args` of this entry");
        }
        if self.mistakes.len() == before
            && let (Some(id), Some(command), Some(args)) = (id, command, args)
        {
            self.entries.push(Enabled {
                id: id.to_owned(),
                command,
                profile: profile.map(str::to_owned),
                args,
            });
        }
    }
}

fn command_of(value: &toml::Value) -> Option<Vec<String>> {
    let words = words_of(value)?;
    words.first().filter(|program| is_program(program))?;
    Some(words)
}

/// The words for a program. None can hold a NUL character.
fn words_of(value: &toml::Value) -> Option<Vec<String>> {
    let word = |word: &toml::Value| {
        let word = word.as_str().filter(|word| !word.contains('\0'));
        word.map(str::to_owned)
    };
    value.as_array()?.iter().map(word).collect()
}
