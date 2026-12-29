//! The rules of the program, and the rule files of the user, which change them.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use toml::Spanned;
use toml::de::DeValue;

use super::check::{holds_a_secret, line_at, read};
use super::key::{most_similar, nearest};
use super::levels::{forms_of, project_at};
use super::problem::{Problem, place};
use crate::adapters::files;
use crate::adapters::folders::Folders;
use crate::domain::path_pattern::{ProjectPath, fits_the_project};
use crate::domain::rank::Rank;
use crate::domain::rule::{Change, Rule, SHIPPED, with_changes};

const FIELDS: [&str; 4] = ["text", "ranks", "projects", "off"];

macro_rules! shipped {
    ($($name:literal,)*) => {
        [$(($name, include_str!(concat!("../../assets/rules/", $name, ".toml"))),)*]
    };
}

/// The name and the file of each shipped rule, in the order for a session.
const FILES: [(&str, &str); 63] = shipped![
    "rank-is-in-the-first-message",
    "user-order-is-final",
    "name-stays",
    "push-back-before-the-decision",
    "orders-from-the-superior",
    "orders-to-direct-subordinates",
    "talk-to-the-one-who-needs-it",
    "message-shows-its-author",
    "work-within-the-scope",
    "project-rules-bind",
    "rule-of-the-user-is-recorded",
    "framework-stays-outside-the-project",
    "scratch-for-temporary-files",
    "ask-the-user-by-command",
    "answer-is-for-you",
    "hearsay-is-no-answer",
    "script-only-for-the-user",
    "check-before-a-script",
    "no-secret-in-text",
    "push-goes-to-the-user",
    "merge-needs-a-yes",
    "history-stays",
    "clean-up-after-a-merge",
    "reboot-work-in-a-handoff",
    "context-stays-short",
    "refresh-at-a-clean-point",
    "handoff-carries-everything",
    "final-report-carries-everything",
    "report-what-is-true",
    "reuse-before-you-open",
    "read-the-load-before-an-order",
    "pass-the-order-on",
    "ask-before-you-take-over",
    "brief-stands-alone",
    "check-before-you-accept",
    "one-result-per-order",
    "retire-when-the-work-ends",
    "run-in-parallel",
    "general-leads-all-projects",
    "captain-for-a-project",
    "colonel-for-a-batch",
    "aide-for-a-discussion",
    "colonel-leads-one-scope",
    "colonel-gives-captains-back",
    "one-track-per-unit-of-work",
    "merge-in-order",
    "captain-coordinates",
    "work-lives-in-the-task-file",
    "sort-work-by-domain",
    "align-with-the-other-captain",
    "lieutenant-for-each-domain",
    "aide-of-a-captain",
    "lieutenant-coordinates",
    "lieutenant-keeps-its-task-file",
    "lieutenant-opens-only-workers",
    "aide-holds-one-matter",
    "aide-reads-what-it-needs",
    "aide-relays-words",
    "aide-reports-one-result",
    "worker-does-one-order",
    "worker-reports-a-block",
    "worker-keeps-its-worktree",
    "worker-commits-its-work",
];

static ALL_SHIPPED: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    // A test reads each file, so none of them holds a mistake.
    let tables = FILES.iter().flat_map(|(_, text)| {
        let mut problems = Vec::new();
        tables(SHIPPED, text.as_bytes(), &mut problems)
    });
    with_changes(Vec::new(), tables.map(|table| table.change))
});

/// The rules of each rank in one project.
#[derive(Debug, Default)]
pub struct Rules {
    rules: Vec<Rule>,
    pub problems: Vec<Problem>,
}

/// One table of a rule file.
#[derive(Debug)]
struct Table {
    change: Change,
    line: usize,
    /// The paths of the projects, or `None` for each project.
    projects: Option<Vec<ProjectPath>>,
}

impl Rules {
    /// Read the files now, so that each change counts for the next action. A table
    /// with a mistake changes nothing.
    pub fn load(folders: &Folders, project: Option<&str>) -> Self {
        let (all, mut problems) = right_tables(folders);
        let pairs = conflicts(folders, project, &all);
        problems.extend(
            pairs
                .iter()
                .map(|(earlier, later)| all[*later].against(&all[*earlier])),
        );
        let wrong: BTreeSet<usize> = pairs.into_iter().flat_map(<[usize; 2]>::from).collect();
        let own = all.into_iter().enumerate().filter(|(number, table)| {
            !wrong.contains(number) && table.changes_this(folders, project)
        });
        let changes = own.map(|(_, table)| table.change);
        Self {
            rules: with_changes(ALL_SHIPPED.clone(), changes),
            problems,
        }
    }

