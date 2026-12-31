//! The command `event` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::Value;
use support::{AgentProfile, WIDE, Wait, Way, World, never_within, wait_for, wait_up_to};

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn the_events_of_an_agent_give_its_state() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("worker-shop", "worker", &shop.dir);
    let state = |state: &str| world.wait_for_soldier("worker-shop", "state", state);
    agent.start_turn("Look at the cart.");
    state("working");
    agent.end_turn();
    state("idle");
    agent.end();
    state("ended");
}

/// The user stops the turn with a key.
// VERIFIES closing:close-waits-for-the-turn
#[test]
fn an_interrupt_ends_the_turn_and_gets_no_text() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Look at the cart.");
    world.wait_for_soldier("one", "state", "working");
    let _ = world.user(&["message", "one", "Look at the shelf."]).ok();
    let output = agent.run_with_stdin(&["event", "interrupted"], "{}").ok();
    assert_eq!((&*output.stdout, &*output.stderr), ("", ""));
    assert_eq!(world.soldier("one")["state"], "idle");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_agent_that_tells_no_turns_has_no_known_state() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("robin").without("turn_ended"));
    let words = ["open", "worker", "--agent=robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("worker-shop", "state", "unknown");
    let agent = world.agent("worker-shop");
    agent.start_turn("Look at the cart.");
    assert_eq!(world.soldier("worker-shop")["state"], "unknown");
    // Its end is an event of its own.
    agent.end();
    world.wait_for_soldier("worker-shop", "state", "ended");
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_event_changes_only_the_soldier_of_its_socket() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &world.project("blog").dir);
    let text = format!(
        "{{\"session_id\": \"{}\", \"name\": \"two\"}}",
        two.conversation()
    );
    let output = one.run_with_stdin(&["event", "prompt"], &text).ok();
    assert_eq!(output.stdout, "");
    world.wait_for_soldier("one", "state", "working");
    assert_eq!(world.soldier("two")["state"], "idle");
    // A text that nobody can read still counts as the event.
    let _ = one.run_with_stdin(&["event", "turn_ended"], "no JSON").ok();
    world.wait_for_soldier("one", "state", "idle");
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn only_a_new_conversation_becomes_the_own_one() {
    let world = World::new();
    let shop = world.project("shop");
    let folder = "~/.claude/sessions";
    // The user began it before in an agent outside the program.
    let old = format!("{folder}/old-1.jsonl");
    world.write(&old, "{}\n");
    let agent = world.open("one", "worker", &shop.dir);
    let own = agent.conversation();
    fs::write(world.path(&old), "{}\n{}\n").unwrap();
    // Nobody can tell the age of a file behind a link.
    symlink("old-1.jsonl", world.path(&format!("{folder}/link-1.jsonl"))).unwrap();
    let send = |event: &str, id: &str| {
        let text = serde_json::json!({ "session_id": id }).to_string();
        agent.run_with_stdin(&["event", event], &text).ok()
    };
    let keeps_its_own = |output: &support::Output, reason: &str| {
        assert_eq!(output.stderr.lines().count(), 1, "{output}");
        assert!(output.stderr.contains(reason), "no `{reason}` in {output}");
        assert_eq!(world.soldier("one")["conversation"], own);
    };
    for id in ["old-1", "link-1"] {
        let adopt = format!("agents-army adopt --conversation {id} ");
        keeps_its_own(&send("started", id), &adopt);
        // Everything else in the event counts.
        for (event, state) in [("prompt", "working"), ("turn_ended", "idle")] {
            keeps_its_own(&send(event, id), &adopt);
            assert_eq!(world.soldier("one")["state"], state);
        }
    }
    keeps_its_own(&send("started", "../one"), "`../one` is no id");

    // One with no file yet is new, and so is one whose file is new.
    world.write(&format!("{folder}/new-2.jsonl"), "{}\n");
    for id in ["new-1", "new-2", &own] {
        assert_eq!(send("started", id).stderr, "");
        assert_eq!(world.soldier("one")["conversation"], *id);
    }
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_conversation_of_another_soldier_stays_there() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &world.project("blog").dir);
    let (own, first) = (one.conversation(), two.conversation());
    let send = |event: &str, id: &str| {
        let text = serde_json::json!({ "session_id": id }).to_string();
        one.run_with_stdin(&["event", event], &text).ok()
    };
    let text = "{\"session_id\": \"later-1\"}";
    let _ = two.run_with_stdin(&["event", "started"], text).ok();
    for state in ["idle", "ended"] {
        if state == "ended" {
            two.end();
        }
        world.wait_for_soldier("two", "state", state);
        // The earlier one of the other soldier is not free either.
        for id in [&*first, "later-1"] {
            for (event, state) in [("prompt", "working"), ("turn_ended", "idle")] {
                let _ = send(event, id).error_says("agents-army resume two");
                let soldier = world.soldier("one");
                assert_eq!(soldier["conversation"], own);
                assert_eq!(soldier["state"], state);
            }
        }
    }
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_conversation_of_an_agent_of_the_user_stays_there() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let own = one.conversation();
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    // The file of a conversation tells which of two profiles counts.
    by_hand.start_turn("Hello.");
    by_hand.end_turn();
    world.write("~/.claude/sessions/later-1.jsonl", "{}\n");
    let name = world.unknown_soldier(&shop.dir);
    let has = |id: &str| {
        let soldiers = world.soldiers();
        let mut all = soldiers.iter();
        all.find(|one| one["name"] == *name).unwrap()["conversation"] == id
    };
    let send = |agent: &support::Agent, id: &str| {
        let text = serde_json::json!({ "session_id": id }).to_string();
        agent.run_with_stdin(&["event", "started"], &text).ok()
    };
    let first = by_hand.conversation();
    // Its own events give it each conversation, and the last one is the present one.
    let steps = [
        (&*first, &[&*first][..]),
        ("later-1", &[&*first, "later-1"]),
        (&*first, &[&*first, "later-1"]),
        ("later-1", &[&*first, "later-1"]),
    ];
    for (id, taken) in steps {
        assert_eq!(send(&by_hand, id).stderr, "");
        assert!(has(id), "{id}");
        // An earlier one is not free either.
        for taken in taken {
            let refused = send(&one, taken);
            assert_eq!(refused.stderr.lines().count(), 1, "{refused}");
            let focus = format!("agents-army focus {name}");
            let adopt = format!("agents-army adopt --conversation {taken} ");
            let is_in_it = *taken == id;
            assert_eq!(refused.stderr.contains(&focus), is_in_it, "{refused}");
            assert_eq!(refused.stderr.contains(&adopt), !is_in_it, "{refused}");
            let had = "an agent that you started by hand had it";
            assert_eq!(refused.stderr.contains(had), !is_in_it, "{refused}");
            assert_eq!(refused.stderr.contains(&name), is_in_it, "{refused}");
            assert_eq!(world.soldier("one")["conversation"], own);
        }
        assert!(has(id), "{id}");
    }
    // One of two agents runs with it now.
    let second = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    second.wait_until_idle();
    let names = world.soldier_names();
    let is_new = |one: &&String| **one != name && *one != "one";
    let other = names.iter().find(is_new).unwrap();
    assert_eq!(send(&second, &first).stderr, "");
    let _ = send(&one, &first).error_says(&format!("agents-army focus {other}"));
    // No command looks at the agents between the end and the event.
    second.end();
    by_hand.end();
    let is_kept = || {
        for id in [&*first, "later-1"] {
            let refused = send(&one, id);
            assert_eq!(refused.stderr.lines().count(), 1, "{refused}");
            let ended = "belongs to an agent that you started by hand, which ended. ";
            let refused = refused.error_says(ended);
            let _ = refused.error_says(&format!("agents-army adopt --conversation {id} "));
            assert_eq!(world.soldier("one")["conversation"], own);
        }
    };
    is_kept();
    world.service.stop();
    world.start_service();
    is_kept();
}

