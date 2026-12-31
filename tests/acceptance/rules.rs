//! The rules of `docs/specs/SPEC-rules.md`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::support::{Agent, BRIEF, Output, World, wait_for};

const RANKS: [&str; 6] = [
    "general",
    "colonel",
    "captain",
    "lieutenant",
    "aide",
    "worker",
];

/// The contract with the text of each rule.
const LIST: &str = include_str!("../../docs/specs/SPEC-rules/shipped-rules.md");

/// The text with each run of white space as one space.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The rules of a rank in the list of the contract, by name.
fn shipped(rank: &str) -> BTreeMap<String, String> {
    let mut rules = BTreeMap::new();
    let mut holds = false;
    for line in LIST.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let heading = heading.to_lowercase();
            holds = heading == "every rank" || heading.split(", ").any(|word| word == rank);
        }
        let Some((name, text)) = line
            .strip_prefix("| `")
            .and_then(|line| line.strip_suffix('|'))
            .and_then(|line| line.split_once("` "))
        else {
            continue;
        };
        if holds {
            let text = text.trim_start().trim_start_matches('|');
            rules.insert(name.to_owned(), flat(text));
        }
    }
    rules
}

/// The rules of `rules show <rank> --json`.
#[track_caller]
fn shown(output: &Output) -> Vec<Value> {
    output.json()["rules"].as_array().unwrap().clone()
}

/// The text of a shipped rule of a rank.
#[track_caller]
fn text_of(rank: &str, rule: &str) -> String {
    shipped(rank).remove(rule).unwrap()
}

#[track_caller]
fn has(agent: &Agent, text: &str) -> bool {
    flat(&agent.rules()).contains(&flat(text))
}

// VERIFIES rules:shipped-set-is-complete
#[test]
fn shipped_set_is_complete() {
    let world = World::new();
    let shop = world.project("shop");
    for rank in RANKS {
        let output = world.user(&["rules", "show", rank, "--json"]).ok();
        let rules: BTreeMap<String, String> = shown(&output)
            .iter()
            .map(|rule| ["name", "text"].map(|field| rule[field].as_str().unwrap().to_owned()))
            .map(|[name, text]| (name, flat(&text)))
            .collect();
        assert_eq!(rules, shipped(rank), "the rules of a {rank}");
    }
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let rules = shipped("captain");
    assert!(rules.len() > 40, "the list of the contract: {rules:#?}");
    for (name, text) in rules {
        assert!(has(&captain, &text), "`{name}` in {}", captain.rules());
    }
}

// VERIFIES rules:user-changes-any-rule
#[test]
fn user_changes_any_rule() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let blog = world.project("blog");
    world.write(
        "~/.config/agents-army/rules/pushes.toml",
        "[push-goes-to-the-user]\noff = true\nprojects = [\"~/Projects/shop\"]\n\n\
         [push-your-own-branch]\nranks = [\"worker\"]\nprojects = [\"~/Projects/shop\"]\n\
         text = \"Push your own branch after its checks passed.\"\n",
    );
    let shipped = text_of("worker", "push-goes-to-the-user");
    let own = "Push your own branch after its checks passed.";
    let in_shop = world.open("worker-shop", "worker", &shop.dir);
    let in_login = world.open("worker-login", "worker", &login);
    let in_blog = world.open("worker-blog", "worker", &blog.dir);
    for (worker, with_the_change) in [(&in_shop, true), (&in_login, true), (&in_blog, false)] {
        assert_eq!(has(worker, own), with_the_change);
        assert_eq!(has(worker, &shipped), !with_the_change);
    }
    let captain = world.open("captain-shop", "captain", &shop.dir);
    assert!(!has(&captain, own), "a rule of the workers");

    // The text, the ranks, and a new rule for each rank.
    world.write(
        "~/.config/agents-army/rules/words.toml",
        "[name-stays]\ntext = \"Keep your name.\"\n\n\
         [report-what-is-true]\nranks = [\"captain\"]\n\n\
         [drink-water]\ntext = \"Drink some water.\"\n\n\
         [walk-a-lot]\ntext = \"Walk a lot.\"\nprojects = [\"~/Projects/b*\"]\n",
    );
    let worker = world.open("second", "worker", &blog.dir);
    let captain = world.open("captain-blog", "captain", &blog.dir);
    for agent in [&worker, &captain] {
        assert!(has(agent, "Keep your name."));
        assert!(!has(agent, &text_of("worker", "name-stays")));
        assert!(has(agent, "Drink some water."));
        assert!(has(agent, "Walk a lot."));
        assert!(has(agent, &text_of("worker", "context-stays-short")));
    }
    let shared = text_of("worker", "report-what-is-true");
    assert!(has(&captain, &shared));
    assert!(!has(&worker, &shared));
    let elsewhere = world.open("third", "worker", &shop.dir);
    assert!(has(&elsewhere, "Drink some water."));
    assert!(!has(&elsewhere, "Walk a lot."));

    // Two files for one rule and one project are a mistake.
    world.write(
        "~/.config/agents-army/rules/more.toml",
        "[name-stays]\ntext = \"Never lose your name.\"\n",
    );
    let words = ["open", "worker", "--new", "--name", "late"];
    let _ = world
        .user_in(&blog.dir, &words)
        .ends_with(78)
        .says("rules/words.toml")
        .says("rules/more.toml");
    overlapping_projects_conflict(&world, &blog.dir);
}