    /// The rules of one rank, in their order.
    pub fn of(&self, rank: Rank) -> Vec<Rule> {
        let own = self.rules.iter().filter(|rule| rule.ranks.contains(&rank));
        own.cloned().collect()
    }
}

/// Each conflict in a project that exists and that a path of a rule file names without
/// a star. No search of the disk finds the other projects.
pub fn conflicts_in_named_projects(folders: &Folders) -> Vec<Problem> {
    let (all, _) = right_tables(folders);
    let paths = all.iter().filter_map(|table| table.projects.as_ref());
    let named = paths.flatten().filter_map(|path| project_at(folders, path));
    let projects: BTreeSet<String> = named.collect();
    let of_one = |project: &String| conflicts(folders, Some(project), &all);
    let pairs: BTreeSet<(usize, usize)> = projects.iter().flat_map(of_one).collect();
    let pairs = pairs.into_iter();
    pairs
        .map(|(earlier, later)| all[later].against(&all[earlier]))
        .collect()
}

/// The tables of every file that have no mistake of their own, and each mistake.
fn right_tables(folders: &Folders) -> (Vec<Table>, Vec<Problem>) {
    let mut problems = Vec::new();
    let mut all = Vec::new();
    for file in files_of_the_user(folders, &mut problems) {
        let origin = file.display().to_string();
        match files::read(&file, files::BY_HAND) {
            Ok(text) => all.extend(tables(&origin, &text.unwrap_or_default(), &mut problems)),
            Err(error) => problems.push(unreadable(&origin, &error)),
        }
    }
    let mut known: Vec<String> = FILES.iter().map(|(name, _)| (*name).to_owned()).collect();
    let is_new = |table: &&Table| table.change.text.is_some();
    known.extend(
        all.iter()
            .filter(is_new)
            .map(|table| table.change.name.clone()),
    );
    all.retain(|table| {
        let problem = table.names_no_rule(&known);
        let is_right = problem.is_none();
        problems.extend(problem);
        is_right
    });
    (all, problems)
}

/// The rule files in the order of their names. A missing folder holds none.
fn files_of_the_user(folders: &Folders, problems: &mut Vec<Problem>) -> Vec<PathBuf> {
    let folder = folders.config.join("rules");
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !folder.is_symlink() => {
            return Vec::new();
        }
        Err(error) => {
            let message = format!("the folder cannot be read: {error}");
            let fix = "give this user a folder with the rule files";
            let origin = folder.display().to_string();
            problems.push(Problem::of_everything(&origin, None, message, fix));
            return Vec::new();
        }
    };
    let is_a_rule_file = |path: &PathBuf| {
        let name = path.file_name().map(OsStr::as_encoded_bytes);
        // An editor keeps its own files under a name with a dot.
        name.is_some_and(|name| name.ends_with(b".toml") && !name.starts_with(b"."))
    };
    let paths = entries.flatten().map(|entry| entry.path());
    let mut files: Vec<PathBuf> = paths.filter(is_a_rule_file).collect();
    files.sort();
    files
}

fn unreadable(origin: &str, error: &std::io::Error) -> Problem {
    let message = format!("the file cannot be read: {error}");
    let fix = "put a file there that this user can read";
    Problem::of_everything(origin, None, message, fix)
}

/// The tables of a file that have no mistake of their own.
fn tables(origin: &str, bytes: &[u8], problems: &mut Vec<Problem>) -> Vec<Table> {
    let (document, values) = match read(origin, bytes) {
        Ok(both) => both,
        Err(problem) => {
            problems.push(problem);
            return Vec::new();
        }
    };
    let mut found = Vec::new();
    for (name, spot) in document.get_ref() {
        let line = line_at(bytes, name.span().start);
        let name = name.get_ref().as_ref();
        let mut form = Form {
            origin,
            bytes,
            rule: name,
            problems: Vec::new(),
        };
        let table = form.table(line, spot, values.get(name));
        if form.problems.is_empty() {
            found.extend(table);
        }
        problems.append(&mut form.problems);
    }
    // The parser gives the tables in the order of their names.
    found.sort_by_key(|table| table.line);
    found
}

