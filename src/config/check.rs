//! The check of `config.toml`, one key after the other. A mistake of one key
//! hides no mistake of another one.

use std::collections::BTreeMap;

use figment::Figment;
use figment::providers::Serialized;
use serde_json::Value;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::enabled::List;
use super::key::{Key, unknown_key};
use super::options::{Setting, settings};
use super::problem::Problem;
use super::types::Config;
use crate::domain::keyboard::{self, Conflict, Prefix};
use crate::domain::path_pattern::NoProjectPath;
use crate::domain::secret;

/// The key with the agents that the user enabled.
pub const LIST: [&str; 2] = ["agents", "list"];

/// The value of one key, or `None` where it is hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub value: Option<Value>,
    pub line: Option<usize>,
}

pub type Entries = BTreeMap<Vec<String>, Entry>;

/// What a file sets, without the values that have a mistake.
#[derive(Debug, Default)]
pub struct Checked {
    pub entries: Entries,
    /// The path of each section of a project, as the file writes it.
    pub projects: Vec<String>,
    pub problems: Vec<Problem>,
    /// The path and the mistake of each key or table whose value nobody can take.
    pub mistakes: Vec<(Vec<String>, String)>,
    /// Whether nobody can read the file, so that what it sets stays unknown.
    pub is_closed: bool,
    /// The line of each id in `agents.list`.
    pub agents: BTreeMap<String, usize>,
    /// Whether a mistake in `agents.list` hides which agents the user enabled.
    pub hides_the_agents: bool,
}

/// Read a file and check each key of it.
pub fn check(origin: &str, bytes: &[u8]) -> Checked {
    let mut checked = Checked::default();
    let (document, values) = match read(origin, bytes) {
        Ok(both) => both,
        Err(problem) => {
            checked.problems.push(problem);
            checked.is_closed = true;
            return checked;
        }
    };
    let mut walk = Walk {
        origin,
        bytes,
        checked: &mut checked,
    };
    walk.table(&[], document.get_ref(), &values);
    checked.find_conflicts(origin);
    checked.problems.sort_by_key(|problem| problem.line);
    checked
}

/// Read a text of TOML. The first result knows the lines, and the second one the
/// values.
pub(super) fn read<'a>(
    origin: &str,
    bytes: &'a [u8],
) -> Result<(Spanned<DeTable<'a>>, toml::Table), Problem> {
    let problem = |line, message, fix| Problem::of_everything(origin, Some(line), message, fix);
    let text = std::str::from_utf8(bytes).map_err(|error| {
        let line = line_at(bytes, error.valid_up_to());
        problem(
            line,
            "the text is no UTF-8".to_owned(),
            "write the text in UTF-8",
        )
    })?;
    let syntax = |error: toml::de::Error| {
        let line = error.span().map_or(1, |span| line_at(bytes, span.start));
        // The parser can quote a part of the line.
        let cause = if secret::is_in(error.message()) {
            "a value cannot be read"
        } else {
            error.message()
        };
        let message = format!("the text is no TOML: {}", cause.replace('\n', ", "));
        problem(line, message, "correct the text")
    };
    let document = DeTable::parse(text).map_err(syntax)?;
    let values = toml::from_str::<toml::Table>(text).map_err(syntax)?;
    Ok((document, values))
}

pub(super) fn line_at(bytes: &[u8], offset: usize) -> usize {
    let before = &bytes[..offset.min(bytes.len())];
    before.split(|byte| *byte == b'\n').count()
}

impl Checked {
    fn add(&mut self, origin: &str, line: usize, message: String, fix: &str) {
        let problem = Problem::of_everything(origin, Some(line), message, fix);
        self.problems.push(problem);
    }