/// Two files change one rule, each for the projects of a pattern. Only a project
/// that exists makes a conflict.
#[track_caller]
fn overlapping_projects_conflict(world: &World, dir: &Path) {
    let change = |file: &str, projects: &str| {
        let text = format!("[name-stays]\ntext = \"From {file}.\"\nprojects = [\"{projects}\"]\n");
        world.write(&format!("~/.config/agents-army/rules/{file}.toml"), &text);
    };
    let open = |dir: &Path, name| {
        let words = ["open", "worker", "--new", "--name", name];
        world.user_in(dir, &words)
    };
    let pairs = [
        ("~/Projects/c*", "~/Projects/*t"),
        ("~/Projects/c*", "~/Projects/cart"),
        ("~/Projects/cart", "~/Projects/cart"),
    ];
    // A path can match both, but no project stands there.
    for (name, (one, other)) in ["no-cart", "still-none", "none-again"]
        .into_iter()
        .zip(pairs)
    {
        change("words", one);
        change("more", other);
        let _ = open(dir, name).ok();
    }

    // Now the project stands there. A soldier opens in none, and each other
    // project goes on. The doctor looks at a project that a path names.
    let cart = world.project("cart").dir;
    let others = ["beside-one", "beside-two", "beside-three"];
    for (name, (one, other)) in others.into_iter().zip(pairs) {
        change("words", one);
        change("more", other);
        let before = world.soldier_names();
        let _ = open(&cart, "late")
            .ends_with(78)
            .says("rules/words.toml")
            .says("rules/more.toml");
        assert_eq!(world.soldier_names(), before, "{one} and {other}");
        let _ = open(dir, name).ok();

        let doctor = world.user_in(dir, &["doctor", "config"]);
        if [one, other].contains(&"~/Projects/cart") {
            let doctor = doctor.ends_with(78);
            let _ = doctor.says("rules/words.toml").says("rules/more.toml");
        } else {
            let _ = doctor.ok();
        }
    }

    // Each of these matches a project, and no project matches both.
    let door = world.project("door").dir;
    change("words", "~/Projects/c*");
    change("more", "~/Projects/d*");
    let _ = open(&cart, "in-the-cart").ok();
    let _ = open(&door, "at-the-door").ok();
}

// VERIFIES rules:mistyped-rule-is-an-error
#[test]
fn mistyped_rule_is_an_error() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let folder = shop.dir.display().to_string();
    let words = [
        "open", "worker", &folder, "--new", "--name", "late", "--brief", "-",
    ];
    let file = "~/.config/agents-army/rules/mine.toml";
    let path = world.path(file).display().to_string();
    for change in ["off = true", "ranks = [\"captain\"]"] {
        world.write(
            file,
            &format!("# My rules.\n\n\n[push-goes-to-the-usr]\n{change}\n"),
        );
        let output = captain.run_with_stdin(&words, BRIEF).ends_with(78);
        assert!(output.stderr.contains(&path), "{output}");
        assert!(output.stderr.contains("push-goes-to-the-user"), "{output}");
        // The line is the one of the table or the one of its field.
        let rest = output.stderr.replace(&path, "");
        let mut numbers = rest.split(|sign: char| !sign.is_ascii_digit());
        assert!(
            numbers.any(|number| number == "4" || number == "5"),
            "{output}"
        );
        assert_eq!(world.soldier_names(), ["captain-shop"]);
        assert_eq!(world.agents().len(), 1);
    }

    world.write(file, "[push-goes-to-the-user]\noff = true\n");
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let late = world.agent("late");
    assert!(!has(&late, &text_of("worker", "push-goes-to-the-user")));
}

