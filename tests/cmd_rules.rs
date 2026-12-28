//! The command `rules` of the real binary, and the rules of a new session.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;

use support::{WIDE, World};

const MINE: &str = "~/.config/agents-army/rules/mine.toml";

/// The source of a rule of a worker, or `None` where no worker gets it.
fn source(world: &World, rule: &str, more: &[&str]) -> Option<String> {
    let words = [&["rules", "show", "worker", "--json"][..], more].concat();
    let output = world.user(&words).ok().json();
    let rules = output["rules"].as_array().unwrap().iter();
    let mut own = rules.filter(|one| one["name"] == rule);
    let source = own.next()?["source"].as_str().unwrap().to_owned();
    Some(source)
}

// VERIFIES program:output-fits-its-reader
#[test]
fn each_reader_gets_its_form() {
    let world = World::new();
    world.write(
        MINE,
        "[drink-water]\ntext = \"Drink some water.\\n\\nThen go on.\"\n",
    );
    let list = world.user(&["rules", "show", "worker"]).ok();
    let row: Vec<&str> = list.stdout.lines().last().unwrap().split('\t').collect();
    let file = world.path(MINE).display().to_string();
    let text = "Drink some water.\\n\\nThen go on.";
    assert_eq!(row, ["drink-water", file.as_str(), text]);
    assert!(
        list.stdout
            .starts_with("rank-is-in-the-first-message\tshipped\t")
    );

    let home = world.path("~");
    let words = ["agents-army", "rules", "show", "worker"];
    let terminal = world.in_terminal_with(&words, &home, WIDE, &[]);
    assert_eq!(terminal.wait_for_the_end(), 0);
    let lines = terminal.lines();
    let place = lines.iter().position(|line| line == "Drink some water.");
    let place = place.unwrap_or_else(|| panic!("{lines:?}"));
    assert_eq!(lines[place - 1], format!("drink-water  ({file})"));
    assert_eq!(lines[place + 2], "Then go on.");
}

// VERIFIES rules:rules-show-their-source
#[test]
fn a_mistake_hides_no_other_rule() {
    let world = World::new();
    world.write(
        MINE,
        "[name-stays]\nrank = [\"worker\"]\n\n[drink-water]\ntext = \"Drink some water.\"\n",
    );
    let output = world.user(&["rules", "show", "worker"]).ok();
    let place = format!("{}:2", world.path(MINE).display());
    let _ = output.clone().error_says("warning: ").error_says(&place);
    let _ = output.error_says("ranks");
    assert_eq!(source(&world, "name-stays", &[]).unwrap(), "shipped");
    assert!(source(&world, "drink-water", &[]).is_some());
}

// VERIFIES rules:rules-show-their-source
#[test]
fn the_project_is_the_one_of_the_folder() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    world.write(
        MINE,
        "[drink-water]\ntext = \"Drink some water.\"\nprojects = [\"~/Projects/shop\"]\n",
    );
    let below = login.join("src");
    fs::create_dir_all(&below).unwrap();
    for folder in [&shop.dir, &login, &below] {
        let folder = folder.display().to_string();
        assert!(source(&world, "drink-water", &["--project", &folder]).is_some());
    }
    assert_eq!(source(&world, "drink-water", &[]), None);
    let outside = world.path("~").display().to_string();
    let _ = world
        .user(&["rules", "show", "worker", "--project", &outside])
        .refused()
        .error_says("no git repository");
    let _ = world.user(&["rules", "show", "captian"]).ends_with(2);
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_mistake_in_a_rule_file_starts_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    world.write(
        MINE,
        "[drink-water]\ntext = \"Drink some water.\"\nprojects = [\"shop\"]\n",
    );
    let place = format!("{}:3", world.path(MINE).display());
    let _ = world
        .user_in(&shop.dir, &["open", "worker"])
        .ends_with(78)
        .error_says(&place)
        .error_says("~/");
    assert_eq!(world.session_names(), ["captain-shop"]);
    for command in [&["config", "list"][..], &["config", "get", "run.jobs"]] {
        let _ = world
            .user(command)
            .ends_with(78)
            .error_says("agents-army doctor config");
    }
    let _ = world.user(&["doctor", "config"]).ends_with(78).says(&place);
    // A session that fits does not hide the mistake.
    let fitting = world.user_in(&shop.dir, &["open", "captain"]);
    let _ = fitting.ends_with(78).error_says(&place);
    // The other commands work on.
    let _ = world.user(&["list"]).ok();
    let _ = world.user(&["focus", "captain-shop"]).ok();
}

// VERIFIES agents:session-gets-the-rules-of-its-rank
#[test]
fn a_text_that_no_argument_can_hold_opens_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let long = "Drink water. ".repeat(11_000);
    world.write(MINE, &format!("[drink-water]\ntext = \"{long}\"\n"));
    let _ = world
        .user_in(&shop.dir, &["open", "worker"])
        .refused()
        .error_says("the text of the rules");
    assert_eq!(world.session_names(), [] as [&str; 0]);
}

// VERIFIES agents:agents-stay-quiet
#[test]
fn the_rank_says_whether_an_agent_is_quiet() {
    let world = World::new();
    let shop = world.project("shop");
    let quiet = "--no-notifications";
    let is_quiet = |name: &str, rank: &str| {
        let agent = world.open(name, rank, &shop.dir);
        let words = agent.argv();
        let own = words.iter().position(|word| word == quiet);
        let end = words.iter().position(|word| word == "--").unwrap();
        assert!(own.is_none_or(|own| own < end), "{words:?}");
        own.is_some()
    };
    assert!(is_quiet("worker-one", "worker"));
    assert!(is_quiet("captain-shop", "captain"));
    assert!(!is_quiet("general", "general"));
    world.configure(
        "[ranks.worker]\nquiet = false\n\n\
         [projects.\"~/Projects/shop\".ranks.lieutenant]\nquiet = false\nargs = [\"--model=big\"]\n",
    );
    assert!(!is_quiet("worker-two", "worker"));
    assert!(!is_quiet("lieutenant-shop", "lieutenant"));
    let lieutenant = world.agent("lieutenant-shop");
    assert!(lieutenant.argv().iter().any(|word| word == "--model=big"));
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn only_a_general_that_runs_shows_with_a_mistake_in_a_rule_file() {
    let world = World::new();
    let mistake = "[drink-water]\nrank = [\"worker\"]\ntext = \"Drink some water.\"\n";
    let place = format!("{}:2", world.path(MINE).display());
    world.write(MINE, mistake);
    let _ = world.user(&[]).ends_with(78).error_says(&place);
    assert_eq!(world.session_names(), [] as [&str; 0]);

    world.write(MINE, "");
    let _ = world.open("general", "general", &world.path("~"));
    world.write(MINE, mistake);
    world.desktop.focus_the_browser();
    let shown = world.user(&[]).ok().says("general");
    let _ = shown.error_says("warning: ").error_says(&place);
    let front = world.terminal.front().unwrap().session;
    assert_eq!(front.as_deref(), Some("general"));
    let _ = world.user(&["open", "general"]).ends_with(78);
    assert_eq!(world.agents().len(), 1);
}
