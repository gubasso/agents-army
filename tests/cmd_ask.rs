//! The command `ask` of the real binary, with the file and the history of an item.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use support::{Agent, AgentProfile, Output, Project, World, never_within, wait_for};

const CONTEXT: [&str; 2] = ["--context", "Any word works."];

#[track_caller]
fn id_of(output: &Output) -> String {
    let id = output
        .stdout
        .strip_prefix("id=")
        .and_then(|id| id.strip_suffix('\n'));
    id.unwrap_or_else(|| panic!("no id alone in {output}"))
        .to_owned()
}

#[track_caller]
fn ask_openly(agent: &Agent, question: &str) -> String {
    let words = [&["ask", question, "--open"][..], &CONTEXT].concat();
    id_of(&agent.run(&words).ok())
}

/// A new question gets no id. The command and `doctor service` name the record of the
/// letter and the place that nobody can read, and the record stays as it is.
#[track_caller]
fn no_id_comes(world: &World, agent: &Agent, closed: &Path, highest: u64) {
    let counter = world.state_dir().join("questions/last-number");
    let before = std::fs::read(&counter).ok();
    let places = [&*counter, closed].map(|file| file.display().to_string());
    let count = world.pending().len();
    let words = [&["ask", "Which tree?", "--open"][..], &CONTEXT].concat();
    let refused = agent.run(&words).ends_with(1);
    let _ = refused.error_says(&places[0]).error_says(&places[1]);
    assert_eq!(world.pending().len(), count);
    assert_eq!(std::fs::read(&counter).ok(), before);
    let check = lost_question(world).unwrap();
    assert_eq!(check["result"], "failed");
    let [text, next] = ["text", "next"].map(|part| check[part].as_str().unwrap());
    assert!(places.iter().all(|place| text.contains(place)), "{text}");
    assert!(text.contains("can be higher"), "{text}");
    assert!(next.contains(&places[0]), "{next}");
    assert!(next.contains(&format!("is {highest}.")), "{next}");
}

/// The check of `doctor service` on the last number of the questions, where it is lost.
#[track_caller]
fn lost_question(world: &World) -> Option<Value> {
    let shown = world.user(&["doctor", "service", "--json"]).json();
    let checks = shown["checks"].as_array().unwrap().clone();
    let own = |one: &Value| one["text"].as_str().unwrap().contains("the letter `d`");
    checks.into_iter().find(own)
}

/// Wait until the history of the items has this many versions, and give each one
/// from the first on: its author, the e-mail address, its committer, its signature,
/// its encoding, and its title.
#[track_caller]
fn versions(world: &World, project: &Project, count: usize) -> Vec<String> {
    let items = world.state_dir().join("items");
    wait_for("versions of the items", || {
        if !items.join(".git/refs/heads/items").exists() {
            return None;
        }
        let form = "--format=%an|%ae|%cn|%G?|%e|%s";
        let log = project.git_in(&items, &["log", "--reverse", form]);
        let all: Vec<String> = log.lines().map(str::to_owned).collect();
        (all.len() >= count).then_some(all)
    })
}

// VERIFIES questions:question-carries-its-context
#[test]
fn a_question_is_an_item_with_a_file() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let words = [
        "ask",
        "Which door?",
        "--context",
        "-",
        "--option",
        "--left",
        "--option",
        "right",
        "--recommend",
        "2",
    ];
    let context = "The shop has two doors.\n## Options\nBoth work.\n";
    let id = id_of(&one.run_with_stdin(&words, context).ok());
    let items = world.pending();
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item["id"], *id);
    assert_eq!(item["kind"], "decision");
    assert_eq!(item["soldier"], "one");
    assert_eq!(item["box"], "inbox");
    assert!(
        item["title"].as_str().unwrap().contains("Which door?"),
        "{item}"
    );

    let folder = world.state_dir().join("items");
    let place = folder.join(format!("{id}.md"));
    let text = std::fs::read_to_string(&place).unwrap();
    let expected = format!(
        "# {id}: Which door?\n\n## Context\n\nThe shop has two doors.\n\\## Options\nBoth \
         work.\n\n## Options\n\n1. --left\n2. right (recommended)\n\n## Notes\n\n## Messages\n"
    );
    assert_eq!(text, expected);
    let mode = place.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");

    let _ = world.user(&["answer", &id, "1"]).ok();
    let text = std::fs::read_to_string(&place).unwrap();
    let start = expected.trim_end();
    let messages = text.strip_prefix(start).unwrap_or_else(|| panic!("{text}"));
    assert!(messages.contains("### user, "), "{messages}");
    assert!(messages.ends_with("\n\nanswer: 1, --left\n"), "{messages}");
}