    /// Two actions of one view cannot have the same key.
    fn find_conflicts(&mut self, origin: &str) {
        let is_key = |path: &[String]| path.len() == 3 && path[..2] == ["inbox", "keys"];
        let value = |entry: &Entry| entry.value.as_ref()?.as_str().map(str::to_owned);
        let mut keys = keyboard::first_keys();
        let mut own = Vec::new();
        for (path, entry) in &self.entries {
            let key = value(entry).and_then(|text| keyboard::Key::parse(&text).ok());
            if let (true, Some(key)) = (is_key(path), key) {
                own.push((entry.line.unwrap_or_default(), path[2].clone()));
                keys.insert(path[2].clone(), key);
            }
        }
        let prefix = ["inbox", "prefix"].map(str::to_owned);
        let prefix = self.entries.get(&prefix[..]).and_then(value);
        let prefix = prefix.and_then(|text| Prefix::parse(&text).ok());
        let prefix = prefix.unwrap_or_default();
        own.sort();
        for (place, (line, action)) in own.iter().enumerate() {
            let Some(conflict) = keyboard::conflict(action, &keys, &prefix) else {
                continue;
            };
            let other = match conflict {
                // The later line of two gets the report.
                Conflict::Action(other) if own[place + 1..].iter().any(|(_, own)| own == other) => {
                    continue;
                }
                Conflict::Action(other) => format!("the action `{other}` has this one"),
                Conflict::Fixed => "this one always works in a list".to_owned(),
                Conflict::Prefix => "this one is the prefix key".to_owned(),
            };
            let key = format!("inbox.keys.{action}");
            let message =
                format!("`{key}` takes a key that no other action of the view has, and {other}");
            self.add(origin, *line, message, &format!("give `{key}` another key"));
            self.entries
                .remove(&["inbox", "keys", action.as_str()].map(str::to_owned)[..]);
        }
    }
}

/// One walk through the tables of a file.
struct Walk<'a> {
    origin: &'a str,
    bytes: &'a [u8],
    checked: &'a mut Checked,
}

impl Walk<'_> {
    fn table(&mut self, above: &[String], table: &DeTable<'_>, values: &toml::Table) {
        for (name, place) in table {
            let Some(value) = values.get(name.get_ref().as_ref()) else {
                continue;
            };
            let line = line_at(self.bytes, name.span().start);
            let path = [above, &[name.get_ref().to_string()]].concat();
            self.entry(path, line, place, value);
        }
    }

    fn entry(
        &mut self,
        path: Vec<String>,
        line: usize,
        place: &Spanned<DeValue<'_>>,
        value: &toml::Value,
    ) {
        let key = Key(path);
        if let Some(wrong) = key.wrong_path() {
            let message = format!("`{wrong}` is no path of a project, because {NoProjectPath}");
            let fix = format!("correct `{wrong}`");
            self.add(line, message, &fix);
            return;
        }
        let known = self.checked.problems.len();
        let mut is_a_table = false;
        if let Some(setting) = key.setting() {
            if key == Key::of(&LIST) {
                self.agents(&key, line, place, value);
            } else {
                self.value(&key, line, setting, value);
            }
        } else if !settings().iter().any(|setting| setting.starts_with(&key.0)) {
            self.unknown(&key, line);
        } else if let (Some(table), Some(values)) = (place.get_ref().as_table(), value.as_table()) {
            if let [above, name] = &key.0[..]
                && above == "projects"
            {
                self.checked.projects.push(name.clone());
            }
            self.table(&key.0, table, values);
            is_a_table = true;
        } else {
            let message = format!("`{key}` takes a table");
            self.add(line, message, &format!("correct `{key}`"));
        }
        // Each key of a table has its own one.
        if !is_a_table && let Some(first) = self.checked.problems.get(known) {
            self.checked.mistakes.push((key.0, first.text()));
        }
    }

    /// Take the list of the agents, or name each mistake in it.
    fn agents(
        &mut self,
        key: &Key,
        line: usize,
        place: &Spanned<DeValue<'_>>,
        value: &toml::Value,
    ) {
        if holds_a_secret(value) {
            let wrong = List::line_of_a_secret(line, place.get_ref(), value, self.bytes);
            self.hide(key, line, wrong);
            self.checked.hides_the_agents = true;
            return;
        }
        let list = List::read(line, place.get_ref(), value, self.bytes);
        self.checked.agents = list.lines;
        if list.mistakes.is_empty() {
            let value = serde_json::to_value(list.entries).unwrap_or_default();
            self.keep(key, list.line.unwrap_or(line), Some(value));
        } else {
            self.checked.hides_the_agents = true;
        }
        for mistake in list.mistakes {
            self.add(mistake.line, mistake.message, &mistake.fix);
        }
    }

    /// Keep no value of a key with a secret, which is a mistake. `wrong` is the line of the
    /// secret.
    fn hide(&mut self, key: &Key, line: usize, wrong: usize) {
        let message = format!("`{key}` holds a secret, and the configuration takes none");
        self.add(wrong, message, &format!("remove the secret from `{key}`"));
        self.keep(key, line, None);
    }

    fn value(&mut self, key: &Key, line: usize, setting: &Setting, value: &toml::Value) {
        if holds_a_secret(value) {
            self.hide(key, line, line);
            return;
        }
        // The types say what a value is, so each value is read alone with them.
        let one = Figment::from(Serialized::default(key.0.as_slice(), value));
        if let (Ok(_), Ok(value)) = (one.extract::<Config>(), serde_json::to_value(value)) {
            self.keep(key, line, Some(value));
            return;
        }
        let article = if setting.kind.starts_with(['i', 'a']) {
            "an"
        } else {
            "a"
        };
        let accepted = setting.accepted.unwrap_or_default();
        let message = format!("`{key}` takes {article} {}: {accepted}", setting.kind);
        self.add(line, message, &format!("correct `{key}`"));
    }

    fn unknown(&mut self, key: &Key, line: usize) {
        let unknown = unknown_key(key);
        let known = unknown.known.join(", ");
        let message = format!("`{key}` is an unknown key. The known ones there: {known}");
        let fix = unknown.near.map_or_else(
            || format!("remove `{key}`"),
            |near| format!("rename `{key}` to `{near}`"),
        );
        self.add(line, message, &fix);
    }

    fn keep(&mut self, key: &Key, line: usize, value: Option<Value>) {
        let entry = Entry {
            value,
            line: Some(line),
        };
        self.checked.entries.insert(key.0.clone(), entry);
    }

    fn add(&mut self, line: usize, message: String, fix: &str) {
        self.checked.add(self.origin, line, message, fix);
    }
}