// VERIFIES rules:rules-show-their-source
#[test]
fn rules_show_their_source() {
    let world = World::new();
    let shop = world.project("shop");
    world.write(
        "~/.config/agents-army/rules/old.toml",
        "[merge-in-order]\ntext = \"Merge the small branches first.\"\n",
    );
    world.write(
        "~/.config/agents-army/rules/shop.toml",
        "[drink-water]\ntext = \"Drink some water.\"\nprojects = [\"~/Projects/shop\"]\n",
    );
    let old = world.path("~/.config/agents-army/rules/old.toml");
    let of_shop = world.path("~/.config/agents-army/rules/shop.toml");
    let (old, of_shop) = (old.display().to_string(), of_shop.display().to_string());

    let words = ["rules", "show", "captain"];
    let output = world.user(&words).ok().never_says("drink-water");
    let text = flat(&output.stdout);
    let mut expected = shipped("captain");
    expected.insert(
        "merge-in-order".into(),
        "Merge the small branches first.".into(),
    );
    for (name, rule) in &expected {
        assert!(text.contains(name), "no `{name}` in {output}");
        assert!(text.contains(rule), "no text of `{name}` in {output}");
    }
    assert_eq!(text.matches(&old).count(), 1, "{output}");
    assert!(
        text.matches("shipped").count() >= expected.len() - 1,
        "{output}"
    );

    let sources = |output: &Output| -> BTreeMap<String, String> {
        shown(&output.clone().ok())
            .iter()
            .map(|rule| ["name", "source"].map(|field| rule[field].as_str().unwrap().to_owned()))
            .map(Into::into)
            .collect()
    };
    let json = ["rules", "show", "captain", "--json"];
    let mut by_name: BTreeMap<String, String> = expected
        .into_keys()
        .map(|name| (name, "shipped".to_owned()))
        .collect();
    by_name.insert("merge-in-order".into(), old);
    assert_eq!(sources(&world.user(&json)), by_name);

    // The project of the folder, the one of the option, and a soldier.
    by_name.insert("drink-water".into(), of_shop);
    assert_eq!(sources(&world.user_in(&shop.dir, &json)), by_name);
    let folder = shop.dir.display().to_string();
    let words = [&json[..], &["--project", &folder]].concat();
    assert_eq!(sources(&world.user(&words)), by_name);
    let worker = world.open("worker-shop", "worker", &shop.dir);
    assert_eq!(sources(&worker.run(&json)), by_name);
}

// VERIFIES rules:text-changes-no-guard
#[test]
#[ignore = "A changed text changes no refusal: needs `agents-army retire`, `agents-army script`, and `agents-army run`"]
fn text_changes_no_guard() {
    let world = World::new();
    let shop = world.project("shop");
    let rules = [
        ("captain", "orders-from-the-superior", "off = true"),
        ("captain", "orders-to-direct-subordinates", "off = true"),
        (
            "captain",
            "script-only-for-the-user",
            "text = \"Run each script.\"",
        ),
        (
            "captain",
            "captain-coordinates",
            "text = \"Do each task yourself.\"",
        ),
    ];
    let file: Vec<String> = rules
        .iter()
        .map(|(_, name, change)| format!("[{name}]\n{change}\n"))
        .collect();
    world.write("~/.config/agents-army/rules/mine.toml", &file.concat());
    world.install_command_that_ends("push", 0);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let first = world.open_under(&captain, "worker-one", "worker", &shop.dir);
    let second = world.open_under(&captain, "worker-two", "worker", &shop.dir);
    for (rank, name, _) in rules {
        assert!(!has(&captain, &text_of(rank, name)), "`{name}`");
    }
    assert!(has(&captain, "Do each task yourself."));

    let _ = first.run(&["retire", "worker-two"]).refused();
    let _ = first.run(&["retire", "worker-two", "--now"]).refused();
    assert!(second.runs());
    assert_eq!(world.soldier("worker-two")["state"], "idle");
    first.send_script("push-it", &["push"]);
    let _ = first.run(&["run", "--yes"]).refused();
    assert!(world.command_starts("push").is_empty());
    let cart = shop.dir.join("cart.rs");
    assert!(captain.edit_file(&cart, "fn cart() {}\n").is_some());
    assert!(!cart.exists());
}

/// Each command of the program that a text names between backticks.
fn commands(text: &str) -> Vec<&str> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .filter(|code| *code == "agents-army" || code.starts_with("agents-army "))
        .collect()
}