// VERIFIES inbox:history-is-kept
#[test]
fn the_history_uses_nothing_of_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    let hook = "#!/bin/sh\ntouch \"$HOME/hook-ran\"\nexit 1\n";
    for name in [
        "pre-commit",
        "commit-msg",
        "post-commit",
        "reference-transaction",
    ] {
        let path = format!("~/hooks/{name}");
        world.write(&path, hook);
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(world.path(&path), mode).unwrap();
    }
    let hooks = world.path("~/hooks");
    world.write(
        "~/.gitconfig",
        &format!(
            "[user]\n\tname = Me\n\temail = me@example.com\n[commit]\n\tgpgSign = true\n[core]\n\
             \thooksPath = {}\n\tfsmonitor = {}\n[i18n]\n\tcommitEncoding = ISO-8859-1\n",
            hooks.display(),
            hooks.join("pre-commit").display()
        ),
    );
    let one = world.open("one", "captain", &shop.dir);
    let id = ask_openly(&one, "Which bird?");
    let _ = world.user(&["answer", &id, "a heron"]).ok();
    let all = versions(&world, &shop, 2);
    let expected = [
        format!("one||agents-army|N||{id}: a new question"),
        format!("user||agents-army|N||{id}: the answer of the user"),
    ];
    assert_eq!(all, expected);
    assert!(!world.path("~/hook-ran").exists());
    let items = world.state_dir().join("items");
    let file = format!("{id}.md");
    let first = shop.git_in(&items, &["show", &format!("items~1:{file}")]);
    assert!(!first.contains("a heron"), "{first}");
    assert_eq!(shop.git_in(&items, &["status", "--porcelain"]).trim(), "");
}

// VERIFIES inbox:history-is-kept
#[test]
fn a_crash_before_the_history_loses_no_version() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let tries = world.path("~/tries");
    let script = format!("echo x >> '{}'; exit 1", tries.display());
    world.install_shell_program("git", &script);
    let id = ask_openly(&one, "Which bird?");
    // The history stops no question and no answer.
    let _ = world.user(&["answer", &id, "a heron"]).ok();
    wait_for("try of git", || tries.exists().then_some(()));
    world.uninstall("git");
    world.install_host_tool("git");
    world.service.crash();
    let all = versions(&world, &shop, 2);
    assert_eq!(all.len(), 2);
    assert!(all[0].ends_with("a new question"), "{all:?}");
    assert!(all[1].ends_with("the answer of the user"), "{all:?}");
}

// VERIFIES program:missing-tool-is-named-first
#[test]
fn a_question_needs_git() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    world.uninstall("git");
    let words = [&["ask", "Which bird?", "--open"][..], &CONTEXT].concat();
    let _ = one.run(&words).refused().error_says("`git`");
    assert_eq!(world.pending(), [] as [Value; 0]);
    assert!(!world.state_dir().join("items").exists());
}

