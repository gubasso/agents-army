//! The command `event` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use support::{AgentProfile, World};

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn the_events_of_an_agent_give_its_state() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("worker-shop", "worker", &shop.dir);
    let state = |state: &str| world.wait_for_session("worker-shop", "state", state);
    agent.start_turn("Look at the cart.");
    state("working");
    agent.end_turn();
    state("idle");
    agent.end();
    state("ended");
}

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn an_agent_that_tells_no_turns_has_no_known_state() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("robin").without("turn_ended"));
    let words = ["open", "worker", "--agent=robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_session("worker-shop", "state", "unknown");
    let agent = world.agent("worker-shop");
    agent.start_turn("Look at the cart.");
    assert_eq!(world.session("worker-shop")["state"], "unknown");
    // Its end is an event of its own.
    agent.end();
    world.wait_for_session("worker-shop", "state", "ended");
}

// VERIFIES agents:event-counts-for-its-own-session
#[test]
fn an_event_changes_only_the_session_of_its_socket() {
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
    world.wait_for_session("one", "state", "working");
    assert_eq!(world.session("two")["state"], "idle");
    // A text that nobody can read still counts as the event.
    let _ = one.run_with_stdin(&["event", "turn_ended"], "no JSON").ok();
    world.wait_for_session("one", "state", "idle");
}

/// An agent can stop when one of its commands fails.
// VERIFIES agents:event-counts-for-its-own-session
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
    // An agent of the user that no session started.
    assert_eq!(world.user(&["event", "prompt"]).ok().stdout, "");
    let alone = world.command(&["event", "prompt"]);
    let alone = alone.without_env("XDG_RUNTIME_DIR").run().ok();
    let _ = alone.error_says("XDG_RUNTIME_DIR");
    assert_eq!(world.session("worker-shop")["state"], "idle");

    world.service.stop();
    assert_eq!(agent.run(&["event", "turn_ended"]).ok().stdout, "");
}