/// An event of this agent that names a conversation. The result is its stderr.
fn told(agent: &support::Agent, event: &str, id: &str) -> String {
    let text = serde_json::json!({ "session_id": id }).to_string();
    agent.run_with_stdin(&["event", event], &text).ok().stderr
}

/// The text and the next step of each note about a conversation.
fn notes(world: &World) -> Vec<(String, String)> {
    let shown = world.user(&["doctor", "service", "--json"]).json();
    let all = shown["checks"].as_array().unwrap().iter();
    let own = all.filter(|one| one["check"] == "conversation");
    let own = own.map(|one| {
        assert_eq!(
            (&one["category"], &one["result"]),
            (&"service".into(), &"note".into())
        );
        let text = |field: &str| one[field].as_str().unwrap().to_owned();
        (text("text"), text("next"))
    });
    own.collect()
}

// VERIFIES doctor:category-runs-alone
// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_note_stands_while_an_agent_is_in_another_conversation() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &shop.dir);
    assert_eq!(notes(&world), []);
    let (own, other) = (one.conversation(), two.conversation());
    let is_noted = || {
        let all = notes(&world);
        assert_eq!(all.len(), 1, "{all:?}");
        let (text, next) = &all[0];
        assert!(text.contains("`one`") && text.contains("`two`"), "{text}");
        assert!(text.contains(&other), "{text}");
        assert!(next.contains("`agents-army resume two`"), "{next}");
    };
    assert_ne!(told(&one, "prompt", &other), "");
    is_noted();
    // An event with no id tells nothing new, and the service can start again.
    let _ = one.run_with_stdin(&["event", "turn_ended"], "{}").ok();
    is_noted();
    world.service.stop();
    world.start_service();
    is_noted();
    assert_eq!(told(&one, "prompt", &own), "");
    assert_eq!(notes(&world), []);

    // No soldier had this one.
    world.write("~/.claude/sessions/old-1.jsonl", "{}\n");
    let late = world.open("late", "worker", &shop.dir);
    assert_ne!(told(&late, "prompt", "old-1"), "");
    let all = notes(&world);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(all[0].0.contains("`late`"), "{all:?}");
    let adopt = "agents-army adopt --conversation old-1 --agent ";
    assert!(all[0].1.contains(adopt), "{all:?}");
    late.kill();
    assert_eq!(notes(&world), []);
}

// VERIFIES doctor:category-runs-alone
// VERIFIES service:file-is-read-as-the-caller
#[test]
fn an_agent_of_the_user_has_its_place_in_the_line() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let own = one.conversation();
    let tab = world.in_lark(&shop.dir, &["claude"]);
    let in_a_tab = world.agent_on(tab.main());
    in_a_tab.wait_until_idle();
    assert_eq!(told(&in_a_tab, "started", "in-a-tab"), "");
    let name = world.unknown_soldier(&shop.dir);
    let place = format!(
        "the tab `{}` of the session `{}` in `lark`",
        tab.id, tab.session
    );
    let focus = format!("`agents-army focus {name}`");
    let line = told(&one, "prompt", "in-a-tab");
    for part in [&name, &place, &focus] {
        assert!(line.contains(part), "{line}");
    }
    let all = notes(&world);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(
        all[0].0.contains(&place) && all[0].1.contains(&focus),
        "{all:?}"
    );
    // The next step follows the state at the time of the check.
    let adopt = "agents-army adopt --conversation in-a-tab";
    let had = |who: &str| {
        let all = notes(&world);
        assert!(
            all[0].0.contains(who) && all[0].1.contains(adopt),
            "{all:?}"
        );
        all[0].0.contains(&name)
    };
    // The agent runs on in another conversation, so its name still helps.
    assert_eq!(told(&in_a_tab, "started", "another-one"), "");
    assert!(had(", an agent that you started by hand, had it"));
    in_a_tab.end();
    assert!(!had("an agent that you started by hand had it"));
    assert_eq!(told(&one, "prompt", &own), "");

    // This terminal is no `lark`.
    let blog = world.project("blog");
    let terminal = world.in_terminal_with(&["claude"], &blog.dir, WIDE, &[]);
    let alone = world.agent_on(&terminal);
    alone.wait_until_idle();
    assert_eq!(told(&alone, "started", "alone"), "");
    let name = world.unknown_soldier(&blog.dir);
    let line = told(&one, "prompt", "alone");
    let (dir, process) = (
        blog.dir.display().to_string(),
        format!("process {}", alone.pid()),
    );
    let all = notes(&world);
    assert_eq!(all.len(), 1, "{all:?}");
    for text in [&line, &all[0].0] {
        assert!(text.contains(&name) && text.contains(&dir), "{text}");
        assert!(text.contains(&process), "{text}");
    }
    assert!(
        !line.contains("agents-army") && !all[0].1.contains("agents-army"),
        "{line} {all:?}"
    );
}

/// The line of the event and the note about the conversation of an agent of the user, in a
/// world with a desktop. `check` gets both, the place without the desktop, and the desktop.
fn with_a_desktop(actions: &[&str], check: impl Fn(&World, &dyn Fn() -> [String; 2], &str, &str)) {
    let world = World::new();
    let shop = world.project("shop");
    world.configure("[places]\ndesktop = \"roost\"\n");
    let lines = actions.iter().map(|line| format!("{line}\n"));
    if !actions.is_empty() {
        let file = "~/.config/agents-army/desktops/roost.toml";
        world.write(file, &format!("[actions]\n{}", lines.collect::<String>()));
    }
    let one = world.open("one", "worker", &shop.dir);
    let tab = world.in_lark(&shop.dir, &["claude"]);
    let by_hand = world.agent_on(tab.main());
    by_hand.wait_until_idle();
    assert_eq!(told(&by_hand, "started", "later-1"), "");
    let texts = || {
        let line = told(&one, "prompt", "later-1");
        let all = notes(&world);
        assert_eq!(all.len(), 1, "{all:?}");
        [line, all[0].0.clone()]
    };
    let place = format!(
        "the tab `{}` of the session `{}` in `lark`",
        tab.id, tab.session
    );
    let desktop = world.desktop.desktop_of(&tab.desktop_window).unwrap();
    check(&world, &texts, &place, &desktop);
}