// VERIFIES questions:question-carries-its-context
#[test]
fn no_id_comes_two_times() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let two = world.open("two", "captain", &shop.dir);
    let words = [&["ask", "Which bird?", "--open"][..], &CONTEXT].concat();
    let calls: Vec<_> = (0..3)
        .flat_map(|_| [one.start(&words, ""), two.start(&words, "")])
        .collect();
    let all: Vec<String> = calls
        .into_iter()
        .map(|call| id_of(&call.wait().ok()))
        .collect();
    let mut ids: BTreeSet<String> = all.iter().cloned().collect();
    assert_eq!(ids.len(), 6, "{all:?}");
    world.service.crash();
    world.service.wait_until_ready();
    assert!(ids.insert(ask_openly(&one, "Which tree?")), "{ids:?}");
    // The number counts also where no record of it is left.
    let last = ids.len();
    let record = format!("questions/{last}.json");
    world.service.stop();
    std::fs::remove_file(world.state_dir().join(record)).unwrap();
    world.start_service();
    assert!(ids.insert(ask_openly(&one, "Which tree?")), "{ids:?}");
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_question_stops_only_itself() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let first = ask_openly(&one, "Which bird?");
    let second = ask_openly(&one, "Which tree?");
    world.service.stop();
    let folder = world.state_dir().join("questions");
    let record = folder.join(format!("{}.json", &first[1..]));
    let counter = folder.join("last-number");
    std::fs::write(&record, "{ half").unwrap();
    world.start_service();
    let all = world.pending();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0]["id"], *second);
    // The record of the letter works, so new ids come.
    let third = ask_openly(&one, "Which stone?");
    assert_eq!(third, "d3");
    let _ = world.user(&["answer", &second, "an oak"]).ok();
    let _ = world.user(&["answer", &first, "a heron"]).refused();
    // With the last number lost too, the text that is gone can name a higher one.
    world.service.stop();
    std::fs::write(&counter, "x").unwrap();
    world.start_service();
    no_id_comes(&world, &one, &record, 3);
    // Each other letter works on.
    let _ = world.user(&["answer", &third, "a flint"]).ok();
    assert_eq!(std::fs::read_to_string(&record).unwrap(), "{ half");
    // A new id comes with no restart, after a person moved the damaged file.
    std::fs::rename(&record, world.path("~/half.json")).unwrap();
    let fourth = ask_openly(&one, "Which cloud?");
    assert_eq!(fourth, "d4");
    assert_eq!(lost_question(&world), None);
    // The damaged number keeps its text under another name, and the log names both.
    let aside = folder.join("last-number.damaged-1");
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "x");
    assert_eq!(
        std::fs::read_to_string(&counter).unwrap(),
        format!("{}\n", &fourth[1..])
    );
    let log = std::fs::read_to_string(world.state_dir().join("log/service.log")).unwrap();
    let names =
        |line: &&str| [&counter, &aside].map(|one| line.contains(&format!("`{}`", one.display())));
    assert!(log.lines().any(|line| names(&line) == [true; 2]), "{log}");
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_cut_number_file_is_a_damaged_one() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let folder = world.state_dir().join("questions");
    let counter = folder.join("last-number");
    std::fs::write(&counter, "119\n").unwrap();
    assert_eq!(ask_openly(&one, "Which bird?"), "d120");
    let whole = std::fs::read_to_string(&counter).unwrap();
    assert_eq!(whole, "120\n");
    for length in 0..whole.len() {
        std::fs::write(&counter, &whole[..length]).unwrap();
        let id = ask_openly(&one, "Which tree?");
        assert_eq!(id, format!("d{}", 121 + length));
        let aside = folder.join(format!("last-number.damaged-{}", length + 1));
        assert_eq!(std::fs::read_to_string(aside).unwrap(), whole[..length]);
    }
}

