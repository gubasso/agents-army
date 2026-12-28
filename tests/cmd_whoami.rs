//! The command `whoami` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use support::World;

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
    // A mistake that came later hides no other rule.
    world.write(file, "[name-stays]\noff = 1\n");
    let rules = worker.run(&["whoami", "--rules"]).ok();
    let _ = rules.error_says(":2").says("name-stays");
}