// VERIFIES service:file-is-read-as-the-caller
// VERIFIES doctor:category-runs-alone
#[test]
fn the_place_of_an_agent_of_the_user_has_its_desktop() {
    with_a_desktop(&[], |_, texts, place, desktop| {
        let whole = format!("{place} on the desktop `{desktop}`");
        for text in texts() {
            assert!(text.contains(&whole), "{text}");
        }
    });
}

/// The tab still helps the user.
// VERIFIES service:file-is-read-as-the-caller
// VERIFIES doctor:category-runs-alone
#[test]
fn a_desktop_that_fails_or_hangs_leaves_the_tab_in_the_line() {
    let action = "desktops = [\"roost-now\"]";
    with_a_desktop(&[action], |world, texts, place, _| {
        let has_only_the_tab = |text: &str| {
            assert!(text.contains(place), "{text}");
            assert!(!text.contains("desktop"), "{text}");
        };
        world.install_shell_program("roost-now", "echo >> ~/asked; exit 1\n");
        for text in texts() {
            has_only_the_tab(&text);
        }
        assert_eq!(world.read("~/asked").lines().count(), 2);
        let gate = world.path("~/gate");
        let made = std::process::Command::new("mkfifo").arg(&gate).status();
        assert!(made.unwrap().success());
        world.install_shell_program("roost-now", "read -r word < ~/gate\n");
        let start = Instant::now();
        for text in texts() {
            has_only_the_tab(&text);
        }
        // Each of the two has 10 seconds, and the action of a desktop has 20. This limit
        // finds a program that gives both the 20 seconds, for 40 seconds.
        assert!(start.elapsed() < Duration::from_secs(38));
    });
}

/// The look for one agent takes no time from the look for another one.
// VERIFIES service:file-is-read-as-the-caller
// VERIFIES doctor:category-runs-alone
#[test]
fn a_desktop_that_hangs_leaves_each_note_its_tab() {
    let world = World::new();
    let shop = world.project("shop");
    world.configure("[places]\ndesktop = \"roost\"\n");
    let file = "~/.config/agents-army/desktops/roost.toml";
    world.write(file, "[actions]\ndesktops = [\"roost-now\"]\n");
    world.install_shell_program("roost-now", "exit 1\n");
    let wanted = ["one", "two"].map(|name| {
        let soldier = world.open(name, "worker", &shop.dir);
        let tab = world.in_lark(&shop.dir, &["claude"]);
        let by_hand = world.agent_on(tab.main());
        by_hand.wait_until_idle();
        let id = format!("later-{name}");
        assert_eq!(told(&by_hand, "started", &id), "");
        let _ = told(&soldier, "prompt", &id);
        let place = format!("the tab `{}` of the session `{}`", tab.id, tab.session);
        (format!("the agent of `{name}` is in"), place)
    });
    let gate = world.path("~/gate");
    let made = std::process::Command::new("mkfifo").arg(&gate).status();
    assert!(made.unwrap().success());
    world.install_shell_program("roost-now", "read -r word < ~/gate\n");
    let start = Instant::now();
    let all = notes(&world);
    // One look has 10 seconds, so two that follow each other have 20.
    assert!(start.elapsed() < Duration::from_secs(18));
    assert_eq!(all.len(), wanted.len(), "{all:?}");
    for ((text, _), (soldier, place)) in all.iter().zip(&wanted) {
        assert!(text.starts_with(soldier), "{all:?}");
        assert!(text.contains(place), "{all:?}");
    }
}

/// The event counts before the look for the tab, and the command waits for its line.
// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_terminal_that_hangs_stops_no_event() {
    let world = World::new();
    let shop = world.project("shop");
    let gate = world.path("~/gate");
    let made = std::process::Command::new("mkfifo").arg(&gate).status();
    assert!(made.unwrap().success());
    let text = "if [ \"$1\" = list ] && [ -e ~/hangs ]; then read -r word < ~/gate; fi\n\
                exec lark \"$1\"\n";
    world.install_shell_program("lark-now", text);
    let lines = ["list", "open", "focus"]
        .map(|action| format!("{action} = [\"lark-now\", \"{action}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", lines.concat()));
    world.configure("[places]\nterminal = \"lark\"\n");
    let one = world.open("one", "worker", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    assert_eq!(told(&by_hand, "started", "later-1"), "");
    world.write("~/hangs", "");
    let text = serde_json::json!({ "session_id": "later-1" }).to_string();
    let start = Instant::now();
    let running = one.start(&["event", "prompt"], &text);
    world.wait_for_soldier("one", "state", "working");
    assert!(!running.ended());
    let done = running.wait().ok();
    // The look has 10 seconds, and the action of a terminal has 20. This limit finds a
    // program that gives the look 20 seconds.
    assert!(start.elapsed() < Duration::from_secs(18));
    let process = format!("process {}", by_hand.pid());
    let _ = done.error_says(&process).never_says("agents-army focus");
}

/// A process id tells an agent only until the next start of the computer.
// VERIFIES service:file-is-read-as-the-caller
#[test]
fn an_agent_of_an_earlier_boot_has_its_conversation_as_an_ended_one() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    // Its conversation gets a file, which tells its profile.
    by_hand.start_turn("Count the shelves.");
    by_hand.end_turn();
    let names = world.soldier_names();
    let name = names.iter().find(|name| *name != "one").unwrap();
    let id = by_hand.conversation();
    assert_eq!(world.soldier(name)["conversation"], *id);
    world.service.stop();
    let file = world.state_dir().join("conversations.json");
    let mut kept: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(kept[0]["boot"].is_string(), "{kept}");
    kept[0]["boot"] = "an-earlier-one".into();
    fs::write(&file, kept.to_string()).unwrap();
    world.start_service();
    // The same id and the same start belong to another agent now.
    assert_eq!(world.soldier(name)["conversation"], Value::Null);
    let text = serde_json::json!({ "session_id": id }).to_string();
    let refused = one.run_with_stdin(&["event", "started"], &text).ok();
    let refused = refused.error_says("belongs to an agent that you started by hand, which ended. ");
    let _ = refused.error_says(&format!("agents-army adopt --conversation {id} "));
}