/// Take the last numbers away while no service runs, and start it again after `change`.
fn lose_the_last_question(world: &World, change: impl FnOnce(&Path)) {
    world.service.stop();
    let state = world.state_dir();
    let counter = state.join("questions/last-number");
    std::fs::remove_file(&counter).unwrap_or_default();
    change(&state);
    world.start_service();
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_lost_number_is_above_each_id_that_something_names() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let ask = || ask_openly(&one, "Which bird?");
    let _ = ask();
    assert_eq!(ask(), "d2");
    let _ = versions(&world, &shop, 2);
    // Only the history knows both questions now.
    lose_the_last_question(&world, |state| {
        for number in 1..=2 {
            let record = state.join(format!("questions/{number}.json"));
            std::fs::remove_file(record).unwrap();
            std::fs::remove_file(state.join(format!("items/d{number}.md"))).unwrap();
        }
    });
    assert_eq!(ask(), "d3");
    // A version that waits for its place in the history, with an escape before the id.
    // The first text is right JSON, but no version.
    let version = world.state_dir().join("item-versions/77.json");
    lose_the_last_question(&world, |_| {
        std::fs::write(&version, r#"{"what":"a\nd20"}"#).unwrap();
    });
    no_id_comes(&world, &one, &version, 20);
    let whole =
        r#"{"id":"d9","content":null,"by":"one","at":"2026-12-29T10:00:00Z","what":"a\nd20"}"#;
    std::fs::write(&version, whole).unwrap();
    assert_eq!(ask(), "d21");
    lose_the_last_question(&world, |state| {
        std::fs::write(state.join("items/d30.md"), "").unwrap();
    });
    assert_eq!(ask(), "d31");
    // The name of a damaged record counts for the highest number.
    let record = world.state_dir().join("questions/40.json");
    lose_the_last_question(&world, |state| {
        std::fs::write(&record, "{ half").unwrap();
        std::fs::write(state.join("questions/last-number"), "-1").unwrap();
        std::fs::write(state.join("questions/last-number.damaged-1"), "x").unwrap();
    });
    no_id_comes(&world, &one, &record, 40);
    // A person repairs it. Then the damaged last number gets a free name.
    std::fs::copy(record.with_file_name("31.json"), &record).unwrap();
    assert_eq!(ask(), "d41");
    let aside = |number: u8| {
        let file = world.state_dir().join("questions");
        std::fs::read_to_string(file.join(format!("last-number.damaged-{number}"))).unwrap()
    };
    assert_eq!((&*aside(1), &*aside(2)), ("x", "-1"));
    let _ = world
        .user(&["message", "one", "info: look at d50, not at d60x"])
        .ok();
    // The record goes away while the service runs.
    std::fs::remove_file(world.state_dir().join("questions/last-number")).unwrap();
    assert_eq!(ask(), "d51");
}

// VERIFIES service:damaged-file-stops-only-itself
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn with_a_closed_place_no_question_gets_an_id() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let first = ask_openly(&one, "Which bird?");
    let state = world.state_dir();
    let (closed, counter) = (
        state.join("questions/7.json"),
        state.join("questions/last-number"),
    );
    lose_the_last_question(&world, |_| {
        std::fs::create_dir(&closed).unwrap();
        std::fs::write(&counter, "x").unwrap();
    });
    no_id_comes(&world, &one, &closed, 7);
    // Each item that exists, and each other letter, works on.
    let _ = world.user(&["answer", &first, "a heron"]).ok();
    let _ = world.user(&["message", "one", "info: it works"]).ok();
    // The user can write the number.
    std::fs::write(&counter, "9\n").unwrap();
    assert_eq!(lost_question(&world), None);
    assert_eq!(ask_openly(&one, "Which tree?"), "d10");
}

