//! The rules of `docs/specs/SPEC-skills.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::Value;

use crate::agents::QUESTION;
use crate::program::{ON_A_PROFILE, ON_A_SETTING, as_one_line};
use crate::support::{AgentProfile, World};

const SKILLS: [&str; 6] = [
    "agents-army-setup",
    "agents-army-tasks",
    "agents-army-scripts",
    "agents-army-handoff",
    "agents-army-recovery",
    "agents-army-rules",
];
/// The document in the folder of the skill `agents-army-setup`.
const CANDIDATES: &str = "watched-files.md";
/// The commands that always have a second word, and the second words of
/// `message` that are commands and no soldier.
const GROUPS: [&str; 12] = [
    "agent", "config", "domain", "handoff", "queue", "rules", "sandbox", "script", "service",
    "skill", "task", "track",
];
const OF_MESSAGE: [&str; 2] = ["list", "show"];
/// The commands of the contracts that have an option.
const COMMANDS: [&str; 59] = [
    "adopt",
    "agent list",
    "agent test",
    "ask",
    "close",
    "config get",
    "config list",
    "config options",
    "doctor",
    "doctor agents",
    "doctor config",
    "doctor sandbox",
    "doctor service",
    "domain add",
    "domain edit",
    "handoff add",
    "handoff close",
    "handoff list",
    "handoff log",
    "handoff new",
    "handoff show",
    "handoff story",
    "inbox",
    "list",
    "message list",
    "move",
    "open",
    "pending",
    "promote",
    "prune",
    "recover",
    "reply",
    "restart",
    "resume",
    "retire",
    "rules show",
    "run",
    "sandbox needs",
    "script check",
    "script new",
    "script show",
    "script template",
    "service restart",
    "setup",
    "skill land",
    "skill list",
    "task add",
    "task close",
    "task graph",
    "task list",
    "task ready",
    "task reopen",
    "task report",
    "task return",
    "task show",
    "task start",
    "task validate",
    "track add",
    "whoami",
];
/// The first part of each path below the folders of the program.
const FILES: [&str; 13] = [
    "agents",
    "config.toml",
    "desktops",
    "home",
    "items",
    "log",
    "python",
    "rules",
    "scratch",
    "scripts",
    "soldiers",
    "terminals",
    "user.sock",
];

/// The text of a skill, as the user reads it.
#[track_caller]
fn skill(world: &World, name: &str) -> String {
    let text = world.user(&["skill", "show", name]).ok().stdout;
    assert!(!text.trim().is_empty(), "the skill `{name}` is empty");
    text
}

/// The values between the two lines `---` at the top of a file.
#[track_caller]
fn front_matter(content: &str) -> Value {
    let (front, _) = content
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .unwrap_or_else(|| panic!("no front matter in {content}"));
    serde_saphyr::from_str(front).unwrap_or_else(|error| panic!("{error} in {front}"))
}

/// The file `SKILL.md` of each skill in the folder of the skills, by the skill.
#[track_caller]
fn landed(world: &World, folder: &str) -> BTreeMap<&'static str, PathBuf> {
    let files = world.snapshot(folder);
    SKILLS
        .into_iter()
        .map(|name| {
            let mut text = skill(world, name);
            // The skill stands above the document that ships with it.
            let is_a_list = |path: &PathBuf| path.ends_with(CANDIDATES);
            for (_, (_, list)) in files.iter().filter(|(path, _)| is_a_list(path)) {
                text = text.replace(String::from_utf8_lossy(list).trim(), "");
            }
            let path = world.path(folder).join(name).join("SKILL.md");
            let (_, content) = files
                .get(&path)
                .unwrap_or_else(|| panic!("no file of `{name}` in {:?}", files.keys()));
            let content = String::from_utf8_lossy(content);
            assert!(content.contains(text.trim()), "{name}: {content}");
            let front = front_matter(&content);
            assert_eq!(front["name"], name, "{content}");
            let description = front["description"].as_str().unwrap_or_default();
            assert!(!description.trim().is_empty(), "{name}: {content}");
            (name, path)
        })
        .collect()
}