/// The user goes on with it by hand in a second terminal.
// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_soldier_keeps_each_conversation_that_the_user_opens_too() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    let send = |agent: &support::Agent, id: &str| {
        let text = serde_json::json!({ "session_id": id }).to_string();
        agent.run_with_stdin(&["event", "started"], &text).ok()
    };
    let first = one.conversation();
    // The present one, and later the one that the soldier left before.
    for next in ["new-1", "new-2"] {
        assert_eq!(send(&by_hand, &first).stderr, "");
        for id in [&*first, next] {
            assert_eq!(send(&one, id).stderr, "");
            assert_eq!(world.soldier("one")["conversation"], *id);
        }
    }
    let refused = send(&two, &first);
    let _ = refused.error_says("agents-army resume one");
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_list_of_the_conversations_leaves_a_line_in_the_log() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    let send = |agent: &support::Agent, id: &str| {
        let text = serde_json::json!({ "session_id": id }).to_string();
        agent.run_with_stdin(&["event", "started"], &text).ok()
    };
    assert_eq!(send(&by_hand, "later-1").stderr, "");
    assert_ne!(send(&one, "later-1").stderr, "");
    let file = world.state_dir().join("conversations.json");
    // The next event writes what a full disk refused.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(send(&by_hand, "later-2").stderr, "");
    fs::remove_dir(&file).unwrap();
    assert_eq!(send(&by_hand, "later-2").stderr, "");
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    world.service.stop();
    fs::write(&file, "[{").unwrap();
    world.start_service();
    let log = world.read("~/.local/state/agents-army/log/service.log");
    let lines = log
        .lines()
        .filter(|line| line.contains("a soldier can take"));
    let lines: Vec<&str> = lines.collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].contains("conversations.json"), "{log}");
    // Nobody knows the earlier ones, and each new one counts.
    assert_eq!(send(&one, "later-1").stderr, "");
    assert_eq!(send(&by_hand, "later-3").stderr, "");
    assert_ne!(send(&one, "later-3").stderr, "");
    assert_eq!(fs::read_to_string(&file).unwrap(), "[{");
}

/// The agent gets its text on stdout, and the user the line on stderr.
// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_refused_conversation_takes_no_text_from_the_agent() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("robin").way(Way::Event));
    let words = ["open", "worker", "--name=one", "--agent=robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("one", "state", "idle");
    let _ = world.user(&["message", "one", "Look at the shelf."]).ok();
    let agent = world.agent("one");
    let text = serde_json::json!({ "session_id": "../one" }).to_string();
    let output = agent.run_with_stdin(&["event", "prompt"], &text).ok();
    assert!(output.stdout.contains("Look at the shelf."), "{output}");
    assert_eq!(output.stderr.lines().count(), 1, "{output}");
    let _ = output.error_says("`../one` is no id");
}

/// The agent goes on with another conversation, such as after a command that clears it.
// VERIFIES agents:profile-adds-an-agent
#[test]
fn a_new_conversation_takes_the_place_of_the_old_one() {
    let world = World::new();
    // The profile sends a message with `queue <conversation> <message>`.
    let tool = "if [ \"$1\" = queue ]; then echo \"$2\" >> ~/queued; fi; exec claude \"$@\"";
    world.install_shell_program("tool", tool);
    world.enable_agent("claude", &["tool"], "claude");
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let _ = agent.run_with_stdin(&["event", "turn_ended"], "{\"session_id\": \"new-1\"}");
    // An event with no id leaves the last one.
    let _ = agent.run_with_stdin(&["event", "turn_ended"], "{}").ok();
    // Another agent inside the soldier has its own conversation.
    let _ = agent
        .run_program(&["claude", "--once", "--", "A question."])
        .ok();
    let _ = world.user(&["message", "one", "Go on."]).ok();
    let queued = wait_for("message for the agent", || {
        // The shell makes the file before it writes the line.
        let text = fs::read_to_string(world.path("~/queued")).ok();
        text.filter(|text| text.ends_with('\n'))
    });
    assert_eq!(queued.lines().next(), Some("new-1"), "{queued}");
}

/// An agent can stop when one of its commands fails.
// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_event_ends_well_in_each_case() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("worker-shop", "worker", &shop.dir);
    for words in [
        &["event"][..],
        &["event", "no-such-event"],
        &["event", "prompt", "--what"],
    ] {
        assert_eq!(agent.run(words).ok().stdout, "");
    }
    // An agent of the user that no soldier started.
    assert_eq!(world.user(&["event", "prompt"]).ok().stdout, "");
    let alone = world.command(&["event", "prompt"]);
    let alone = alone.without_env("XDG_RUNTIME_DIR").run().ok();
    let _ = alone.error_says("XDG_RUNTIME_DIR");
    assert_eq!(world.soldier("worker-shop")["state"], "idle");

    world.service.stop();
    assert_eq!(agent.run(&["event", "turn_ended"]).ok().stdout, "");
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_agent_inside_a_soldier_changes_nothing() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("heron"));
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Look for the cause.");
    world.wait_for_soldier("one", "state", "working");
    let inside: [&[&str]; 3] = [
        &["claude", "--once", "--", "A question."],
        &["sh", "-c", "claude --once -- 'A question.'; true"],
        &["heron", "--once", "--", "A question."],
    ];
    for words in inside {
        let _ = agent.run_program(words).ok();
        assert_eq!(world.soldier("one")["state"], "working", "{words:?}");
    }
    agent.end_turn();
    world.wait_for_soldier("one", "state", "idle");
}

// VERIFIES agents:event-counts-for-its-own-soldier
// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn an_agent_in_a_terminal_of_another_soldier_counts_for_its_own() {
    let world = World::new();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let one = world.open("one", "worker", &shop.dir);
    world.the_next_session_starts_in(&one);
    let before = world.soldier("one");
    // This agent runs a command before its first event. A command with no variable
    // reaches the service as one of the user.
    let agent = world.install_agent_at("claude", "~/agent/claude");
    let first = format!(
        "env -u AGENTS_ARMY_SOCKET agents-army whoami --json > ~/new 2>&1; mv ~/new ~/said\n\
         until [ -e ~/go-on ]; do sleep 0.02; done\n\
         exec {} \"$@\"\n",
        agent.display()
    );
    world.install_shell_program("claude", &first);
    let words = ["open", "worker", "--name=two"];
    let open = world.command(&words).dir(&blog.dir).start();
    let said = wait_for("the first command", || {
        fs::read_to_string(world.path("~/said")).ok()
    });
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["soldier"]["name"], "two");
    // Its command runs, and it has its first message.
    assert_eq!(said["soldier"]["state"], "working");
    assert_eq!(world.soldier("one"), before);

    world.write("~/go-on", "");
    let _ = open.wait().ok();
    let two = world.agent("two");
    two.wait_until_idle();
    world.wait_for_soldier("two", "state", "idle");
    assert_eq!(world.soldier("two")["conversation"], two.conversation());
    let words = [
        "env",
        "-u",
        "AGENTS_ARMY_SOCKET",
        "agents-army",
        "whoami",
        "--json",
    ];
    for (agent, name) in [(&one, "one"), (&two, "two")] {
        let own = agent.run_program(&words).ok().json();
        assert_eq!(own["soldier"]["name"], name);
    }
    two.start_turn("Look at the cart.");
    world.wait_for_soldier("two", "state", "working");
    assert_eq!(world.soldier("one"), before);
    two.end_turn();
    world.wait_for_soldier("two", "state", "idle");
    two.end();
    world.wait_for_soldier("two", "state", "ended");
    assert_eq!(world.soldier("one"), before);
    assert_eq!(world.soldier_names().len(), 2);
}

