//! The levels of the configuration, and the value that each one gives.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::slice::from_ref;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::check::{Checked, Entries, Entry, LIST, check};
use super::key::Key;
use super::options::{Part, Setting, settings};
use super::problem::{Problem, place};
use super::rules::Rules;
use super::types::Config;
use crate::adapters::files;
use crate::adapters::folders::Folders;
use crate::adapters::project::{checkout_of, root_of_checkout};
use crate::domain::enabled::Enabled;
use crate::domain::path_pattern::{ProjectPath, fits_the_project};
use crate::domain::rank::Rank;
use crate::domain::rule::Rule;
use crate::domain::text::visible;

/// Whose values the caller wants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    /// The values without those of a project.
    General,
    /// The project that holds this folder, where one does.
    Folder(String),
    /// The project that holds this folder, which must be one.
    Project(String),
    /// The project with this root, which nobody looks for again.
    Root(String),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoProject {
    #[error("`{}` is in no git repository", visible(.0))]
    NoRepository(String),
    #[error("`{}` belongs to a repository with no main checkout there", visible(.0))]
    NoCheckout(String),
    #[error("`{}` cannot be read: {}", visible(.0), .1)]
    Unreadable(String, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Project,
    User,
    Default,
}

impl Level {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::User => "user",
            Self::Default => "default",
        }
    }
}

/// The value of a key at one level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub key: String,
    /// `None` for a hidden value, and for one that is not set.
    pub value: Option<Value>,
    pub secret: bool,
    pub level: Level,
    pub origin: Option<String>,
    pub line: Option<usize>,
}

impl Reading {
    /// The place of the value, or `-` for a default.
    pub fn place(&self) -> String {
        let place = |origin: &String| place(origin, self.line);
        self.origin.as_ref().map_or_else(|| "-".to_owned(), place)
    }
}

/// The configuration in one context.
pub struct Configuration {
    pub project: Option<String>,
    pub problems: Vec<Problem>,
    origin: String,
    /// The levels, from the highest to the lowest.
    levels: Vec<(Level, Entries)>,
    rules: Rules,
    /// Whether nobody can read the file of the user.
    pub is_closed: bool,
    /// The path and the mistake of each key or table whose value nobody can take.
    mistakes: Vec<(Vec<String>, String)>,
    /// The agents that the sections of the projects name, with the first key and
    /// its line.
    agents_of_projects: BTreeMap<String, (Key, Option<usize>)>,
    /// The line of each id in `agents.list`.
    lines_of_agents: BTreeMap<String, usize>,
    /// Whether a mistake hides which agents the user enabled.
    hides_the_agents: bool,
}

impl Configuration {
    /// Read the files now, so that each change counts for the next action.
    pub fn load(folders: &Folders, context: &Context) -> Result<Self, NoProject> {
        let project = find_project(context)?;
        let origin = folders.config_file().display().to_string();
        let checked = match files::read(&folders.config_file(), files::BY_HAND) {
            Ok(text) => check(&origin, &text.unwrap_or_default()),
            Err(error) => {
                let message = format!("the file cannot be read: {error}");
                let fix = "put a file there that this user can read";
                Checked {
                    problems: vec![Problem::of_everything(&origin, None, message, fix)],
                    is_closed: true,
                    ..Checked::default()
                }
            }
        };
        let (of_projects, of_the_user): (Entries, Entries) = checked
            .entries
            .into_iter()
            .partition(|(path, _)| path[0] == "projects");
        let is_agent = |path: &[String]| path.last().is_some_and(|name| name == "agent");
        let agents = of_projects.iter().filter(|(path, _)| is_agent(path));
        let mut agents_of_projects = BTreeMap::new();
        for (path, entry) in agents {
            if let Some(id) = entry.value.as_ref().and_then(Value::as_str) {
                let place = agents_of_projects.entry(id.to_owned());
                place.or_insert_with(|| (Key(path.clone()), entry.line));
            }
        }
        let mut levels = Vec::new();
        if let Some(project) = &project {
            let entries = section(&checked.projects, folders, project)
                .map_or_else(Entries::new, |name| values_of_section(of_projects, name));
            levels.push((Level::Project, entries));
        }
        levels.push((Level::User, of_the_user));
        levels.push((Level::Default, defaults(folders)));
        let mut rules = Rules::load(folders, project.as_deref());
        let mut problems = checked.problems;
        problems.append(&mut rules.problems);
        let mut configuration = Self {
            project,
            problems,
            origin,
            levels,
            rules,
            is_closed: checked.is_closed,
            mistakes: checked.mistakes,
            agents_of_projects,
            lines_of_agents: checked.agents,
            hides_the_agents: checked.hides_the_agents,
        };
        if let Some(first) = configuration.agents().into_iter().flatten().next() {
            configuration.set_default(&["agents", "default"], first.id);
        }
        Ok(configuration)
    }