// VERIFIES skills:skill-is-read-by-any-agent
#[test]
#[ignore = "Any agent can read a skill: needs `agents-army skill`"]
fn skill_is_read_by_any_agent() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("claude").without("skills"));
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);

    let list = worker.run(&["skill", "list", "--json"]).ok().json();
    assert_eq!(list["schema_version"], 1);
    let list = list["skills"].as_array().unwrap();
    let names: BTreeSet<&str> = list
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, BTreeSet::from(SKILLS));
    let output = worker.run(&["skill", "list"]).ok();
    for one in list {
        let summary = one["summary"].as_str().unwrap();
        assert!(!summary.is_empty());
        let name = one["name"].as_str().unwrap();
        let mut lines = output.stdout.lines();
        let line = lines.any(|line| line.contains(name) && line.contains(summary));
        assert!(line, "no `{name}` in {output}");
    }

    let mut texts = BTreeSet::new();
    for name in SKILLS {
        let text = worker.run(&["skill", "show", name]).ok().stdout;
        assert_eq!(text, skill(&world, name));
        assert!(text.lines().count() > 10, "{name}: {text}");
        assert!(texts.insert(text), "{name}");
    }
    let _ = worker.run(&["skill", "show", "heron"]).failed();
}

// VERIFIES skills:skill-lands-where-the-agent-looks
#[test]
#[ignore = "A skill lands where the agent looks: needs `agents-army skill`"]
fn skill_lands_where_the_agent_looks() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin"));
    world.install_agent(&AgentProfile::new("wren").without("skills"));
    // The service writes its state while it runs.
    let files_now = || {
        let mut files = world.snapshot("~");
        files.retain(|path, _| !path.starts_with(world.state_dir()));
        files
    };
    let before = files_now();

    // An agent that knows no skills has no such folder.
    let _ = world
        .user(&["skill", "land", "--agent", "wren"])
        .refused()
        .error_says("agents-army skill show");
    assert_eq!(files_now(), before);

    let output = world.user(&["skill", "land", "--agent", "robin"]).ok();
    let folder = "~/.robin/skills";
    let files = landed(&world, folder);
    let home = world.path("~");
    let is_named = |text: &str, path: &PathBuf| {
        let short = path.strip_prefix(&home).unwrap().display().to_string();
        text.contains(&path.display().to_string()) || text.contains(&format!("~/{short}"))
    };
    let after = files_now();
    for path in after.keys().filter(|path| !before.contains_key(*path)) {
        assert!(path.starts_with(world.path(folder)), "{path:?}");
        if path.is_file() {
            assert!(is_named(&output.stdout, path), "{path:?} in {output}");
        }
    }
    assert!(before.iter().all(|(path, file)| after[path] == *file));
    let candidates = files["agents-army-setup"].with_file_name(CANDIDATES);
    let candidates = world.read(candidates.to_str().unwrap());
    assert!(candidates.contains(".git/hooks/"), "{candidates}");

    // The user changed one guide, and the others are not there.
    let tasks = &files["agents-army-tasks"];
    let own = world.read(tasks.to_str().unwrap()) + "\nLook for the heron.\n";
    std::fs::write(tasks, &own).unwrap();
    for path in files.values().filter(|path| *path != tasks) {
        std::fs::remove_file(path).unwrap();
    }
    let output = world
        .user(&["skill", "land", "--agent", "robin"])
        .ok()
        .says("Look for the heron.");
    assert!(is_named(&output.stdout, tasks), "{output}");
    assert_eq!(world.read(tasks.to_str().unwrap()), own);
    assert_eq!(landed(&world, folder), files);

    // Without `--agent`, it is the agent of the configuration.
    let _ = world.user(&["skill", "land"]).ok();
    let _ = landed(&world, "~/.claude/skills");
    std::fs::remove_dir_all(world.path(folder)).unwrap();
    world.configure("[agents]\ndefault = \"robin\"\n");
    let _ = world.user(&["skill", "land"]).ok();
    assert_eq!(landed(&world, folder), files);
}