// VERIFIES service:damaged-file-stops-only-itself
// VERIFIES program:wait-says-what-it-waits-for
#[test]
fn only_who_needs_an_id_waits_for_a_long_look() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let _ = ask_openly(&one, "Which bird?");
    let _ = versions(&world, &shop, 1);
    let git = std::fs::canonicalize(world.path("~").with_file_name("bin").join("git")).unwrap();
    let gate = world.path("~/gate");
    let made = std::process::Command::new("mkfifo").arg(&gate).status();
    assert!(made.unwrap().success());
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in *batch-check*) read -r word < '{}' ;; esac\nexec '{}' \"$@\"\n",
        gate.display(),
        git.display()
    );
    world.install_shell_program("git", &script);
    lose_the_last_question(&world, |_| {});
    let words = [&["ask", "Which tree?", "--open"][..], &CONTEXT].concat();
    let asking = one.start(&words, "");
    never_within(Duration::from_secs(3), "the end of the question", || {
        asking.ended().then_some(())
    });
    let shown = world.user(&["doctor", "service"]).ends_with(1);
    let shown = shown.says("the program looks for it now");
    let _ = shown.says("No look for the highest number ended yet.");
    let _ = world.user(&["message", "one", "info: it works"]).ok();
    // The version of the answer waits for the look, and the answer does not.
    let _ = world.user(&["answer", "d1", "a heron"]).ok();
    let words = ["task", "add", "north", "--summary", "x", "--order", "x"];
    let _ = one.run(&[&words[..], &["--done-when", "x"]].concat()).ok();
    std::fs::write(&gate, "go\n").unwrap();
    let asked = asking.wait().ok().error_says("the letter `d`");
    assert_eq!(id_of(&asked), "d2");
    let _ = versions(&world, &shop, 3);
}

// VERIFIES questions:question-carries-its-context
#[test]
fn a_question_with_a_missing_part_asks_nobody() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let options = ["--option", "left", "--option", "right"];
    let open = ["--open"];
    for (words, missing) in [
        (&["Which door?"][..], "--context"),
        (&["Which door?", "--context", "Two."], "--open"),
        (
            &["Which door?", "--context", "Two.", "--option", "left"],
            "--option",
        ),
        (&["Which door?", "--context", " ", "--open"], "--context"),
        (&["--context", "Two.", "--open"], "QUESTION"),
        (&["", "--context", "Two.", "--open"], "question"),
        (&["a\nb", "--context", "Two.", "--open"], "one line"),
        (
            &[
                "Which door?",
                "--context",
                "Two.",
                "--open",
                "--recommend",
                "1",
            ],
            "--recommend",
        ),
    ] {
        let words = [&["ask"], words].concat();
        let _ = one.run(&words).ends_with(2).says(missing);
    }
    let words = [&["ask", "Which door?", "--context", "-"][..], &open].concat();
    let _ = one.run_with_stdin(&words, "").ends_with(2).says("context");
    // The answer goes to a soldier, so the user asks nobody.
    let words = [&["ask", "Which door?"][..], &CONTEXT, &options].concat();
    let _ = world.user(&words).refused();
    assert_eq!(world.pending(), [] as [Value; 0]);
}

// VERIFIES questions:question-carries-its-context
#[test]
fn an_agent_without_its_rank_asks_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let words = [&["ask", "Which way?", "--open"][..], &CONTEXT].concat();
    let _ = world.user_in(&shop.dir, &words).refused();
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let name = world.unknown_soldier(&shop.dir);
    let _ = agent
        .run(&words)
        .refused()
        .error_says(&format!("agents-army adopt {name}"));
    assert_eq!(world.pending(), [] as [Value; 0]);
}

