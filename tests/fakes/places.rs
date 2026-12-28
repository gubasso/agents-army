//! The fake terminal and the fake desktop against the contract of their profiles.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::support::{BROWSER, World, wait_for};

/// Run one action as the program does: one JSON object in, one out.
fn act(world: &World, program: &str, action: &str, fields: Value) -> Result<Value, String> {
    let mut input = json!({ "schema_version": 1 });
    input
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    world.write("~/input.json", &input.to_string());
    world.install_shell_program(
        "act",
        "\"$1\" \"$2\" < ~/input.json > ~/output.json 2> ~/error\n",
    );
    let code = world
        .in_terminal(&["act", program, action])
        .wait_for_the_end();
    if code != 0 {
        return Err(world.read("~/error"));
    }
    Ok(serde_json::from_str(&world.read("~/output.json")).unwrap_or_default())
}

fn open(world: &World, window: Value, position: Value, session: &str, argv: &[&str]) -> Value {
    let env: &BTreeMap<String, String> = world.env();
    let input = json!({
        "window": window,
        "position": position,
        "title": session,
        "session": session,
        "dir": world.path("~/"),
        "commands": [argv],
        "env": env,
    });
    act(world, "lark", "open", input).unwrap()
}

#[test]
fn a_new_tab_stands_at_its_place_and_keeps_the_focus() {
    let world = World::before_setup();
    let first = open(
        &world,
        Value::Null,
        Value::Null,
        "captain",
        &["sleep", "100"],
    );
    let window = first["window"].clone();
    open(
        &world,
        window.clone(),
        Value::Null,
        "worker-b",
        &["sleep", "100"],
    );
    open(
        &world,
        window.clone(),
        json!(1),
        "worker-a",
        &["sleep", "100"],
    );

    assert_eq!(
        world.terminal.titles_beside("captain"),
        ["captain", "worker-a", "worker-b"]
    );
    assert_eq!(world.desktop.focus(), BROWSER);
    let list = act(&world, "lark", "list", json!({})).unwrap();
    let list = &list["windows"][0];
    assert_eq!(list["window"], window);
    assert_eq!(list["desktop_window"], first["desktop_window"]);
    assert_eq!(list["tabs"][1]["session"], "worker-a");
    assert_eq!(
        list["tabs"][1]["processes"][0]["command"],
        json!(["sleep", "100"])
    );
}

#[test]
fn the_focus_moves_only_with_its_action() {
    let world = World::before_setup();
    let tab = open(
        &world,
        Value::Null,
        Value::Null,
        "captain",
        &["sleep", "100"],
    );
    assert!(world.terminal.front().is_none());

    act(&world, "lark", "focus", tab.clone()).unwrap();
    assert_eq!(world.terminal.front().unwrap().title, "captain");
    assert_eq!(json!(world.desktop.focus()), tab["desktop_window"]);
}

#[test]
fn a_text_arrives_as_one_paste_and_the_screen_shows_it() {
    let world = World::before_setup();
    let mut tab = open(&world, Value::Null, Value::Null, "worker", &["claude"]);
    let agent = wait_for("agent in the tab", || world.agents().pop());
    agent.wait_until_idle();
    tab["pid"] = json!(agent.pid());
    let screen = act(&world, "lark", "screen", tab.clone()).unwrap();
    assert!(screen["text"].as_str().unwrap().contains("ready"));

    tab["text"] = json!("order: one\ntwo");
    act(&world, "lark", "type", tab.clone()).unwrap();
    wait_for("typed text", || {
        agent
            .context()
            .into_iter()
            .find(|entry| entry.text == "order: one\ntwo")
    });

    tab["text"] = json!("a \u{1b} code");
    assert!(
        act(&world, "lark", "type", tab.clone())
            .unwrap_err()
            .contains("control")
    );
    tab["pid"] = json!(1);
    assert!(
        act(&world, "lark", "screen", tab)
            .unwrap_err()
            .contains("no process 1")
    );
}

#[test]
fn a_tab_keeps_its_title_and_closes_with_its_program() {
    let world = World::before_setup();
    let tab = open(&world, Value::Null, Value::Null, "worker", &["claude"]);
    let agent = wait_for("agent in the tab", || world.agents().pop());
    agent.set_title("my own title");
    let shown = world.terminal.tab_of("worker");
    wait_for("title of the agent", || {
        (shown.main().title() == "my own title").then_some(())
    });
    assert_eq!(world.terminal.tab_of("worker").title, "worker");

    act(&world, "lark", "close", tab).unwrap();
    assert!(!agent.runs() || world.agents().is_empty());
    assert!(world.terminal.windows().is_empty());

    open(&world, Value::Null, Value::Null, "short", &["true"]);
    wait_for("end of the window", || {
        world.terminal.windows().is_empty().then_some(())
    });
}

#[test]
fn a_program_of_the_user_is_found_through_its_process() {
    let world = World::before_setup();
    world.install_shell_program("work", "claude\n");
    let tab = world.in_lark(&world.path("~/"), &["work"]);
    let agent = world.agent_on(tab.main());

    let list = act(&world, "lark", "list", json!({})).unwrap();
    let tab = &list["windows"][0]["tabs"][0];
    assert_eq!(tab["session"], Value::Null);
    let processes = tab["processes"].as_array().unwrap();
    assert!(
        processes
            .iter()
            .any(|process| process["pid"] == json!(agent.pid()))
    );
}

#[test]
fn a_window_goes_to_a_desktop_that_exists() {
    let world = World::before_setup();
    let tab = open(
        &world,
        Value::Null,
        Value::Null,
        "captain",
        &["sleep", "100"],
    );
    let window = &tab["desktop_window"];

    act(
        &world,
        "roost",
        "place",
        json!({ "window": window, "desktop": "5" }),
    )
    .unwrap();
    let list = act(&world, "roost", "desktops", json!({})).unwrap();
    assert_eq!(list["desktops"].as_array().unwrap().len(), 9);
    assert_eq!(
        list["windows"][1],
        json!({ "window": window, "desktop": "5" })
    );
    assert_eq!(world.desktop.focus(), BROWSER);

    let wrong = act(
        &world,
        "roost",
        "place",
        json!({ "window": window, "desktop": "11" }),
    );
    assert!(wrong.unwrap_err().contains("no desktop 11"));
    act(&world, "roost", "focus", json!({ "window": window })).unwrap();
    assert_eq!(json!(world.desktop.focus()), *window);
}
