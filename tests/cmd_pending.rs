//! The command `pending` of the real binary, with the sessions that are stuck.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use serde_json::Value;
use support::{Agent, AgentProfile, Wait, World, never_within, wait_for};

/// The user opens a session with this agent, and it is idle.
fn open(world: &World, dir: &Path, name: &str, agent: &str) -> Agent {
    let words = ["open", "worker", "--new", "--name", name, "--agent", agent];
    let _ = world.user_in(dir, &words).ok();
    let agent = world.agent(name);
    let _ = agent.wait_until_idle();
    agent
}

fn wait_for_no_item(world: &World) {
    wait_for("end of each item", || {
        world.pending().is_empty().then_some(())
    });
}

// VERIFIES inbox:one-place-for-everything
#[test]
fn each_reader_gets_its_form() {
    let world = World::new();
    let shop = world.project("shop");
    assert_eq!(world.user(&["pending"]).ok().stdout, "");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &shop.dir);
    one.start_turn("Go on.");
    one.wait_for_the_user(Wait::Dialog);
    let first = world.wait_for_item("stuck", Some("one"));
    two.start_turn("Go on.");
    two.wait_for_the_user(Wait::Permission);
    let second = world.wait_for_item("stuck", Some("two"));
    assert_eq!(first["mark"], Value::Null);
    assert_eq!(first["box"], "inbox");
    let since = first["since"].as_str().unwrap();
    assert_eq!(since.len(), "2026-12-28T09:12:00Z".len(), "{since}");
    assert_ne!(first["id"], second["id"]);
    // The oldest item comes first, and a session sees the same ones.
    assert_eq!(world.pending(), [first.clone(), second]);
    let own = two.run(&["pending", "--json"]).ok().json();
    assert_eq!(own["items"].as_array().unwrap().len(), 2);

    // A person reads the time of the own time zone, which is a day ahead here.
    let list = world.command(&["pending"]).env("TZ", "ZONE-24").run().ok();
    let time = since.parse::<Timestamp>().unwrap() + Duration::from_hours(24);
    let time = time.strftime("%Y-%m-%d %H:%M").to_string();
    let line: Vec<&str> = list.stdout.lines().next().unwrap().split('\t').collect();
    let id = first["id"].as_str().unwrap();
    assert_eq!(line, [id, "stuck", "one", "dialog: one", "-", &time]);
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn a_wait_keeps_its_item_until_the_agent_goes_on() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    let first = world.wait_for_item("stuck", Some("one"));
    agent.wait_for_the_user(Wait::Permission);
    assert_eq!(world.pending(), std::slice::from_ref(&first));
    // The state holds the item, whatever happens to the service.
    world.service.crash();
    wait_for("same item after the crash", || {
        let output = world.user(&["pending", "--json"]);
        let items = (output.code == 0).then(|| output.json()["items"].clone())?;
        (items == Value::from(vec![first.clone()])).then_some(())
    });
    let _ = agent.run(&["event", "tool"]).ok();
    assert_eq!(world.pending(), [] as [Value; 0]);
    assert_eq!(world.session("one")["state"], "working");
    // The next wait is another item.
    agent.wait_for_the_user(Wait::Permission);
    let next = world.wait_for_item("stuck", Some("one"));
    assert_ne!(next["id"], first["id"]);
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn a_menu_of_a_tool_waits_with_any_text() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let long = "x".repeat(3 * 1024 * 1024);
    let tool = |name: &str| format!("{{\"tool_name\": \"{name}\", \"input\": \"{long}\"}}");
    let _ = agent
        .run_with_stdin(&["event", "tool"], &tool("write_file"))
        .ok();
    assert_eq!(world.session("one")["state"], "working");
    let _ = agent
        .run_with_stdin(&["event", "tool"], &tool("ask_user"))
        .ok();
    assert_eq!(world.pending()[0]["title"], "menu: one");
    // Fields of a wrong type tell no kind, and the event still counts.
    for text in ["{\"reason\": [1]}", "[]", "\"x\"", "no JSON", ""] {
        let _ = agent.run(&["event", "prompt"]).ok();
        let _ = agent.run_with_stdin(&["event", "needs_user"], text).ok();
        assert_eq!(world.pending()[0]["title"], "unknown: one", "{text}");
    }
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn the_end_of_the_agent_ends_its_item() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    // Another program of the session goes on after the agent.
    let _ = agent
        .run_program(&["sh", "-c", "sleep 60 >/dev/null 2>&1 &"])
        .ok();
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Menu);
    let _ = world.wait_for_item("stuck", Some("one"));
    agent.kill();
    wait_for_no_item(&world);
    assert_eq!(world.session("one")["state"], "ended");
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn an_agent_of_the_user_is_stuck_too() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let name = world.unknown_session(&shop.dir);
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    let item = world.wait_for_item("stuck", Some(&name));
    assert_eq!(item["title"], format!("permission: {name}"));
    assert_eq!(world.session(&name)["state"], "stuck");
    let _ = agent.run(&["event", "tool"]).ok();
    assert_eq!(world.pending(), [] as [Value; 0]);
    agent.wait_for_the_user(Wait::Permission);
    let _ = world.wait_for_item("stuck", Some(&name));
    agent.kill();
    wait_for_no_item(&world);
}