    /// Each agent that the user enabled, or `None` where a mistake hides them.
    pub fn agents(&self) -> Option<Vec<Enabled>> {
        if self.hides_the_agents {
            return None;
        }
        serde_json::from_value(self.value(&Key::of(&LIST)).value?).ok()
    }

    /// The file and the line of an entry of `agents.list`.
    pub fn place_of_the_agent(&self, id: &str) -> (&str, Option<usize>) {
        (&self.origin, self.lines_of_agents.get(id).copied())
    }

    /// Each agent that a key names, the ones of every project included.
    pub fn named_agents(&self) -> BTreeSet<String> {
        let mut names = self.agents_of_the_user();
        names.extend(self.agents_of_projects.keys().cloned());
        names
    }

    /// Each agent that a key names in a file of the user, the entries of `agents.list`
    /// included.
    pub fn agents_of_the_file(&self) -> BTreeSet<String> {
        let ranks = Rank::ALL.map(|rank| Key::of(&["ranks", rank.name(), "agent"]));
        let keys = std::iter::once(Key::of(&["agents", "default"])).chain(ranks);
        let own = keys.map(|key| self.value(&key));
        let own = own.filter(|reading| reading.level != Level::Default);
        let own = own.filter_map(|reading| Some(reading.value?.as_str()?.to_owned()));
        let is_of_the_user = self.value(&Key::of(&LIST)).level != Level::Default;
        let entries = self.agents().filter(|_| is_of_the_user).into_iter();
        let entries = entries.flatten().map(|entry| entry.id);
        let of_projects = self.agents_of_projects.keys().cloned();
        own.chain(entries).chain(of_projects).collect()
    }

    /// Each agent that a key outside the sections of the projects names.
    fn agents_of_the_user(&self) -> BTreeSet<String> {
        let mut names = BTreeSet::from_iter(self.text(&["agents", "default"]));
        let of_ranks = Rank::ALL.map(|rank| self.text(&["ranks", rank.name(), "agent"]));
        names.extend(of_ranks.into_iter().flatten());
        names
    }

    /// The key and the line of an agent that only the section of a project names.
    pub fn only_in_a_project(&self, id: &str) -> Option<String> {
        if self.agents_of_the_user().contains(id) {
            return None;
        }
        let (key, line) = self.agents_of_projects.get(id)?;
        let line = line.map_or_else(String::new, |line| format!(":{line}"));
        Some(format!("`{key}` in {}{line}", self.origin))
    }

    /// The rules that a session of this rank gets.
    pub fn rules(&self, rank: Rank) -> Vec<Rule> {
        self.rules.of(rank)
    }

    /// The value in use of each key, in the order of the settings.
    pub fn values(&self) -> Vec<Reading> {
        let own = settings()
            .iter()
            .filter(|setting| !setting.is_of_a_project());
        own.flat_map(|setting| self.keys(setting))
            .map(|key| self.value(&key))
            .collect()
    }

    /// The value in use.
    pub fn value(&self, key: &Key) -> Reading {
        self.every_value(key).swap_remove(0)
    }

    /// The value of each level that gives one, with the one in use first. A key
    /// with no value has one reading that says so.
    pub fn every_value(&self, key: &Key) -> Vec<Reading> {
        let places = places_of(key);
        let mut readings: Vec<Reading> = self
            .levels
            .iter()
            .flat_map(|(level, entries)| {
                let found = places.iter().filter_map(|path| entries.get(path));
                found.map(|entry| self.reading(key, *level, entry))
            })
            .collect();
        if readings.is_empty() {
            let nothing = Reading {
                key: key.to_string(),
                value: None,
                secret: false,
                level: Level::Default,
                origin: None,
                line: None,
            };
            readings.push(nothing);
        }
        readings
    }