/// An install with a package manager has this form: a script with the name of the
/// agent, which starts the binary with the same name.
// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn a_script_starts_the_agent_with_its_own_name() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("codex"));
    let binary = world.install_agent_at("codex", "~/vendor/codex");
    let script = format!("'{}' \"$@\"\nexit $?\n", binary.display());
    world.install_shell_program("codex", &script);
    world.install_shell_program("codex.js", &script);
    // A third program can start the script, under each of its two names.
    for (name, script) in [("codex-session", "codex"), ("other-session", "codex.js")] {
        world.install_agent(&AgentProfile::new(name).process(&[name, "codex", "codex.js"]));
        world.install_shell_program(name, &format!("{script} \"$@\"\nexit $?\n"));
    }
    let shop = world.project("shop");
    let soldiers = [
        ("one", "codex"),
        ("two", "codex-session"),
        ("three", "other-session"),
    ];
    for (name, own) in soldiers {
        let words = ["open", "worker", "--new", "--name", name, "--agent", own];
        let _ = world.user_in(&shop.dir, &words).ok();
        world.wait_for_soldier(name, "state", "idle");
        let agent = world.agent(name);
        agent.start_turn("Look for the cause.");
        world.wait_for_soldier(name, "state", "working");
        let inner = ["codex", "--once", "--", "A question."];
        let _ = agent.run_program(&inner).ok();
        assert_eq!(world.soldier(name)["state"], "working");
        agent.wait_for_the_user(Wait::Permission);
        let _ = world.wait_for_item("stuck", Some(name));
    }
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_agent_of_another_kind_never_counts() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("codex"));
    // Nothing came from this agent before the inner one reports its end.
    let quiet = AgentProfile::new("claude").without("started");
    world.install_agent(&quiet.without("prompt").without("turn_ended"));
    let shop = world.project("shop");
    let words = ["open", "worker", "--name", "one"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let agent = world.agent("one");
    let done = shop.dir.join("done");
    let shell = format!(
        "(sh -c \"codex --once -- 'A question.'; echo > {}\" >/dev/null 2>&1 </dev/null &)",
        done.display()
    );
    let _ = agent
        .run_program(&["codex", "--once", "--", "A question."])
        .ok();
    assert_eq!(world.soldier("one")["state"], "unknown");
    let _ = agent.run_program(&["sh", "-c", &shell]).ok();
    wait_for("end of the question", || done.exists().then_some(()));
    assert_eq!(world.soldier("one")["state"], "unknown");
    // The one of the soldier still counts.
    let _ = agent.run(&["event", "ended"]).ok();
    assert_eq!(world.soldier("one")["state"], "ended");
}

/// The shell of the background ends first, so the agent has no way up to the one of
/// the soldier.
// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_agent_in_the_background_counts_only_after_the_end_of_the_first_one() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Look for the cause.");
    world.wait_for_soldier("one", "state", "working");
    let start = |go: &str, done: &str| {
        let work = format!(
            "while [ ! -e {go} ]; do sleep 0.05; done; claude --once -- 'A question.'; echo > {done}"
        );
        // The terminal of the soldier can close before it.
        let text = format!("trap '' HUP; (sh -c \"{work}\" >/dev/null 2>&1 </dev/null &)");
        let _ = agent.run_program(&["sh", "-c", &text]).ok();
    };
    let write = |name: &str| world.write(&shop.dir.join(name).display().to_string(), "");
    let is_there = |name: &str| shop.dir.join(name).exists().then_some(());
    start("go-one", "done-one");
    start("go-two", "done-two");
    write("go-one");
    wait_for("end of the first question", || is_there("done-one"));
    assert_eq!(world.soldier("one")["state"], "working");

    agent.kill();
    world.wait_for_soldier("one", "state", "ended");
    // The turn of the second one goes on, so the soldier works again with its events.
    world.long_turns_from_the_start("claude");
    write("go-two");
    world.wait_for_soldier("one", "state", "working");
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_agent_inside_one_of_the_user_changes_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let name = world.unknown_soldier(&shop.dir);
    agent.start_turn("Look for the cause.");
    world.wait_for_soldier(&name, "state", "working");
    let words = ["claude", "--once", "--", "A question."];
    let _ = agent.run_program(&words).ok();
    assert_eq!(world.soldier(&name)["state"], "working");
    agent.end_turn();
    world.wait_for_soldier(&name, "state", "idle");
}

/// The answer would come too late for the agent.
// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_open_text_holds_no_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    // The other end of the text stays open while the shell waits.
    let event = "coproc { read -r; }; agents-army event prompt <&${COPROC[0]}";
    let _ = agent.run_program(&["bash", "-c", event]).ok();
    assert_eq!(world.soldier("one")["state"], "working");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn a_shorter_context_changes_no_state() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.compact();
    assert_eq!(world.soldier("one")["state"], "idle");
    agent.start_turn("Go on.");
    agent.compact();
    assert_eq!(world.soldier("one")["state"], "working");
}

/// The file of a soldier with the failures that the log did not take.
fn failures(world: &World, soldier: &str) -> PathBuf {
    let scratch = world.state_dir().join("scratch");
    scratch.join(soldier).join("failures.log")
}

/// The id of the only soldier.
fn id_of_the_soldier(world: &World) -> String {
    let folder = fs::read_dir(world.state_dir().join("soldiers")).unwrap();
    let names = folder.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let names: Vec<String> = names.collect();
    assert_eq!(names.len(), 1, "{names:?}");
    names[0].clone()
}

fn titles(world: &World) -> Vec<String> {
    let items = world.pending().into_iter();
    items
        .map(|item| item["title"].as_str().unwrap().to_owned())
        .collect()
}

/// The numbers of the items and the failures that they hold, from the file of the state.
fn kept_failures(world: &World) -> Vec<Value> {
    let text = fs::read_to_string(world.state_dir().join("failures.json")).unwrap();
    let kept: Value = serde_json::from_str(&text).unwrap();
    kept["waiting"].as_array().unwrap().clone()
}