// VERIFIES rules:named-commands-exist
#[test]
#[ignore = "A rule names only commands that exist: needs `agents-army script` and `agents-army help`"]
fn named_commands_exist() {
    let world = World::new();
    let help = |words: &[&str]| world.user(&[&["help"][..], words].concat());
    // A help that knows every word would prove nothing.
    let _ = help(&["no-such-command"]).ends_with(2);
    let _ = help(&["task", "no-such-command"]).ends_with(2);
    let mut seen = 0;
    for rank in RANKS {
        let output = world.user(&["rules", "show", rank, "--json"]).ok();
        for rule in shown(&output) {
            for command in commands(rule["text"].as_str().unwrap()) {
                let name = &rule["name"];
                let words: Vec<&str> = command.split(' ').skip(1).collect();
                let (options, words): (Vec<&str>, Vec<&str>) =
                    words.iter().partition(|word| word.starts_with("--"));
                // These commands have a second word of their own.
                let groups = [
                    "task", "track", "domain", "script", "handoff", "skill", "rules", "agent",
                ];
                let own = usize::from(words.first().is_some_and(|word| groups.contains(word)));
                let own = words.get(..=own).unwrap_or(&words);
                let about = help(own);
                assert_eq!(about.code, 0, "the rule {name} names `{command}`: {about}");
                for option in options {
                    let known = about
                        .stdout
                        .split(|sign: char| !(sign.is_ascii_alphanumeric() || sign == '-'))
                        .any(|word| word == option);
                    assert!(
                        known,
                        "the rule {name} names `{option}` in `{command}`: {about}"
                    );
                }
                seen += 1;
            }
        }
    }
    assert!(seen > 0, "no rule names a command");
}

const STORY: &str = "## Goal\n\nThe shop works.\n\n## Done\n\nNone\n\n## Findings\n\nNone\n\n\
    ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n## Words of the user\n\nNone\n";

// VERIFIES rules:running-soldier-shows-old-rules
#[test]
#[ignore = "A soldier with older rules is shown: needs the value of `older_rules` in `agents-army list`, `agents-army restart`, `agents-army resume`, `agents-army handoff`, and `agents-army refresh`"]
fn running_soldier_shows_old_rules() {
    let world = World::new();
    let captains = ["shop", "blog", "wiki"].map(|name| {
        let project = world.project(name);
        world.open(&format!("captain-{name}"), "captain", &project.dir)
    });
    let shop = world.project("news");
    let _ = world.open("worker-news", "worker", &shop.dir);
    let marks = |older: &[&str]| {
        let list = world.user(&["list"]).ok().stdout;
        for soldier in world.soldiers() {
            let name = soldier["name"].as_str().unwrap();
            let marked = older.contains(&name);
            assert_eq!(soldier["older_rules"], marked, "{soldier}");
            let line = list.lines().find(|line| line.contains(name));
            let line = line.unwrap_or_else(|| panic!("no `{name}` in {list}"));
            assert_eq!(line.contains("older rules"), marked, "{list}");
        }
    };
    marks(&[]);
    world.write(
        "~/.config/agents-army/rules/mine.toml",
        "[merge-in-order]\ntext = \"Merge the small branches first.\"\n",
    );
    marks(&["captain-shop", "captain-blog", "captain-wiki"]);
    let _ = world.user(&["restart", "captain-shop"]).ok();
    marks(&["captain-blog", "captain-wiki"]);
    let new = |soldier: &str| {
        let agent = world.agent(soldier);
        assert!(has(&agent, "Merge the small branches first."), "{soldier}");
    };
    new("captain-shop");

    captains[1].kill();
    world.wait_for_soldier("captain-blog", "state", "ended");
    let _ = world.user(&["resume", "captain-blog"]).ok();
    world.wait_for_soldier("captain-blog", "state", "idle");
    marks(&["captain-wiki"]);
    new("captain-blog");

    let wiki = &captains[2];
    wiki.start_turn("Go on in a fresh context.");
    let _ = wiki.run(&["handoff", "new"]).ok();
    let _ = wiki.run_with_stdin(&["handoff", "story", "-"], STORY).ok();
    let _ = wiki.run(&["refresh"]).ok();
    wiki.end_turn();
    wait_for("next generation", || {
        (world.agent("captain-wiki").pid() != wiki.pid()).then_some(())
    });
    world.wait_for_soldier("captain-wiki", "state", "idle");
    marks(&[]);
    new("captain-wiki");
}