    /// The key that gives the value in use. A key with no value of its own can take
    /// the one of another key.
    pub fn source(&self, key: &Key) -> Key {
        let places = places_of(key);
        let mut levels = self.levels.iter();
        let own = levels.find_map(|(_, entries)| {
            let mut places = places.iter();
            places.find(|path| entries.contains_key(*path))
        });
        own.map_or_else(|| key.clone(), |path| Key(path.clone()))
    }

    /// The value in use as a text, where it is one.
    pub fn text(&self, path: &[&str]) -> Option<String> {
        match self.value(&Key::of(path)).value {
            Some(Value::String(text)) => Some(text),
            _ => None,
        }
    }

    /// The mistake that hides what the user set for a key.
    pub fn mistake_of(&self, path: &[&str]) -> Option<String> {
        if self.is_closed {
            return self.problems.first().map(Problem::text);
        }
        let mut mistakes = self.mistakes.iter();
        let own = mistakes.find(|(place, _)| {
            place.len() <= path.len() && place.iter().zip(path).all(|(one, other)| one == other)
        });
        own.map(|(_, mistake)| mistake.clone())
    }

    /// Whether a switch is on.
    pub fn is_on(&self, path: &[&str]) -> bool {
        self.value(&Key::of(path)).value == Some(Value::Bool(true))
    }

    /// The texts of a list.
    pub fn texts(&self, path: &[&str]) -> Vec<String> {
        let value = self.value(&Key::of(path)).value.unwrap_or_default();
        let all = value.as_array().into_iter().flatten();
        all.filter_map(Value::as_str).map(str::to_owned).collect()
    }

    /// The names in use below a table, such as the paths of `places.projects`.
    fn names_below(&self, table: &[&str]) -> Vec<String> {
        let paths = self.levels.iter().flat_map(|(_, entries)| entries.keys());
        let below = paths.filter_map(|path| {
            let (name, above) = path.split_last()?;
            (above == table).then_some(name)
        });
        let names: BTreeSet<&String> = below.collect();
        names.into_iter().cloned().collect()
    }

    /// The key in a table whose path fits a project. Of two that fit, the longer
    /// path counts.
    pub fn key_for_the_project(
        &self,
        folders: &Folders,
        table: &[&str],
        project: &Path,
    ) -> Option<Key> {
        let names = self.names_below(table);
        let name = section(&names, folders, &project.display().to_string())?;
        Some(Key::of(&[table, &[name.as_str()]].concat()))
    }

    /// Give a key the default that only the host knows.
    pub fn set_default(&mut self, path: &[&str], value: String) {
        if let Some((_, entries)) = self.levels.last_mut() {
            let entry = Entry {
                value: Some(Value::String(value)),
                line: None,
            };
            entries.insert(Key::of(path).0, entry);
        }
    }

    fn reading(&self, key: &Key, level: Level, entry: &Entry) -> Reading {
        Reading {
            key: key.to_string(),
            value: entry.value.clone(),
            secret: entry.value.is_none(),
            level,
            origin: (level != Level::Default).then(|| self.origin.clone()),
            line: entry.line,
        }
    }

    /// The keys of a setting: one, or one for each name that the program or the
    /// file knows.
    fn keys(&self, setting: &Setting) -> Vec<Key> {
        let mut paths: Vec<Vec<String>> = vec![Vec::new()];
        for part in &setting.path {
            let names: Vec<String> = match part {
                Part::Name(name) => vec![(*name).to_owned()],
                Part::Varies(word) => word.names().map_or_else(
                    || self.names_in_use(setting, paths[0].len()),
                    |names| names.into_iter().map(str::to_owned).collect(),
                ),
            };
            let with = |path: &Vec<String>| {
                let longer = names
                    .iter()
                    .map(|name| [&path[..], from_ref(name)].concat());
                longer.collect::<Vec<_>>()
            };
            paths = paths.iter().flat_map(with).collect();
            if paths.is_empty() {
                break;
            }
        }
        paths.into_iter().map(Key).collect()
    }

    fn names_in_use(&self, setting: &Setting, place: usize) -> Vec<String> {
        let paths = self.levels.iter().flat_map(|(_, entries)| entries.keys());
        let names: BTreeSet<&String> = paths
            .filter(|path| setting.takes(path))
            .map(|path| &path[place])
            .collect();
        names.into_iter().cloned().collect()
    }
}

