//! The command `whoami` of the real binary.

#![allow(clippy::unwrap_used)]

use std::fs;

#[path = "support/support.rs"]
mod support;

use serde_json::{Value, json};
use support::{BRIEF, World};

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_session_sees_its_own_entry() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let me = worker.run(&["whoami", "--json"]).ok().json();
    assert_eq!(me["session"], world.session("worker-login"));
    let text = worker.run(&["whoami"]).ok().stdout;
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[..3],
        [
            "name\tworker-login",
            "rank\tworker",
            "superior\tcaptain-shop"
        ]
    );
    assert!(lines.contains(&format!("folder\t{}", shop.dir.display()).as_str()));
    // The user is no session.
    let _ = world
        .user(&["whoami"])
        .refused()
        .error_says("agents-army list");
}

// VERIFIES agents:session-gets-the-rules-of-its-rank
#[test]
fn a_session_sees_the_rules_that_its_agent_got() {
    let world = World::new();
    let shop = world.project("shop");
    let file = "~/.config/agents-army/rules/mine.toml";
    world.write(
        file,
        "[drink-water]\ntext = \"Drink some water.\"\nprojects = [\"~/Projects/shop\"]\n\n\
         [name-stays]\noff = true\n",
    );
    let worker = world.open("one", "worker", &shop.dir);
    let general = world.open("general", "general", &shop.dir);
    let rules = worker.run(&["whoami", "--rules"]).ok().stdout;
    assert_eq!(rules, worker.rules());
    assert!(rules.contains("drink-water: Drink some water.\n"));
    assert!(rules.contains("worker-does-one-order: "));
    assert!(!rules.contains("name-stays"));
    let rules = general.run(&["whoami", "--rules"]).ok();
    let _ = rules
        .never_says("drink-water")
        .says("captain-for-a-project");
    // What changes later changes nothing that the agent got.
    let before = worker.rules();
    for later in [
        "[drink-water]\ntext = \"Drink some tea.\"\n",
        "[name-stays]\noff = 1\n",
    ] {
        world.write(file, later);
        let rules = worker.run(&["whoami", "--rules"]).ok();
        assert_eq!(rules.stdout, before);
        assert_eq!(rules.stderr, "");
    }
    // The configuration of a new session has a mistake, and this one goes on.
    world.configure("[run\n");
    let _ = worker.run(&["whoami", "--rules"]).ok().says("drink-water");
}

// VERIFIES agents:session-gets-the-rules-of-its-rank
#[test]
fn a_kept_rule_has_its_source() {
    let world = World::new();
    let shop = world.project("shop");
    let file = "~/.config/agents-army/rules/mine.toml";
    world.write(file, "[drink-water]\ntext = \"Drink some water.\"\n");
    let worker = world.open("one", "worker", &shop.dir);
    world.write(file, "");
    let me = worker.run(&["whoami", "--rules", "--json"]).ok().json();
    assert_eq!(me["session"]["name"], "one");
    assert_eq!(me["order"], Value::Null);
    let rules = me["rules"].as_array().unwrap();
    let own = |name: &str| rules.iter().find(|rule| rule["name"] == name).unwrap();
    let source = world.path(file).display().to_string();
    let expected = json!({
        "name": "drink-water", "text": "Drink some water.", "source": source,
    });
    assert_eq!(*own("drink-water"), expected);
    assert_eq!(own("name-stays")["source"], "shipped");
    // Only the option adds them.
    let me = worker.run(&["whoami", "--json"]).ok().json();
    assert_eq!(me.get("rules"), None);
}

// VERIFIES sessions:brief-is-the-first-message
#[test]
fn a_session_sees_the_order_of_its_brief() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let me = captain.run(&["whoami", "--json"]).ok().json();
    assert_eq!(me.get("order"), Some(&Value::Null));
    let text = captain.run(&["whoami"]).ok().stdout;
    assert!(text.ends_with("\norder\t-\n"), "{text}");

    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let me = worker.run(&["whoami", "--json"]).ok().json();
    assert_eq!(me["order"], BRIEF);
    let text = worker.run(&["whoami"]).ok().stdout;
    assert!(
        text.ends_with(&format!("\n\nThe order:\n\n{BRIEF}")),
        "{text}"
    );
}

// VERIFIES inbox:text-is-shown-safely
#[test]
fn json_holds_no_control_character() {
    let world = World::new();
    let shop = world.project("shop");
    let sign = "\u{7f}\u{80}\u{9b}2J\u{9f}";
    let escaped = r"\u007f\u0080\u009b2J\u009f";
    let text = format!("Drink {escaped} some water.");
    world.write(
        "~/.config/agents-army/rules/mine.toml",
        &format!("[drink-water]\ntext = \"{text}\"\n"),
    );
    let brief = BRIEF.replace("Do the work.", &format!("Do {sign} the work."));
    let dir = shop.dir.display().to_string();
    let words = ["open", "worker", &dir, "--name", "one", "--brief", "-"];
    let _ = world.command(&words).stdin(&brief).run().ok();
    let worker = world.agent("one");
    let whoami = worker.run(&["whoami", "--rules", "--json"]).ok();
    let rules = world.user(&["rules", "show", "worker", "--json"]).ok();
    for output in [&whoami, &rules] {
        let line = output.stdout.trim_end_matches('\n');
        assert!(!line.contains(char::is_control), "{line:?}");
        assert!(line.contains(escaped), "{line}");
        let json = output.json();
        let mut rules = json["rules"].as_array().unwrap().iter();
        let own = rules.find(|rule| rule["name"] == "drink-water").unwrap();
        assert_eq!(own["text"], format!("Drink {sign} some water."));
    }
    assert_eq!(whoami.json()["order"], brief);
}

// VERIFIES agents:session-gets-the-rules-of-its-rank
#[test]
fn a_record_with_no_order_and_no_rules_says_so() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("one", "worker", &shop.dir);
    let folders = fs::read_dir(world.state_dir().join("sessions")).unwrap();
    let folders: Vec<_> = folders.map(|entry| entry.unwrap().path()).collect();
    assert_eq!(folders.len(), 1);
    let file = folders[0].join("session.json");
    let mut record: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let kept = record.as_object_mut().unwrap().remove("instructions");
    assert!(kept.is_some());
    fs::write(&file, record.to_string()).unwrap();

    // It is no session without an order, so the program tells the difference.
    let me = worker.run(&["whoami", "--json"]).ok();
    let me = me.error_says("The order is not known").json();
    assert_eq!(me["session"]["name"], "one");
    assert_eq!(me.get("order"), Some(&Value::Null));
    // The rules of now are perhaps not the ones that it got.
    for more in [&["--rules"][..], &["--rules", "--json"]] {
        let words = [&["whoami"][..], more].concat();
        let _ = worker
            .run(&words)
            .ends_with(1)
            .error_says("agents-army rules show worker");
    }
}