/// How many failures each item holds.
fn counts(world: &World) -> Vec<u64> {
    let all = kept_failures(world).into_iter();
    all.map(|one| one["count"].as_u64().unwrap()).collect()
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_failed_event_is_one_item_of_its_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let _ = agent.run(&["event", "no-such-event"]).ok();
    let item = world.wait_for_item("stuck", Some("one"));
    let title = item["title"].as_str().unwrap();
    let start = "failure: agents-army event no-such-event: ";
    assert!(title.starts_with(start), "{title}");
    assert_eq!(item["last"], item["since"]);
    let other = world.open("two", "captain", &shop.dir);
    let _ = other.run(&["event", "another"]).ok();
    let _ = world.wait_for_item("stuck", Some("two"));
    // Another text joins the item, whose title and first time stay.
    let _ = agent.run(&["event", "one-more"]).ok();
    let without_the_last = |items: Vec<Value>| -> Vec<Value> {
        let mut items = items;
        for item in &mut items {
            assert!(item["last"].as_str() >= item["since"].as_str(), "{item}");
            item["last"] = Value::Null;
        }
        items
    };
    let items = without_the_last(world.pending());
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(items[0]["title"], item["title"]);
    assert_eq!(items[0]["since"], item["since"]);
    assert_eq!(counts(&world), [2, 1]);

    // No service runs, so the command writes the line, and shows it once.
    world.service.stop();
    for _ in 0..2 {
        let _ = agent.run(&["event", "tool"]).ok();
        let _ = agent.run(&["focus", "three"]).refused();
        let alone = world.command(&["focus", "three"]).with_no_terminal();
        let _ = alone.run().refused();
    }
    world.start_service();
    assert_eq!(without_the_last(world.pending()), items);
    assert_eq!(counts(&world), [4, 1]);
    let last = kept_failures(&world)[0]["last"].clone();
    assert_eq!(last["command"], "agents-army event tool");
    assert_eq!(last["caller"], "one");
    assert!(last["error"].as_str().unwrap().contains("does not run"));
    let items = world.pending();
    // A later start reads no line again.
    world.service.stop();
    world.start_service();
    assert_eq!(world.pending(), items);
    assert_eq!(counts(&world), [4, 1]);
}

/// The last time comes from the last failure.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn an_item_shows_the_time_of_its_last_failure() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    world.service.stop();
    let line = |time: &str, error: &str| {
        format!("{time}\tfailed-with-no-service\tone\tagents-army event tool\t{error}\n")
    };
    let (first, last) = ("2026-12-29T09:12:00Z", "2026-12-29T10:30:00Z");
    let lines = line(first, "no disk") + &line(last, "no socket");
    fs::write(failures(&world, "one"), lines).unwrap();
    world.start_service();
    let items = world.pending();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(
        items[0]["title"],
        "failure: agents-army event tool: no disk"
    );
    assert_eq!(
        (&items[0]["since"], &items[0]["last"]),
        (&first.into(), &last.into())
    );
}

/// The title, the two times, the number of the failures, and the id of the only item.
fn only_failure(world: &World) -> (Vec<String>, u64) {
    let items = world.pending();
    assert_eq!(items.len(), 1, "{items:?}");
    let part = |name: &str| items[0][name].as_str().unwrap().to_owned();
    let parts = ["title", "since", "last", "id"].map(part);
    (parts.to_vec(), counts(world)[0])
}

/// The log is closed for a while, and its line comes later.
// VERIFIES program:failure-without-a-screen-is-seen
// VERIFIES inbox:history-is-kept
#[test]
fn an_earlier_failure_takes_the_title_of_an_open_item() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let _ = agent.run(&["event", "later"]).ok();
    let (before, _) = only_failure(&world);
    let at = "2026-12-29T09:12:00Z";
    let line = format!("{at}\tfailed-with-no-service\tone\tagents-army event tool\tno disk\n");
    fs::write(failures(&world, "one"), line).unwrap();
    world.service.stop();
    world.start_service();
    let title = "failure: agents-army event tool: no disk";
    let wanted = [title, at, &before[2], &before[3]].map(str::to_owned);
    assert_eq!(only_failure(&world), (wanted.to_vec(), 2));

    // The file has the new title, and its history both.
    let items = world.state_dir().join("items");
    let file = format!("{}.md", before[3]);
    let content = |title: &str| format!("# {}: {title}\n", before[3]);
    assert_eq!(
        fs::read_to_string(items.join(&file)).unwrap(),
        content(title)
    );
    let versions = wait_for("both versions", || {
        let form = ["log", "--reverse", "--format=%s", "items"];
        let is_there = items.join(".git/refs/heads/items").exists();
        let log = is_there.then(|| shop.git_in(&items, &form))?;
        (log.lines().count() == 2).then_some(log)
    });
    assert!(versions.ends_with("an earlier failure"), "{versions}");
    let of = |version: &str| shop.git_in(&items, &["show", &format!("{version}:{file}")]);
    assert_eq!(of("items~1").trim_end(), content(&before[0]).trim_end());
    assert_eq!(of("items").trim_end(), content(title).trim_end());
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn the_failures_of_one_start_count_in_the_order_of_their_times() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    world.service.stop();
    // The log has the later one.
    let _ = agent.run(&["event", "later"]).ok();
    let at = "2026-12-29T09:12:00Z";
    let line = format!("{at}\tfailed-with-no-service\tone\tagents-army event tool\tno disk\n");
    fs::write(failures(&world, "one"), line).unwrap();
    world.start_service();
    let (parts, count) = only_failure(&world);
    let title = "failure: agents-army event tool: no disk";
    assert_eq!([&*parts[0], &*parts[1], &*parts[3]], [title, at, "w1"]);
    assert_eq!(count, 2);
    let last = kept_failures(&world)[0]["last"].clone();
    assert_eq!(last["command"], "agents-army event later");
    assert_eq!(last["at"], *parts[2]);
    // The item had this title from its start.
    let items = world.state_dir().join("items");
    let log = wait_for("history with each version", || {
        let waiting = fs::read_dir(world.state_dir().join("item-versions")).ok()?;
        let mut waiting = waiting.map(|one| one.unwrap().file_name());
        let is_whole = !waiting.any(|name| name.to_string_lossy().ends_with(".json"));
        let is_there = is_whole && items.join(".git/refs/heads/items").exists();
        is_there.then(|| shop.git_in(&items, &["log", "--format=%s", "items"]))
    });
    assert_eq!(log.lines().count(), 1, "{log}");
    world.service.stop();
    world.start_service();
    assert_eq!(only_failure(&world), (parts, 2));
}

/// Nobody can read the text, and the kind of the event is known.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn an_event_with_a_broken_text_is_a_failure() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Go on.");
    for text in ["{ secret", "no JSON"] {
        let shown = agent.run_with_stdin(&["event", "turn_ended"], text).ok();
        let shown = shown.error_says("no JSON object at line 1");
        assert_eq!(shown.stdout, "");
        assert!(!shown.stderr.contains("secret"), "{shown}");
    }
    assert_eq!(world.soldier("one")["state"], "idle");
    let titles = titles(&world);
    assert_eq!(titles.len(), 1, "{titles:?}");
    assert!(titles[0].starts_with("failure: agents-army event turn_ended: "));
    assert!(!titles[0].contains("secret"), "{titles:?}");
    assert_eq!(counts(&world), [2]);
    // Another kind of value has no fields, and an agent can send no text.
    for text in ["[]", "\"x\"", "", " \n"] {
        let shown = agent.run_with_stdin(&["event", "tool"], text).ok();
        assert_eq!(shown.stderr, "", "{text}");
    }
    assert_eq!(counts(&world), [2]);
}