/// Each part of a skill, by words of which its text holds one.
const PARTS: [(&str, &[&[&str]]); 6] = [
    (
        "agents-army-setup",
        &[
            &["agents-army setup"],
            &["agents.default"],
            &["agents.list"],
            // The list of what the program needs.
            &["agents-army docs setup", "systemd"],
            &["agents-army doctor agents"],
            &["agents-army agent settings"],
            &["agents-army agent test"],
            &["sandbox"],
            &["agents-army doctor"],
            &["run.watch"],
            // The files that a user can let the program watch.
            &["makefile"],
            &["justfile"],
            &[".envrc"],
            &["mise.toml"],
            &["flake.nix"],
            &["package.json"],
            &[".git/hooks/"],
            &[".pre-commit-config.yaml"],
        ],
    ),
    (
        "agents-army-tasks",
        &[
            &["domain"],
            &["lieutenant"],
            &["agents-army task add"],
            &["agents-army track add"],
            &["--depends-on"],
            &["--order"],
            &["parallel", "at the same time"],
            &["review"],
            &["merge"],
        ],
    ),
    (
        "agents-army-scripts",
        &[
            &["agents-army script new"],
            &[
                "only the user",
                "needs the user",
                "the user must",
                "cannot run",
            ],
            &["steps:"],
            &["agents_army"],
            &["agents-army script template"],
            &["dataclass", "typed"],
            &["librar"],
            &["test_"],
            &["agents-army script check"],
            &["allow"],
            &["prompt"],
            &["agents-army script preview"],
            &["twice"],
            &["project of its own", "own project"],
            &["agents-army script show"],
        ],
    ),
    (
        "agents-army-handoff",
        &[
            &["clean point"],
            &["## goal"],
            &["## done"],
            &["## why it waits"],
            &["## findings"],
            &["## next steps"],
            &["## check"],
            &["## if the check fails"],
            &["## words of the user"],
            &["evidence"],
            &["agents-army handoff check"],
            &["good"],
            &["bad"],
        ],
    ),
    (
        "agents-army-recovery",
        &[
            &["agents-army handoff new"],
            &["reboot"],
            &["agents-army recover"],
            &["continue"],
            &["check fails"],
        ],
    ),
    (
        "agents-army-rules",
        &[
            &["rules/"],
            &["text ="],
            &["off = true"],
            &["projects ="],
            &["all projects", "every project"],
        ],
    ),
];

/// The question to a user of claude-session.
const ON_NOTIFICATIONS: &str = "Turn off the desktop notifications of the captains, \
    the lieutenants, and the workers?";

// VERIFIES skills:each-skill-covers-its-job
#[test]
#[ignore = "Each skill covers its whole job: needs `agents-army skill`"]
fn each_skill_covers_its_job() {
    let world = World::new();
    assert_eq!(PARTS.map(|(name, _)| name), SKILLS);
    for (name, parts) in PARTS {
        // A line break can stand between two words.
        let text = skill(&world, name).to_lowercase();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for words in parts {
            let found = words.iter().any(|word| text.contains(word));
            assert!(found, "the skill `{name}` holds none of {words:?}");
        }
    }

    // The user answers the question before the skill shows a setting.
    let text = as_one_line(&skill(&world, "agents-army-setup"));
    let (before, after) = text.split_once(QUESTION).expect("no question");
    for setting in ["workspace-write", "danger-full-access"] {
        assert!(!before.contains(setting), "`{setting}` before the question");
        assert!(after.contains(setting), "no `{setting}` in {after}");
    }
    for part in [ON_A_SETTING, ON_A_PROFILE, ON_NOTIFICATIONS] {
        assert!(text.contains(part), "no `{part}` in {text}");
    }
}

/// The parts of a line that are code: the whole line of a block, or each text
/// between backticks.
fn code_of(line: &str, in_a_block: bool) -> Vec<&str> {
    if in_a_block {
        return vec![line];
    }
    line.split('`').skip(1).step_by(2).collect()
}

/// The words of each command of the program in a piece of code.
fn commands_in(code: &str) -> Vec<Vec<&str>> {
    let starts = code.match_indices("agents-army ");
    starts
        .filter(|(place, _)| !code[..*place].ends_with(['/', '-', '~']))
        .map(|(place, name)| {
            let rest = &code[place + name.len()..];
            let end = [" |", " >", ";", " &&", " #", ")"]
                .iter()
                .filter_map(|end| rest.find(end))
                .min();
            rest[..end.unwrap_or(rest.len())]
                .split_whitespace()
                .collect()
        })
        .collect()
}