// VERIFIES questions:authorization-names-one-action
#[test]
fn an_authorization_names_the_action_and_the_reason() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let authorize = |words: &[&str]| captain.run(&[&["ask", "--authorize"], words].concat());
    for (action, title) in [
        (
            "retire captain-shop",
            "Can `captain-shop` retire `captain-shop`, which stands under `general`?",
        ),
        (
            "restart general",
            "Can `captain-shop` restart `general`, which stands under `user`?",
        ),
        (
            "adopt captain-shop captain user",
            "Can `captain-shop` adopt `captain-shop` as `captain` under `user` with the agent \
             `claude`?",
        ),
        (
            "promote captain-shop colonel general",
            "Can `captain-shop` promote `captain-shop` to `colonel` under `general`?",
        ),
        (
            "move captain-shop user",
            "Can `captain-shop` move `captain-shop` to the superior `user`?",
        ),
    ] {
        let id = id_of(&authorize(&[action, "Can it?", "--context", "The shop closed."]).ok());
        let items = world.pending();
        let item = items.iter().find(|item| item["id"] == *id).unwrap();
        assert!(item["title"].as_str().unwrap().contains(title), "{item}");
        let file = world.state_dir().join(format!("items/{id}.md"));
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.contains("\n\nCan it?\n\nThe shop closed.\n"), "{text}");
        assert!(text.contains("\n1. yes\n2. no\n"), "{text}");
    }
    let count = world.pending().len();
    for wrong in [
        "",
        "retire",
        "praise general",
        "move general",
        "adopt general king user",
    ] {
        let _ = authorize(&[wrong]).ends_with(2).says("retire <soldier>");
    }
    for wrong in [&["--open"][..], &["--recommend", "1"], &["--option", "a"]] {
        let words = [&["retire general"], wrong].concat();
        let _ = authorize(&words).ends_with(2);
    }
    let _ = authorize(&["retire captain-shpo"])
        .refused()
        .says("captain-shop");
    let _ = authorize(&["move captain-shop genera"])
        .refused()
        .says("general");
    // No soldier can have such a name.
    for wrong in ["retire A_b", "move captain-shop A_b", "restart ../x"] {
        let _ = authorize(&[wrong]).ends_with(2).error_says("`a-z`");
    }
    assert_eq!(world.pending().len(), count);
}

// VERIFIES questions:authorization-names-one-action
#[test]
fn an_authorized_adoption_names_its_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    agent.wait_until_idle();
    // Before its first turn, two profiles fit the agent.
    agent.start_turn("Hello.");
    agent.end_turn();
    let name = world.unknown_soldier(&shop.dir);
    let adopt = |more: &str| {
        let action = format!("adopt {name} worker general{more}");
        general.run(&["ask", "--authorize", &action])
    };
    let names = |output: &Output, parts: &[&str]| {
        let file = format!("items/{}.md", id_of(output));
        let text = std::fs::read_to_string(world.state_dir().join(file)).unwrap();
        let dir = shop.dir.to_string_lossy();
        for part in [&[&*dir], parts].concat() {
            assert!(text.contains(&format!("`{part}`")), "no {part} in {text}");
        }
    };
    names(&adopt("").ok(), &["claude"]);
    names(&adopt(" claude").ok(), &["claude"]);

    // Two entries fit, so the action has to name one of them.
    world.enable_agent("claude-safe", &["env", "claude"], "claude");
    let refusal = adopt("").refused().error_says("`claude`");
    let _ = refusal.error_says("`claude-safe` with the command `env claude`");
    names(&adopt(" claude-safe").ok(), &["claude-safe", "env claude"]);
    world.install_agent(&AgentProfile::new("pi"));
    let _ = adopt(" pi").refused().error_says("`claude-safe`");
    // No agent can have such an id.
    for wrong in ["A_b", "../x"] {
        let _ = adopt(&format!(" {wrong}"))
            .ends_with(2)
            .error_says(&format!("`{wrong}`"));
    }

    // No entry has the profile of this agent.
    world.disable_agent("claude");
    world.disable_agent("claude-safe");
    let _ = adopt("").refused().error_says("`agents.list`");
    let _ = adopt(" claude").refused();
    for wrong in ["[agents]\nlist = 4\n", "[agents\n"] {
        world.write("~/.config/agents-army/config.toml", wrong);
        let refusal = adopt("").ends_with(78).error_says("doctor config");
        let _ = refusal.error_says("config.toml:");
    }
}