/// The answer of such an event carries no text, so the text goes on to wait.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_broken_text_loses_no_message() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("robin").way(Way::Event));
    let words = ["open", "worker", "--name=one", "--agent=robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("one", "state", "idle");
    let _ = world.user(&["message", "one", "Look at the shelf."]).ok();
    let agent = world.agent("one");
    let broken = agent.run_with_stdin(&["event", "prompt"], "{ half").ok();
    assert_eq!(broken.stdout, "");
    let _ = broken.error_says("no JSON object");
    let right = agent.run_with_stdin(&["event", "prompt"], "{}").ok();
    assert!(right.stdout.contains("Look at the shelf."), "{right}");
}

/// Their callers stand in the item, because no soldier does.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn all_agents_that_are_no_soldier_share_one_item() {
    let world = World::new();
    let mut names = Vec::new();
    let mut agents = Vec::new();
    for project in ["shop", "blog"] {
        let dir = world.project(project).dir;
        let agent = world.agent_on(world.in_lark(&dir, &["claude"]).main());
        agent.wait_until_idle();
        names.push(world.unknown_soldier(&dir));
        agents.push(agent);
    }
    let _ = agents[0].run(&["event", "first"]).ok();
    let item = world.wait_for_item("stuck", None);
    assert_eq!(item["soldier"], Value::Null);
    let _ = agents[1].run(&["event", "second"]).ok();
    // No agent called this one.
    let alone = world.command(&["event", "third"]).with_no_terminal();
    let _ = alone.run().ok();
    let all = kept_failures(&world);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0]["count"], 3);
    assert_eq!(all[0]["first"]["caller"], *names[0]);
    assert_eq!(all[0]["last"]["caller"], "user");
    // With no service, such an event ends at once, and is no failure.
    world.service.stop();
    let start = Instant::now();
    let lost = agents[1].run(&["event", "tool"]).ok();
    assert!(start.elapsed() < Duration::from_secs(5), "{lost}");
    let lost = lost.error_says("the service does not run");
    assert_eq!(lost.stdout, "");
    world.start_service();
    assert_eq!(counts(&world), [3]);
    assert_eq!(world.pending()[0]["id"], item["id"]);
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_closed_log_leaves_the_line_to_the_scratch_folder() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let log = world.state_dir().join("log/service.log");
    world.service.stop();
    let mode = |mode| fs::set_permissions(&log, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o400);
    let _ = agent.run(&["event", "tool"]).ok();
    // The path of the socket names the folder where the variable is missing.
    let without = [
        "env",
        "-u",
        "AGENTS_ARMY_SCRATCH",
        "agents-army",
        "event",
        "prompt",
    ];
    let _ = agent.run_program(&without).ok();
    let other = world.path("~/other");
    fs::create_dir(&other).unwrap();
    let named = format!("AGENTS_ARMY_SCRATCH={}", other.display());
    let _ = agent
        .run_program(&["env", &named, "agents-army", "event", "ended"])
        .ok();
    // Only an event leaves a line there.
    let _ = agent.run(&["focus", "two"]).refused();
    mode(0o600);
    let own = fs::read_to_string(failures(&world, "one")).unwrap();
    assert_eq!(own.lines().count(), 2, "{own}");
    let elsewhere = fs::read_to_string(other.join("failures.log")).unwrap();
    assert!(elsewhere.contains("event ended"), "{elsewhere}");

    world.start_service();
    let titles = titles(&world);
    assert_eq!(titles.len(), 1, "{titles:?}");
    assert!(titles[0].contains("agents-army event tool: "), "{titles:?}");
    let all = kept_failures(&world);
    assert_eq!(all[0]["count"], 2);
    assert_eq!(all[0]["last"]["command"], "agents-army event prompt");
    assert!(!failures(&world, "one").exists());
    let log = fs::read_to_string(&log).unwrap();
    assert!(log.contains("agents-army event prompt"), "{log}");
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_soldier_writes_only_data_about_itself() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let _ = world.open("two", "worker", &shop.dir);
    world.service.stop();
    let secret = world.path("~/secret");
    fs::write(&secret, "secret").unwrap();
    symlink(&secret, failures(&world, "two")).unwrap();
    let time = "2999-01-01T00:00:00Z";
    let line = format!("{time}\tfailed\ttwo\tagents-army open\t\u{1b}[2Jgone");
    fs::write(
        failures(&world, "one"),
        format!("{line}\nany\ttext\u{9b}\n"),
    )
    .unwrap();
    world.start_service();

    let items = world.pending();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["soldier"], "one");
    let title = "failure: agents-army open: \\u001b[2Jgone";
    assert_eq!(items[0]["title"], title);
    let all = kept_failures(&world);
    assert_eq!(all[0]["count"], 2);
    assert_eq!(all[0]["last"]["error"], "any\\ttext\\u009b");
    // No line tells a time that did not come yet.
    assert!(items[0]["last"].as_str().unwrap() < time);
    assert_eq!(fs::read_to_string(&secret).unwrap(), "secret");
    let log = world.read("~/.local/state/agents-army/log/service.log");
    assert!(
        !log.contains(['\u{1b}', '\u{9b}']) && !log.contains("secret"),
        "{log}"
    );
}

/// The service reads the start of the file, so nobody knows how many are missing.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_file_that_is_too_large_leaves_a_word_in_the_item() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let _ = world.open("two", "worker", &shop.dir);
    let _ = agent.run(&["event", "first"]).ok();
    let known = world.wait_for_item("stuck", Some("one"));
    world.service.stop();
    let long = "x".repeat(64 * 1024);
    fs::write(failures(&world, "one"), format!("short\n{long}\n")).unwrap();
    fs::write(failures(&world, "two"), format!("{long}x")).unwrap();
    world.start_service();
    let items = world.pending();
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(
        (&items[0]["id"], &items[0]["title"]),
        (&known["id"], &known["title"])
    );
    // No item was open, and no line is whole.
    assert_eq!(items[1]["soldier"], "two");
    let title = items[1]["title"].as_str().unwrap();
    assert!(title.contains("later failures are missing"), "{title}");
    assert_eq!(items[1]["since"], items[1]["last"]);
    assert_eq!(counts(&world), [2, 1]);
    assert!(
        kept_failures(&world)
            .iter()
            .all(|one| one["misses_some"] == true)
    );
    let told = world.read("~/.local/state/agents-army/log/service.log");
    assert_eq!(told.matches("larger than 64 KiB").count(), 2, "{told}");
    // A later failure joins the item.
    let _ = world.agent("two").run(&["event", "second"]).ok();
    assert_eq!(counts(&world), [2, 2]);
}