/// The check of one table.
struct Form<'a> {
    origin: &'a str,
    bytes: &'a [u8],
    rule: &'a str,
    problems: Vec<Problem>,
}

impl Form<'_> {
    fn table(
        &mut self,
        line: usize,
        spot: &Spanned<DeValue<'_>>,
        values: Option<&toml::Value>,
    ) -> Option<Table> {
        let rule = self.rule;
        let fields = spot.get_ref().as_table();
        let (Some(fields), Some(values)) = (fields, values.and_then(toml::Value::as_table)) else {
            self.add(
                line,
                format!(
                    "`{rule}` takes a table with the fields {}",
                    FIELDS.join(", ")
                ),
                &format!("write `[{rule}]`, with its fields below it"),
            );
            return None;
        };
        let mut table = Table {
            change: Change {
                name: rule.to_owned(),
                source: self.origin.to_owned(),
                text: None,
                ranks: None,
                is_off: false,
            },
            line,
            projects: None,
        };
        for (name, _) in fields {
            let line = line_at(self.bytes, name.span().start);
            let name = name.get_ref().as_ref();
            if let Some(value) = values.get(name) {
                self.field(&mut table, line, name, value);
            }
        }
        Some(table)
    }

    fn field(&mut self, table: &mut Table, line: usize, name: &str, value: &toml::Value) {
        if holds_a_secret(value) {
            self.wrong(line, name, "holds a secret, and a rule takes none");
            return;
        }
        let change = &mut table.change;
        let is_right = match name {
            "text" => {
                let is_text = |text: &&str| !text.trim().is_empty() && !text.contains('\0');
                change.text = value.as_str().filter(is_text).map(str::to_owned);
                change.text.is_some()
            }
            "ranks" => {
                change.ranks = list(value, Rank::parse);
                change.ranks.is_some()
            }
            "projects" => {
                table.projects = list(value, |path| ProjectPath::parse(path).ok());
                table.projects.is_some()
            }
            "off" => {
                change.is_off = value.as_bool() == Some(true);
                value.is_bool()
            }
            _ => {
                self.unknown(line, name);
                return;
            }
        };
        if !is_right {
            self.wrong(line, name, &format!("takes {}", accepted(name)));
        }
    }

    fn unknown(&mut self, line: usize, name: &str) {
        let known = FIELDS.map(str::to_owned);
        let fix = nearest(&known, name).map_or_else(
            || format!("remove `{name}`"),
            |near| format!("rename `{name}` to `{near}`"),
        );
        let known = known.join(", ");
        let rule = self.rule;
        let message =
            format!("`{name}` of `{rule}` is an unknown field. The known ones there: {known}");
        self.add(line, message, &fix);
    }

    fn wrong(&mut self, line: usize, name: &str, why: &str) {
        let field = format!("`{name}` of `{}`", self.rule);
        self.add(line, format!("{field} {why}"), &format!("correct {field}"));
    }

    fn add(&mut self, line: usize, message: String, fix: &str) {
        let problem = Problem::of_everything(self.origin, Some(line), message, fix);
        self.problems.push(problem);
    }
}

/// What a field of a rule takes.
fn accepted(field: &str) -> String {
    match field {
        "text" => "a text that is not empty".to_owned(),
        "ranks" => format!(
            "a list with one or more of {}",
            Rank::ALL.map(Rank::name).join(", ")
        ),
        "projects" => {
            "a list of paths, and each one starts with `/`, `~/`, or `*`, such as `~/Projects/shop`"
                .to_owned()
        }
        _ => "one of true, false".to_owned(),
    }
}

/// A list with at least one value, where each one is right.
fn list<T>(value: &toml::Value, parse: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    let all = value.as_array()?.iter();
    let all: Option<Vec<T>> = all.map(|one| parse(one.as_str()?)).collect();
    all.filter(|all| !all.is_empty())
}

impl Table {
    /// Whether the table holds for this project, or for each one where the context names
    /// none.
    fn changes_this(&self, folders: &Folders, project: Option<&str>) -> bool {
        let Some(paths) = &self.projects else {
            return true;
        };
        // A path counts as it is written and without links.
        let mut forms = paths.iter().flat_map(|path| forms_of(folders, path));
        project.is_some_and(|project| forms.any(|path| fits_the_project(&path, project)))
    }