/// Whether a value holds a secret in one of its texts.
pub(super) fn holds_a_secret(value: &toml::Value) -> bool {
    match value {
        toml::Value::String(text) => secret::is_in(text),
        toml::Value::Array(all) => {
            let words: Vec<&str> = all.iter().filter_map(toml::Value::as_str).collect();
            secret::is_in_words(&words) || all.iter().any(holds_a_secret)
        }
        toml::Value::Table(table) => table.values().any(holds_a_secret),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// The line and the message of each mistake.
    fn problems(text: &str) -> Vec<(usize, String)> {
        let all = check("config.toml", text.as_bytes()).problems;
        all.into_iter()
            .map(|problem| (problem.line.unwrap(), problem.message))
            .collect()
    }

    #[track_caller]
    fn has_one_problem(text: &str, line: usize, words: &str) {
        let all = problems(text);
        assert_eq!(all.len(), 1, "{text}: {all:?}");
        assert_eq!(all[0].0, line, "{text}: {all:?}");
        assert!(all[0].1.contains(words), "{text}: {all:?}");
    }

    #[test]
    fn each_key_with_a_right_value_is_kept() {
        let text = r#"
[agents]
default = "codex"
[ranks.captain]
quiet = false
edits = true
[general]
home = "~/general"
[places]
first_tab = []
sessions.general = "1"
ranks.worker = "2"
projects."~/Projects/*" = "3"
[messages]
inline = 0
[refresh]
notice_at = 0
[inbox]
prefix = "alt-x"
notify = false
keys.edit = "ctrl-e"
[run]
jobs = 1
command_timeout = "90s"
variables = ["LANG"]
[scripts.checks]
"command/left-behind" = "off"
[projects."~/Projects/shop"]
agent = "pi"
ranks.captain.edits = true
"#;
        let checked = check("config.toml", text.as_bytes());
        assert_eq!(checked.problems, []);
        assert_eq!(checked.entries.len(), 19);
        let path = ["ranks", "captain", "quiet"].map(str::to_owned);
        let expected = Entry {
            value: Some(Value::Bool(false)),
            line: Some(5),
        };
        assert_eq!(checked.entries[&path[..]], expected);
    }

    #[test]
    fn one_run_finds_every_mistake() {
        let text = "[run]\njobs = 0\njob = 8\nwatch = [\"a\"]\n[inbox]\nnotify = \"yes\"\n";
        let lines: Vec<usize> = problems(text).iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [2, 3, 6]);
        let checked = check("config.toml", text.as_bytes());
        assert_eq!(checked.entries.len(), 1);
    }

    #[test]
    fn a_wrong_value_names_what_the_key_takes() {
        has_one_problem("run.jobs = 0", 1, "1 or more");
        has_one_problem("\nrun.jobs = \"8\"", 2, "an integer");
        has_one_problem("refresh.notice_at = -1", 1, "a number of tokens");
        has_one_problem("run.command_timeout = \"soon\"", 1, "a duration");
        has_one_problem("run.variables = [\"A=B\"]", 1, "names of variables");
        has_one_problem("agents.default = \"../x\"", 1, "the id of an agent");
        has_one_problem("places.default = \"\"", 1, "the name of a desktop");
        has_one_problem("general.home = \"here\"", 1, "a folder");
        has_one_problem("inbox.prefix = \"b\"", 1, "ctrl or alt");
        has_one_problem("ranks.worker.quiet = 1", 1, "true, false");
        has_one_problem(
            "scripts.checks.\"a/b\" = \"loud\"",
            1,
            "error, warning, off",
        );
        has_one_problem("run = 5", 1, "a table");
        has_one_problem("agents.default.name = \"claude\"", 1, "a string");
    }

    // VERIFIES agents:command-comes-only-from-the-list
    #[test]
    fn each_mistake_of_an_agent_has_its_line() {
        let list = |rest: &str| format!("[[agents.list]]\nid = \"a\"\ncommand = [\"a\"]\n{rest}");
        for (rest, line, words) in [
            ("comand = 1", 4, "`comand`"),
            ("profile = \"../x\"", 4, "`profile`"),
            ("args = \"--fast\"", 4, "`args`"),
            ("args = [\"--fast\", 1]", 4, "`args`"),
            ("args = [\"a\\u0000\"]", 4, "`args`"),
            (
                "[[agents.list]]\nid = \"a\"\ncommand = [\"b\"]",
                5,
                "two entries",
            ),
            ("[[agents.list]]\ncommand = [\"b\"]", 4, "an `id`"),
            (
                "[[agents.list]]\ncommand = [\"b\"]\nid = \"B\"",
                6,
                "an `id`",
            ),
            ("[[agents.list]]\nid = \"b\"", 4, "a `command`"),
            (
                "[[agents.list]]\nid = \"b\"\ncommand = []",
                6,
                "a `command`",
            ),
            (
                "[[agents.list]]\nid = \"b\"\ncommand = \"b\"",
                6,
                "a `command`",
            ),
            (
                "[[agents.list]]\nid = \"b\"\ncommand = [\"./b\"]",
                6,
                "a `command`",
            ),
            (
                "[[agents.list]]\nid = \"b\"\ncommand = [\"b\", 1]",
                6,
                "a `command`",
            ),
        ] {
            has_one_problem(&list(rest), line, words);
        }
        has_one_problem("agents.list = \"claude\"", 1, "a list of tables");
        has_one_problem("agents.list = [\"claude\"]", 1, "a list of tables");
        has_one_problem("\nagents.list = []", 2, "no entry");
        // One entry with several mistakes names each one.
        let text = "[[agents.list]]\nid = \"A\"\ncomand = [\"a\"]\n";
        let lines: Vec<usize> = problems(text).iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [1, 2, 3]);
    }

    // VERIFIES config:shown-value-is-the-used-value
    #[test]
    fn the_list_of_agents_is_one_value() {
        let text = "[agents]\ndefault = \"b\"\n\n[[agents.list]]\nid = \"a\"\ncommand = [\"a\"]\n\n\
                    [[agents.list]]\ncommand = [\"cage\", \"\", \"b\"]\nid = \"b\"\nprofile = \"a\"\n\
                    args = [\"--fast\", \"\"]\n";
        let checked = check("config.toml", text.as_bytes());
        assert_eq!(checked.problems, []);
        let own = &checked.entries[&LIST.map(str::to_owned)[..]];
        assert_eq!(own.line, Some(4));
        let expected = serde_json::json!([
            {"id": "a", "command": ["a"]},
            {"id": "b", "command": ["cage", "", "b"], "profile": "a", "args": ["--fast", ""]},
        ]);
        assert_eq!(own.value, Some(expected));
        let lines: Vec<usize> = checked.agents.into_values().collect();
        assert_eq!(lines, [5, 10]);
        let text = "[agents]\nlist = [\n  { id = \"a\", command = [\"a\"] },\n]\n";
        let checked = check("config.toml", text.as_bytes());
        assert_eq!(checked.entries[&LIST.map(str::to_owned)[..]].line, Some(3));
    }

    #[test]
    fn an_unknown_key_names_the_known_ones() {
        has_one_problem("[run]\njob = 8", 2, "jobs");
        has_one_problem("[ranks.captian]\nagent = \"pi\"", 1, "captain");
        has_one_problem("ranks.worker.edits = true", 1, "ranks.worker.edits");
        has_one_problem("inbox.keys.fly = \"f\"", 1, "edit");
        has_one_problem("projects.shop.agent = \"pi\"", 1, "`/`, `~/`, or `*`");
        has_one_problem("projects.\"~/shop\".run.jobs = 1", 1, "watch");
    }

    #[test]
    fn a_text_that_cannot_be_read_names_its_line() {
        has_one_problem("\n[run]\njobs = = 8", 3, "no TOML");
        has_one_problem("[run]\njobs = 1\njobs = 2", 3, "no TOML");
        has_one_problem("run.jobs = 99999999999999999999", 1, "no TOML");
        let checked = check("config.toml", b"[run]\n# \xff\n");
        assert_eq!(checked.problems[0].line, Some(2));
    }

    #[test]
    fn a_secret_is_hidden_and_a_mistake() {
        let token = ["ghp", "_", "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo"].concat();
        let pair = ["--api-key", "0123456789"];
        let entry = "[[agents.list]]\nid = \"a\"\ncommand = [\"a\"]\n";
        for (text, line) in [
            (format!("{entry}args = [\"--model={token}\"]"), 4),
            (format!("{entry}args = {pair:?}"), 4),
            (format!("agents.default = \"{token}\""), 1),
            (
                format!("[[agents.list]]\nid = \"a\"\ncommand = [\"a\", \"{token}\"]"),
                3,
            ),
            (format!("run.jobs = \"{token}\""), 1),
        ] {
            let checked = check("config.toml", text.as_bytes());
            assert_eq!(checked.problems.len(), 1, "{text}");
            assert_eq!(checked.problems[0].line, Some(line));
            assert!(checked.entries.values().all(|entry| entry.value.is_none()));
            let shown = format!("{:?}", checked.problems);
            assert!(
                !shown.contains(&token) && !shown.contains(pair[1]),
                "{shown}"
            );
        }
    }

    #[test]
    fn two_actions_of_a_view_share_no_key() {
        has_one_problem("inbox.keys.edit = \"a\"", 1, "inbox.keys.edit");
        has_one_problem(
            "[inbox.keys]\nedit = \"z\"\nanswer = \"z\"",
            3,
            "inbox.keys.answer",
        );
        has_one_problem("inbox.keys.stop = \"ctrl-b\"", 1, "inbox.keys.stop");
        assert_eq!(problems("[inbox.keys]\nedit = \"a\"\nanswer = \"e\""), []);
        assert_eq!(
            problems("inbox.prefix = \"alt-b\"\ninbox.keys.stop = \"ctrl-b\""),
            []
        );
    }

    proptest! {
        #[test]
        fn no_text_stops_the_check(text in "\\PC*|([a-z.]{1,9} = [a-z0-9\"\\[\\]]{0,9}\n){0,5}") {
            let checked = check("config.toml", text.as_bytes());
            let lines = text.split('\n').count();
            for problem in checked.problems {
                prop_assert!((1..=lines).contains(&problem.line.unwrap()));
            }
        }
    }
}