/// The service can end between the move of a file, its items, and its removal.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_crash_between_two_steps_makes_no_second_item() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let folder = world.state_dir().join("failures");
    let moved = folder.join(format!("{}.one", id_of_the_soldier(&world)));
    let line = |error: &str| {
        format!(
            "2026-12-29T09:12:00Z\tfailed-with-no-service\tone\tagents-army event tool\t{error}\n"
        )
    };
    let start = |count: u64, last: &str| {
        world.start_service();
        assert_eq!(titles(&world), ["failure: agents-army event tool: first"]);
        let all = kept_failures(&world);
        assert_eq!(all[0]["count"], count);
        assert_eq!(all[0]["last"]["error"], last);
        assert!(!moved.exists());
        assert!(!failures(&world, "one").exists());
        world.service.stop();
    };
    world.service.stop();

    // It ended after the move, and the soldier wrote a new file.
    fs::create_dir_all(&folder).unwrap();
    fs::write(&moved, line("first")).unwrap();
    fs::write(failures(&world, "one"), line("second")).unwrap();
    start(2, "second");

    // It ended in the middle of the change that has the items and the removal. The old
    // state is back, and the file with it.
    let state = |name: &str| world.state_dir().join(name);
    let (list, numbers) = (state("failures.json"), state("waits/last-number"));
    let before = (fs::read(&list).unwrap(), fs::read(&numbers).unwrap());
    fs::write(&moved, line("third")).unwrap();
    start(3, "third");
    fs::write(&list, &before.0).unwrap();
    fs::write(&numbers, &before.1).unwrap();
    fs::write(&moved, line("third")).unwrap();
    start(3, "third");
    // A later start takes nothing again.
    start(3, "third");
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_moved_file_that_waits_loses_no_line() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let folder = world.state_dir().join("failures");
    let moved = folder.join(format!("{}.one", id_of_the_soldier(&world)));
    world.service.stop();
    fs::create_dir_all(&folder).unwrap();
    fs::write(&moved, "first\n").unwrap();
    let mode = |mode| fs::set_permissions(&moved, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let long = "x".repeat(5000);
    fs::write(failures(&world, "one"), format!("{long}\n")).unwrap();
    world.start_service();
    assert_eq!(titles(&world), [] as [&str; 0]);
    assert!(failures(&world, "one").exists());

    world.service.stop();
    mode(0o600);
    world.start_service();
    assert_eq!(titles(&world), ["failure: agents-army event: first"]);
    // No soldier makes an item of any length.
    let last = kept_failures(&world)[0]["last"]["error"].clone();
    let last = last.as_str().unwrap();
    assert!(last.len() < 2100, "{}", last.len());
    assert!(last.ends_with("(5000 bytes)"), "{last}");
}

/// The service knows how far it read its log, also after an item is gone.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_line_of_the_log_makes_no_item_after_its_own_is_gone() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    world.service.stop();
    let _ = agent.run(&["event", "tool"]).ok();
    world.start_service();
    assert_eq!(titles(&world).len(), 1);
    world.service.stop();

    // The list no longer has the item, and each other value of the file stays.
    let kept = world.state_dir().join("failures.json");
    let text = fs::read_to_string(&kept).unwrap();
    let mut list: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(list["waiting"].as_array().unwrap().len(), 1, "{text}");
    list["waiting"] = serde_json::json!([]);
    fs::write(&kept, list.to_string()).unwrap();
    world.start_service();
    assert_eq!(titles(&world), [] as [&str; 0]);
    // A new failure of the same command is an item again.
    world.service.stop();
    let _ = agent.run(&["event", "tool"]).ok();
    world.start_service();
    assert_eq!(titles(&world).len(), 1);
}

/// The file goes away only together with the change that has its items.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_refused_change_leaves_the_moved_file() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let _ = agent.run(&["event", "first"]).ok();
    let moved = world.state_dir().join("failures");
    let moved = moved.join(format!("{}.one", id_of_the_soldier(&world)));
    // The service has the list in memory, and a folder in its place refuses each change.
    let kept = world.state_dir().join("failures.json");
    let aside = world.path("~/failures.json");
    fs::rename(&kept, &aside).unwrap();
    fs::create_dir(&kept).unwrap();
    fs::write(failures(&world, "one"), "second\n").unwrap();
    let log = "~/.local/state/agents-army/log/service.log";
    let is_refused = |text: &str| {
        let mut lines = text.lines();
        lines.any(|line| line.contains("the failures in `failures/") && line.contains("wait"))
    };
    // The service looks every 10 seconds. This finds one that never looks, or only
    // after 40 seconds.
    wait_up_to(Duration::from_secs(40), "the refused change", || {
        is_refused(&world.read(log)).then_some(())
    });
    assert!(!failures(&world, "one").exists());
    assert_eq!(fs::read_to_string(&moved).unwrap(), "second\n");

    // The service ends there, and the next one takes the file.
    world.service.crash();
    fs::remove_dir(&kept).unwrap();
    fs::rename(&aside, &kept).unwrap();
    world.start_service();
    assert_eq!(counts(&world), [2]);
    assert_eq!(titles(&world).len(), 1);
    assert_eq!(kept_failures(&world)[0]["last"]["error"], "second");
    assert!(!moved.exists());
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_failure_that_the_service_took_is_not_read_again() {
    let world = World::new();
    let shop = world.project("shop");
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    let _ = by_hand.run(&["event", "no-such-event"]).ok();
    let _ = world.wait_for_item("stuck", None);
    let items = world.pending();
    assert_eq!(items.len(), 1, "{items:?}");
    world.service.stop();
    world.start_service();
    assert_eq!(world.pending(), items);
    assert_eq!(counts(&world), [1]);
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_file_that_stays_has_one_warning() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let own = failures(&world, "one");
    let log = "~/.local/state/agents-army/log/service.log";
    let warnings = || {
        let text = world.read(log);
        let lines = text.lines();
        lines
            .filter(|line| line.contains("the failures of `one` stay"))
            .count()
    };
    let has_one_more = |count: usize| {
        // This finds a service that never looks, or only after 40 seconds.
        let limit = Duration::from_secs(40);
        wait_up_to(limit, "a warning", || (warnings() == count).then_some(()));
    };
    symlink("/nowhere", &own).unwrap();
    has_one_more(1);
    // The service looks again every 10 seconds.
    never_within(Duration::from_secs(21), "a second warning", || {
        (warnings() > 1).then_some(())
    });
    // A new link after a plain file is a new problem.
    fs::remove_file(&own).unwrap();
    fs::write(&own, "any\n").unwrap();
    // This finds a service that never takes it, or only after 40 seconds.
    wait_up_to(Duration::from_secs(40), "the file is taken", || {
        (!own.exists()).then_some(())
    });
    symlink("/nowhere", &own).unwrap();
    has_one_more(2);
}