    /// The mistake of a table that changes a rule for the same project as an earlier one.
    fn against(&self, earlier: &Self) -> Problem {
        let name = &self.change.name;
        let other = place(&earlier.change.source, Some(earlier.line));
        let message = format!("`{other}` changes the rule `{name}` for the same project");
        let fix = format!("remove `{name}`, or give both tables other `projects`");
        Problem::of_everything(&self.change.source, Some(self.line), message, &fix)
    }

    /// The mistake of a table that changes a rule which does not exist.
    fn names_no_rule(&self, known: &[String]) -> Option<Problem> {
        let name = &self.change.name;
        // Only a text makes a new rule, and a text in another table is no part of it.
        if self.change.text.is_some() || FILES.iter().any(|(own, _)| own == name) {
            return None;
        }
        let others: Vec<String> = known.iter().filter(|one| *one != name).cloned().collect();
        let near = most_similar(&others, name).unwrap_or_default();
        let message = format!(
            "`{name}` is no shipped rule, and a new rule needs a `text`. The most similar rule is \
             `{near}`"
        );
        let fix = format!("rename `{name}` to `{near}`, or give it a `text`");
        let source = &self.change.source;
        Some(Problem::of_everything(
            source,
            Some(self.line),
            message,
            &fix,
        ))
    }
}