// VERIFIES agents:missing-events-are-found
#[test]
fn an_event_ends_the_item_about_missing_ones() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    let agent = open(&world, &shop.dir, "one", "robin");
    // The name of one session is the start of the name of the other one.
    let _ = open(&world, &shop.dir, "one-more", "robin");
    agent.start_turn("Go on.");
    agent.end_turn();
    let item = world.wait_for_item("stuck", Some("one"));
    assert_eq!(item["title"], "events: agents-army agent settings robin");
    assert_eq!(world.session("one")["state"], "stuck");
    // Nothing tells that the first turn of the other one is over.
    let time = Duration::from_secs(5);
    never_within(time, "second item", || {
        let items = world.pending();
        (items.len() != 1).then_some(items)
    });
    let _ = agent.run(&["event", "prompt"]).ok();
    assert_eq!(world.pending(), [] as [Value; 0]);
    assert_eq!(world.session("one")["state"], "working");
}

/// The id of the agent is the name of no profile.
// VERIFIES agents:missing-events-are-found
#[test]
fn an_agent_with_another_id_than_its_profile_is_silent_too() {
    let world = World::new();
    world.install_disabled_agent(&AgentProfile::new("robin").without_its_settings());
    world.enable_agent("mine", &["robin"], "robin");
    let shop = world.project("shop");
    let agent = open(&world, &shop.dir, "one", "mine");
    agent.start_turn("Go on.");
    agent.end_turn();
    let item = world.wait_for_item("stuck", Some("one"));
    assert_eq!(item["title"], "events: agents-army agent settings mine");
}

// VERIFIES agents:missing-events-are-found
#[test]
fn the_end_of_a_silent_agent_ends_its_item() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    let agent = open(&world, &shop.dir, "one", "robin");
    agent.start_turn("Go on.");
    let _ = world.wait_for_item("stuck", Some("one"));
    agent.kill();
    wait_for_no_item(&world);
    assert_eq!(world.session("one")["state"], "ended");
}

// VERIFIES agents:missing-events-are-found
#[test]
fn the_end_of_another_program_ends_no_item() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    // It is older than the agent, and holds the variable of the same session.
    let socket = world.runtime_dir().join("sessions/one/sock");
    let mut other = std::process::Command::new("sleep")
        .arg("600")
        .env("AGENTS_ARMY_SOCKET", socket)
        .spawn()
        .unwrap();
    let agent = open(&world, &shop.dir, "one", "robin");
    agent.start_turn("Go on.");
    agent.end_turn();
    let _ = world.wait_for_item("stuck", Some("one"));
    other.kill().unwrap();
    other.wait().unwrap();
    never_within(Duration::from_millis(1500), "the end of the item", || {
        world.pending().is_empty().then_some(())
    });
    agent.kill();
    wait_for_no_item(&world);
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn a_damaged_number_stops_no_item() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let file = world.state_dir().join("waits.json");
    std::fs::write(&file, "no number").unwrap();
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Menu);
    let _ = world.wait_for_item("stuck", Some("one"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "no number");
}

// VERIFIES agents:missing-events-are-found
#[test]
fn an_older_conversation_tells_nothing_about_a_new_session() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    world.long_turns_from_the_start("robin");
    // An earlier session had the same name, and its first turn is over.
    let scratch = world.state_dir().join("scratch/one");
    let old = format!(
        "{{\"role\": \"user\", \"text\": \"Your folder is `{}`.\"}}\n\
         {{\"role\": \"agent\", \"text\": \"Yes.\"}}\n\
         {{\"role\": \"user\", \"text\": \"Go on.\"}}\n",
        scratch.display()
    );
    let words = ["open", "worker", "--name", "one", "--agent", "robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert!(scratch.is_dir());
    let _ = wait_for("new conversation", || {
        fs::read_dir(world.path("~/.robin/sessions")).ok()?.next()
    });
    // Several files, so that one of them is found before the new conversation.
    let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);
    for number in 0..8 {
        let path = format!("~/.robin/sessions/old-{number}.jsonl.new");
        world.write(&path, &old);
        let path = world.path(&path);
        let file = File::options().append(true).open(&path).unwrap();
        file.set_modified(an_hour_ago).unwrap();
        fs::rename(&path, path.with_extension("")).unwrap();
    }
    never_within(Duration::from_secs(4), "item of a first turn", || {
        world.pending().first().cloned()
    });
}