/// The words that name the command, without its arguments.
fn name_of<'a>(words: &[&'a str]) -> Vec<&'a str> {
    let is_word = |word: &&&str| word.starts_with(|one: char| one.is_ascii_lowercase());
    let count = match (words.first(), words.get(1).filter(is_word)) {
        (Some(first), Some(_)) if GROUPS.contains(first) => 2,
        (Some(&"message"), Some(second)) if OF_MESSAGE.contains(second) => 2,
        (Some(first), _) if first.starts_with('-') => 0,
        (Some(_), _) => 1,
        (None, _) => 0,
    };
    words[..count].to_vec()
}

/// The lines of a skill with their numbers, and whether each one is in a block
/// of code. A line that ends with `\\` holds the next one too.
fn lines_of(text: &str) -> Vec<(usize, bool, String)> {
    let mut lines: Vec<(usize, bool, String)> = Vec::new();
    let mut in_a_block = false;
    let mut goes_on = false;
    for (number, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            in_a_block = !in_a_block;
            goes_on = false;
            continue;
        }
        let part = line.strip_suffix('\\');
        let whole = part.unwrap_or(line);
        match lines.last_mut() {
            Some((_, _, last)) if goes_on => {
                last.push(' ');
                last.push_str(whole.trim_start());
            }
            _ => lines.push((number + 1, in_a_block, whole.to_owned())),
        }
        goes_on = part.is_some();
    }
    lines
}

/// The name of an option in a word, such as `--json` in `--json,`.
fn option_in(word: &str) -> Option<&str> {
    let is_end = |one: char| !(one.is_ascii_lowercase() || one == '-');
    let option = word.split(is_end).next().unwrap();
    (option.starts_with("--") && option.len() > 2).then_some(option)
}

/// Whether the help of a command names an option.
fn names_option(help: &str, option: &str) -> bool {
    help.split(|one: char| !(one.is_ascii_lowercase() || one == '-'))
        .any(|word| word == option)
}

/// Each path below a folder of the program is one of the contracts.
#[track_caller]
fn has_known_files(code: &str, place: &str) {
    for word in code.split_whitespace() {
        let word = word.trim_start_matches(['"', '\'']);
        let below = word.split_once("/agents-army/");
        let Some((_, below)) = below.filter(|_| word.starts_with(['~', '$'])) else {
            continue;
        };
        let first = below.split(['/', '"', '\'']).next().unwrap();
        assert!(
            first.is_empty() || FILES.contains(&first),
            "no such file, {place}"
        );
    }
}

// VERIFIES skills:skill-commands-exist
#[test]
#[ignore = "A skill names only commands that exist: needs each command of the contracts and `agents-army skill`"]
fn skill_commands_exist() {
    let world = World::new();
    // The help tells a command that does not exist.
    let _ = world.user(&["script", "heron", "--help"]).failed();
    let help_of = |command: &[&str]| world.user(&[command, &["--help"]].concat());
    let mut help: BTreeMap<Vec<String>, String> = BTreeMap::new();
    let mut alone: Vec<(String, String)> = Vec::new();
    let mut count = 0;
    for name in SKILLS {
        for (number, in_a_block, line) in lines_of(&skill(&world, name)) {
            let place = format!("line {number} of the skill `{name}`: {line}");
            for code in code_of(&line, in_a_block) {
                for words in commands_in(code) {
                    let command = name_of(&words);
                    let key: Vec<String> = command.iter().map(|&word| word.to_owned()).collect();
                    let text = help.entry(key).or_insert_with(|| {
                        let output = help_of(&command);
                        assert_eq!(output.code, 0, "no such command, {place}");
                        output.stdout
                    });
                    for option in words.iter().filter_map(|word| option_in(word)) {
                        let known = names_option(text, option);
                        assert!(known, "no option `{option}`, {place}");
                    }
                    count += 1;
                }
                // Such as `--json` in a sentence, with no command.
                if let Some(option) = option_in(code).filter(|_| !in_a_block) {
                    alone.push((option.to_owned(), place.clone()));
                }
                has_known_files(code, &place);
            }
        }
    }
    assert!(count >= SKILLS.len(), "only {count} commands");

    if !alone.is_empty() {
        for command in COMMANDS {
            let words: Vec<&str> = command.split(' ').collect();
            let text = help_of(&words).ok().stdout;
            help.insert(vec![command.to_owned()], text);
        }
    }
    for (option, place) in alone {
        let known = help.values().any(|text| names_option(text, &option));
        assert!(known, "no option `{option}`, {place}");
    }
}
