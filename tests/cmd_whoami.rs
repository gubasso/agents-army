//! The command `whoami` of the real binary.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

#[path = "support/support.rs"]
mod support;

use serde_json::{Value, json};
use support::{BRIEF, Pty, WIDE, World};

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

// VERIFIES chain:caller-is-session-or-user
#[test]
fn an_agent_on_the_socket_of_the_user_sees_its_own_entry() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let lost = world.open("lost", "worker", &blog.dir);
    // The session leaves the records, and its agent runs on.
    fs::remove_dir_all(world.state_dir().join("sessions")).unwrap();
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    let without = ["env", "-u", "AGENTS_ARMY_SOCKET", "agents-army", "whoami"];
    let json = [&without[..], &["--json"]].concat();

    let me = worker.run_program(&json).ok().json();
    assert_eq!(me["session"], world.session("worker-login"));
    assert_eq!(me["order"], BRIEF);
    for (agent, dir) in [(&by_hand, &shop.dir), (&lost, &blog.dir)] {
        let name = world.unknown_session(dir);
        let output = agent.run_program(&json).ok();
        assert_eq!(output.stderr, "");
        let me = output.json();
        assert_eq!(me["session"], world.session(&name));
        assert_eq!(me["session"]["rank"], Value::Null);
        assert_eq!(me.get("order"), Some(&Value::Null));
        let text = agent.run_program(&without).ok().stdout;
        let start = format!("name\t{name}\nrank\t-\nsuperior\tuser\n");
        assert!(text.starts_with(&start), "{text}");
        assert!(text.ends_with("\norder\t-\n"), "{text}");
        // Nobody knows which rules it got.
        let rules = [&without[..], &["--rules"]].concat();
        let _ = agent.run_program(&rules).refused().error_says(&name);
    }
    // The user in a terminal is no agent.
    let terminal = world.in_terminal(&["agents-army", "whoami"]);
    assert_eq!(terminal.wait_for_the_end(), 1);
    let _ = terminal.shows("the user is no session");
}

/// The user removes the variable in a shell that started with it, and runs the program
/// there.
fn in_a_shell_that_had(world: &World, dir: &Path, socket: &str, args: &[&str], code: i32) -> Pty {
    // The shell stays above the program.
    let line = "unset AGENTS_ARMY_SOCKET\nagents-army \"$@\"\ncode=$?\nexit $code";
    let words = [&["bash", "-c", line, "bash"], args].concat();
    let variable = [("AGENTS_ARMY_SOCKET", socket)];
    let terminal = world.in_terminal_with(&words, dir, WIDE, &variable);
    assert_eq!(terminal.wait_for_the_end(), code, "{args:?}");
    terminal
}

// VERIFIES chain:caller-is-session-or-user
#[test]
fn the_user_in_a_shell_of_a_session_is_the_user() {
    let world = World::new();
    world.configure("[places]\ndesktop = \"roost\"\n");
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "captain", &shop.dir);
    let socket = one.env("AGENTS_ARMY_SOCKET").unwrap();
    for state in ["idle", "ended"] {
        if state == "ended" {
            one.end();
        }
        world.wait_for_session("one", "state", state);
        let run = |args: &[&str], code| in_a_shell_that_had(&world, &shop.dir, socket, args, code);

        world.desktop.focus_the_browser();
        let _ = run(&["focus", "two"], 0);
        let window = world.terminal.tab_of("two").desktop_window;
        assert_eq!(world.desktop.focus(), window, "{state}");

        let name = format!("low-{state}");
        let _ = run(&["open", "worker", "--new", "--tab", "--name", &name], 0);
        assert_eq!(world.session(&name)["superior"], "user", "{state}");

        let id = two.ask("Which way?");
        let _ = run(&["answer", &id, "1"], 0);
        let answer = format!("[answer to {id} from the user]");
        let _ = two.wait_for_message(&answer);

        let _ = run(&["whoami"], 1).shows("the user is no session");
    }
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
        text.ends_with(&format!(
            "\n\nThe order:\n\n> {}\n",
            BRIEF.trim_end().replace('\n', "\n> ")
        )),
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