/// Outside the chain, a promotion does the same as an adoption.
// VERIFIES questions:authorization-names-one-action
#[test]
fn an_authorization_names_who_had_the_conversation() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    captain.start_turn("Hello.");
    captain.end_turn();
    world.wait_for_soldier("captain-shop", "state", "idle");
    // The user goes on with this conversation in a second terminal.
    let old = captain.conversation();
    let resume = format!("--resume={old}");
    let by_hand = world.in_lark(&shop.dir, &["claude", &resume]);
    let by_hand = world.agent_on(by_hand.main());
    by_hand.wait_until_idle();
    by_hand.start_turn("Hello.");
    by_hand.end_turn();
    let name = world.unknown_soldier(&shop.dir);
    let authorize = |verb: &str| {
        let action = format!("{verb} {name} worker general");
        general.run(&["ask", "--authorize", &action])
    };
    let title = |output: &Output| {
        let id = id_of(output);
        let items = world.pending();
        let item = items.iter().find(|item| item["id"] == *id).unwrap();
        item["title"].as_str().unwrap().to_owned()
    };
    let end = "with the agent `claude`, in the conversation that `captain-shop` has or had?";
    for verb in ["adopt", "promote"] {
        let title = title(&authorize(verb).ok());
        assert!(title.contains(end), "{title}");
    }
    let _ = captain.run_with_stdin(&["event", "started"], "{\"session_id\": \"new-1\"}");
    assert_eq!(world.soldier("captain-shop")["conversation"], "new-1");
    // It had the conversation before.
    let had = title(&authorize("promote").ok());
    assert!(had.contains(end), "{had}");

    // The user goes on with it in a third terminal too.
    let third = world.agent_on(world.in_lark(&shop.dir, &["claude", &resume]).main());
    third.wait_until_idle();
    third.start_turn("Hello.");
    third.end_turn();
    let both = title(&authorize("promote").ok());
    let soldiers = world.soldiers();
    let other = soldiers
        .iter()
        .find(|one| one["rank"].is_null() && one["name"] != *name && one["conversation"] == *old);
    let other = other.unwrap()["name"].as_str().unwrap();
    assert!(both.contains("`captain-shop`"), "{both}");
    assert!(both.contains(&format!("`{other}`")), "{both}");
    let _ = third
        .run_with_stdin(&["event", "started"], "{\"session_id\": \"new-2\"}")
        .ok();
    let earlier = title(&authorize("promote").ok());
    assert!(earlier.contains(&format!("`{other}`")), "{earlier}");
    third.end();
    wait_for("end of the third one", || {
        (!world.soldier_names().iter().any(|one| one == other)).then_some(())
    });

    let ended = title(&authorize("promote").ok());
    let both = "that `captain-shop`, an agent that you started by hand, which ended, has or had?";
    assert!(ended.contains(both), "{ended}");
    assert!(!ended.contains(other), "{ended}");

    // Only an adoption can name one of two agents.
    world.enable_agent("claude-safe", &["env", "claude"], "claude");
    let refused = authorize("promote").refused();
    let refused = refused.error_says("`claude-safe`");
    let _ = refused.error_says(&format!("adopt {name} <rank> <superior> <agent>"));
    let inside = general.run(&["ask", "--authorize", "promote captain-shop colonel general"]);
    let inside = title(&inside.ok());
    assert!(!inside.contains("agent"), "{inside}");
}

// VERIFIES questions:authorization-names-one-action
#[test]
fn an_adoption_between_two_profiles_needs_the_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let heron = AgentProfile::new("heron").without_its_settings();
    world.install_agent(&heron);
    let _agent = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let name = world.unknown_soldier(&shop.dir);
    let adopt = |more: &str| {
        let action = format!("adopt {name} worker general{more}");
        general.run(&["ask", "--authorize", &action])
    };
    let _ = adopt("").ok();
    // The process can be this agent too, and only the other one has an entry.
    let finch = AgentProfile::new("finch").process(&["heron"]);
    world.install_disabled_agent(&finch);
    let _ = adopt("").refused().error_says("`heron`");
    let _ = adopt(" heron").ok();
}