/// The paths where the value of a key can stand, the first one first.
fn places_of(key: &Key) -> Vec<Vec<String>> {
    let fallback = key.setting().and_then(Setting::fallback);
    std::iter::once(key.0.clone()).chain(fallback).collect()
}

fn find_project(context: &Context) -> Result<Option<String>, NoProject> {
    let (folder, must_be_one) = match context {
        Context::General => return Ok(None),
        Context::Folder(folder) => (folder, false),
        Context::Project(folder) => (folder, true),
        Context::Root(root) => return Ok(Some(root.clone())),
    };
    match checkout_of(Path::new(folder)) {
        Ok(Some(checkout)) => match checkout.root(&[]) {
            None if must_be_one => Err(NoProject::NoCheckout(folder.clone())),
            root => Ok(root.map(|root| root.display().to_string())),
        },
        Ok(None) if must_be_one => Err(NoProject::NoRepository(folder.clone())),
        Ok(None) => Ok(None),
        Err(error) => Err(NoProject::Unreadable(folder.clone(), error.to_string())),
    }
}

/// The section that counts for the project: the one that names it exactly, else the one
/// with the longest path, and of two with the same length the first one.
fn section<'a>(names: &'a [String], folders: &Folders, project: &str) -> Option<&'a String> {
    let fitting = names.iter().filter_map(|name| {
        let forms = forms_of(folders, &ProjectPath::parse(name).ok()?);
        let is_exact = !forms[0].contains('*');
        let length = forms[0].chars().count();
        forms
            .iter()
            .any(|form| fits_the_project(form, project))
            .then_some((is_exact, length, Reverse(name)))
    });
    fitting.max().map(|(_, _, Reverse(name))| name)
}

/// The path of a pattern as it is written, and without links.
pub(super) fn forms_of(folders: &Folders, pattern: &ProjectPath) -> [String; 2] {
    let path = pattern.expand(&folders.home.display().to_string());
    let real = real_path(&path);
    [path, real]
}

/// The project that a path names, where it holds no star and the project exists.
pub(super) fn project_at(folders: &Folders, path: &ProjectPath) -> Option<String> {
    let path = path.expand(&folders.home.display().to_string());
    if path.contains('*') {
        return None;
    }
    let real = Path::new(&path).canonicalize().ok()?;
    // A folder in the project names nothing, and neither does another worktree.
    let root = root_of_checkout(&real).ok()??;
    (root == real).then(|| root.display().to_string())
}

/// The values of one section, with the names that the general part gives them.
fn values_of_section(of_projects: Entries, name: &str) -> Entries {
    let own = of_projects.into_iter().filter(|(path, _)| path[1] == name);
    own.map(|(path, entry)| {
        let path = match &path[2..] {
            [key] => vec![key_of_the_general_part(key), "default".to_owned()],
            rest => rest.to_vec(),
        };
        (path, entry)
    })
    .collect()
}

fn key_of_the_general_part(key: &str) -> String {
    match key {
        "agent" => "agents".to_owned(),
        key => key.to_owned(),
    }
}

/// The path without links. The part of a pattern after its first `*` stays as it is.
fn real_path(path: &str) -> String {
    let fixed = path.find('*').map_or(path, |star| {
        path[..star].rfind('/').map_or("", |end| &path[..end])
    });
    let Ok(real) = Path::new(fixed).canonicalize() else {
        return path.to_owned();
    };
    let real = real.display().to_string();
    format!("{}{}", real.trim_end_matches('/'), &path[fixed.len()..])
}

fn defaults(folders: &Folders) -> Entries {
    let mut entries = Entries::new();
    let all = serde_json::to_value(Config::default()).unwrap_or_default();
    flatten(&[], all, &mut entries);
    let home = Value::String(folders.general_home().display().to_string());
    let path = ["general", "home"].map(str::to_owned).to_vec();
    let entry = Entry {
        value: Some(home),
        line: None,
    };
    entries.insert(path, entry);
    entries
}

fn flatten(above: &[String], value: Value, entries: &mut Entries) {
    if let Value::Object(table) = value {
        for (name, value) in table {
            flatten(&[above, &[name]].concat(), value, entries);
        }
    } else {
        let entry = Entry {
            value: Some(value),
            line: None,
        };
        entries.insert(above.to_vec(), entry);
    }
}