/// The tables that change one rule for this project, or for each project where the
/// context names none. Each later one stands with the first one before it.
fn conflicts(folders: &Folders, project: Option<&str>, all: &[Table]) -> Vec<(usize, usize)> {
    let mut first = BTreeMap::new();
    let mut found = Vec::new();
    for (number, table) in all.iter().enumerate() {
        if table.changes_this(folders, project) {
            let earlier = *first.entry(&table.change.name).or_insert(number);
            if earlier != number {
                found.push((earlier, number));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::TempDir;

    use super::*;

    /// A home with these rule files.
    fn home(files: &[(&str, &str)]) -> (TempDir, Folders) {
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join("config");
        fs::create_dir_all(config.join("rules")).unwrap();
        for (name, text) in files {
            fs::write(config.join("rules").join(name), text).unwrap();
        }
        let folders = Folders {
            home: home.path().to_owned(),
            state: home.path().join("state"),
            data: home.path().join("data"),
            config,
        };
        (home, folders)
    }

    /// The name of the file, the line, and the message of each mistake.
    fn problems(files: &[(&str, &str)]) -> Vec<(String, usize, String)> {
        let (_home, folders) = home(files);
        let problems = Rules::load(&folders, None).problems;
        for problem in &problems {
            assert!(problem.stops_everything(), "{problem:?}");
        }
        let name = |origin: &str| {
            let name = Path::new(origin).file_name().unwrap();
            name.to_str().unwrap().to_owned()
        };
        problems
            .into_iter()
            .map(|one| (name(&one.origin), one.line.unwrap_or(0), one.message))
            .collect()
    }

    #[track_caller]
    fn has_one_problem(text: &str, line: usize, words: &str) {
        let all = problems(&[("mine.toml", text)]);
        assert_eq!(all.len(), 1, "{text}: {all:?}");
        assert_eq!(all[0].1, line, "{text}: {all:?}");
        assert!(all[0].2.contains(words), "{text}: {all:?}");
    }

    /// The names of the rules of a worker, without the shipped ones.
    fn new_ones(folders: &Folders, project: Option<&str>) -> Vec<String> {
        let rules = Rules::load(folders, project);
        assert_eq!(rules.problems, []);
        let own = rules.of(Rank::Worker).into_iter();
        own.filter(|rule| rule.source != SHIPPED)
            .map(|rule| rule.name)
            .collect()
    }

    // VERIFIES rules:shipped-set-is-complete
    #[test]
    fn each_shipped_file_holds_its_rule() {
        let contract = include_str!("../../_docs/specs/SPEC-rules/shipped-rules.md");
        let mut ranks = Vec::new();
        let mut wanted = Vec::new();
        for line in contract.lines() {
            if let Some(heading) = line.strip_prefix("## ") {
                ranks = if heading == "Every rank" {
                    Rank::ALL.to_vec()
                } else {
                    let names = heading.split(", ").map(str::to_lowercase);
                    names.map(|name| Rank::parse(&name).unwrap()).collect()
                };
            } else if let Some(row) = line.strip_prefix("| `") {
                let (name, text) = row.trim_end_matches('|').split_once('|').unwrap();
                wanted.push(Rule {
                    name: name.trim().trim_end_matches('`').to_owned(),
                    text: text.trim().to_owned(),
                    source: SHIPPED.to_owned(),
                    ranks: ranks.clone(),
                });
            }
        }
        assert_eq!(*ALL_SHIPPED, wanted);
        for (name, text) in FILES {
            let mut problems = Vec::new();
            let tables = tables(SHIPPED, text.as_bytes(), &mut problems);
            assert_eq!(problems, []);
            assert_eq!(tables.len(), 1, "{name}");
            assert_eq!(tables[0].change.name, name);
        }
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/rules");
        assert_eq!(fs::read_dir(folder).unwrap().count(), FILES.len());
    }

    // VERIFIES config:mistake-is-found-before-the-start
    #[test]
    fn a_wrong_value_names_what_the_field_takes() {
        has_one_problem("[a]\ntext = \"\"", 2, "a text that is not empty");
        has_one_problem("[a]\ntext = \"\\u0000\"", 2, "a text that is not empty");
        has_one_problem("[a]\ntext = \"x\"\nranks = [\"captian\"]", 3, "captain");
        has_one_problem("[a]\ntext = \"x\"\nranks = []", 3, "one or more");
        has_one_problem("[name-stays]\noff = \"yes\"", 2, "true, false");
        has_one_problem("[name-stays]\nrank = [\"worker\"]", 2, "text, ranks");
        has_one_problem("[name-stays]\nranks = \"worker\"", 2, "a list");
        has_one_problem("off = true", 1, "takes a table");
        has_one_problem("[a]\ntext = = 1", 2, "no TOML");
    }

    // VERIFIES rules:user-changes-any-rule
    #[test]
    fn a_project_is_a_full_path() {
        for path in ["shop", "./shop", "../shop", "~shop", ""] {
            let text = format!("[a]\ntext = \"x\"\nprojects = [\"~/one\", \"{path}\"]");
            has_one_problem(&text, 3, "`/`, `~/`, or `*`");
        }
        for path in ["/srv/shop", "~/shop", "/srv/*", "*/shop"] {
            let text = format!("[a]\ntext = \"x\"\nprojects = [\"{path}\"]");
            assert_eq!(problems(&[("mine.toml", &text)]), []);
        }
    }

    // VERIFIES rules:mistyped-rule-is-an-error
    #[test]
    fn a_table_without_a_text_names_a_shipped_rule() {
        has_one_problem("\n[name-stay]\noff = true", 2, "`name-stays`");
        // The most similar one counts, however many letters are wrong.
        has_one_problem("[worker-block]\nranks = [\"worker\"]", 1, "`worker-");
        has_one_problem("[a]", 1, "needs a `text`");
        // A text of another file makes no rule that this one can change.
        let all = problems(&[
            (
                "a.toml",
                "[drink-water]\ntext = \"Drink.\"\nprojects = [\"/a\"]",
            ),
            ("b.toml", "[drink-water]\noff = true\nprojects = [\"/b\"]"),
            ("c.toml", "[drink-watr]\noff = true"),
        ]);
        let places: Vec<(&str, usize)> = all.iter().map(|one| (one.0.as_str(), one.1)).collect();
        assert_eq!(places, [("b.toml", 1), ("c.toml", 1)]);
        assert!(all[1].2.contains("`drink-water`"), "{all:?}");
    }

    // VERIFIES config:secret-is-no-value
    #[test]
    fn a_secret_is_a_mistake_and_never_shows() {
        let token = ["ghp", "_", "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo"].concat();
        let text = format!("[a]\ntext = \"Use {token}.\"");
        let all = problems(&[("mine.toml", &text)]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].1, 2);
        assert!(!format!("{all:?}").contains(&token), "{all:?}");
    }

    // VERIFIES rules:user-changes-any-rule
    #[test]
    fn two_files_share_no_rule_of_one_project() {
        let table = |projects: &str| format!("[name-stays]\ntext = \"x\"\n{projects}");
        let files = |one: &str, other: &str| {
            let (one, other) = (table(one), table(other));
            home(&[("a.toml", &one), ("b.toml", &other)])
        };
        let in_the_home = |home: &TempDir, name: &str| home.path().join(name).display().to_string();
        let make = |home: &TempDir, name: &str| {
            let git = home.path().join(name).join(".git");
            fs::create_dir_all(&git).unwrap();
            fs::write(git.join("HEAD"), "").unwrap();
        };
        // The two files, the projects that exist, the one of the caller, and whether
        // the files are a mistake.
        for (one, other, there, own, is_wrong) in [
            ("", "", &[][..], None, true),
            ("", "\"~/shop\"", &["shop"], None, false),
            ("", "\"~/shop\"", &["shop"], Some("shop"), true),
            ("", "\"~/shop\"", &[], None, false),
            ("", "\"~/s*\"", &["shop"], None, false),
            ("", "\"~/s*\"", &["shop"], Some("shop"), true),
            (
                "\"~/shop\"",
                "\"~/blog\", \"~/s*\"",
                &["shop"],
                Some("shop"),
                true,
            ),
            (
                "\"~/shop\"",
                "\"~/blog\", \"~/s*\"",
                &["shop", "blog"],
                Some("blog"),
                false,
            ),
            (
                "\"~/*/a\"",
                "\"~/shop/*\"",
                &["shop/a"],
                Some("shop/a"),
                true,
            ),
            (
                "\"~/*/a\"",
                "\"~/shop/*\"",
                &["shop/b"],
                Some("shop/b"),
                false,
            ),
            (
                "\"~/shop\"",
                "\"~/blog\"",
                &["shop", "blog"],
                Some("shop"),
                false,
            ),
        ] {
            let paths = |text: &str| {
                let projects = format!("projects = [{text}]");
                if text.is_empty() {
                    String::new()
                } else {
                    projects
                }
            };
            let (home, folders) = files(&paths(one), &paths(other));
            for name in there {
                make(&home, name);
            }
            let own = own.map(|name| in_the_home(&home, name));
            let all = Rules::load(&folders, own.as_deref()).problems;
            assert_eq!(all.len(), usize::from(is_wrong), "{one} {other}: {all:?}");
            if let Some(problem) = all.first() {
                assert!(problem.origin.ends_with("b.toml"), "{problem:?}");
                assert_eq!(problem.line, Some(1));
                assert!(problem.message.contains("a.toml:1"), "{problem:?}");
            }
        }
        // A link is the same project as its target.
        let (home, folders) = files("projects = [\"~/shop\"]", "projects = [\"~/link\"]");
        make(&home, "shop");
        std::os::unix::fs::symlink(home.path().join("shop"), home.path().join("link")).unwrap();
        let shop = in_the_home(&home, "shop");
        assert_eq!(Rules::load(&folders, Some(&shop)).problems.len(), 1);
        assert_eq!(conflicts_in_named_projects(&folders).len(), 1);
    }

    // VERIFIES rules:user-changes-any-rule
    #[test]
    fn a_table_holds_only_in_its_projects() {
        let text = "[a]\ntext = \"x\"\nprojects = [\"/one\", \"/t*\"]\n[b]\ntext = \"y\"";
        let (_home, folders) = home(&[("mine.toml", text)]);
        assert_eq!(new_ones(&folders, None), ["b"]);
        assert_eq!(new_ones(&folders, Some("/one")), ["a", "b"]);
        assert_eq!(new_ones(&folders, Some("/two")), ["a", "b"]);
        assert_eq!(new_ones(&folders, Some("/two/three")), ["a", "b"]);
        assert_eq!(new_ones(&folders, Some("/one/two")), ["b"]);
    }

    // VERIFIES config:mistake-is-found-before-the-start
    #[test]
    fn a_file_that_cannot_be_read_is_a_mistake() {
        let hidden = (".mine.toml", "no TOML");
        assert_eq!(problems(&[hidden, ("notes.txt", "no TOML")]), []);
        let (_home, folders) = home(&[("mine.toml", "[b]\ntext = \"y\"")]);
        let folder = folders.config.join("rules");
        std::os::unix::fs::symlink("nowhere", folder.join("link.toml")).unwrap();
        fs::create_dir(folder.join("folder.toml")).unwrap();
        let rules = Rules::load(&folders, None);
        assert_eq!(rules.problems.len(), 2, "{:?}", rules.problems);
        assert!(rules.of(Rank::Worker).iter().any(|rule| rule.name == "b"));

        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(Rules::load(&folders, None).problems, []);
        fs::write(&folder, "").unwrap();
        assert_eq!(Rules::load(&folders, None).problems.len(), 1);
    }
}
