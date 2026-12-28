//! The command `event` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use support::{AgentProfile, Wait, World, wait_for};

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

// VERIFIES agents:event-counts-for-its-own-session
#[test]
fn an_agent_inside_a_session_changes_nothing() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("heron"));
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Look for the cause.");
    world.wait_for_session("one", "state", "working");
    let inside: [&[&str]; 3] = [
        &["claude", "--once", "--", "A question."],
        &["sh", "-c", "claude --once -- 'A question.'; true"],
        &["heron", "--once", "--", "A question."],
    ];
    for words in inside {
        let _ = agent.run_program(words).ok();
        assert_eq!(world.session("one")["state"], "working", "{words:?}");
    }
    agent.end_turn();
    world.wait_for_session("one", "state", "idle");
}

/// An install with a package manager has this form: a script with the name of the
/// agent, which starts the binary with the same name.
// VERIFIES agents:event-counts-for-its-own-session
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
    let sessions = [
        ("one", "codex"),
        ("two", "codex-session"),
        ("three", "other-session"),
    ];
    for (name, own) in sessions {
        let words = ["open", "worker", "--new", "--name", name, "--agent", own];
        let _ = world.user_in(&shop.dir, &words).ok();
        world.wait_for_session(name, "state", "idle");
        let agent = world.agent(name);
        agent.start_turn("Look for the cause.");
        world.wait_for_session(name, "state", "working");
        let inner = ["codex", "--once", "--", "A question."];
        let _ = agent.run_program(&inner).ok();
        assert_eq!(world.session(name)["state"], "working");
        agent.wait_for_the_user(Wait::Permission);
        let _ = world.wait_for_item("stuck", Some(name));
    }
}

// VERIFIES agents:event-counts-for-its-own-session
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
    assert_eq!(world.session("one")["state"], "unknown");
    let _ = agent.run_program(&["sh", "-c", &shell]).ok();
    wait_for("end of the question", || done.exists().then_some(()));
    assert_eq!(world.session("one")["state"], "unknown");
    // The one of the session still counts.
    let _ = agent.run(&["event", "ended"]).ok();
    assert_eq!(world.session("one")["state"], "ended");
}

/// The shell of the background ends first, so the agent has no way up to the one of
/// the session.
// VERIFIES agents:event-counts-for-its-own-session
#[test]
fn an_agent_in_the_background_counts_only_after_the_end_of_the_first_one() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Look for the cause.");
    world.wait_for_session("one", "state", "working");
    let start = |go: &str, done: &str| {
        let work = format!(
            "while [ ! -e {go} ]; do sleep 0.05; done; claude --once -- 'A question.'; echo > {done}"
        );
        // The terminal of the session can close before it.
        let text = format!("trap '' HUP; (sh -c \"{work}\" >/dev/null 2>&1 </dev/null &)");
        let _ = agent.run_program(&["sh", "-c", &text]).ok();
    };
    let write = |name: &str| world.write(&shop.dir.join(name).display().to_string(), "");
    let is_there = |name: &str| shop.dir.join(name).exists().then_some(());
    start("go-one", "done-one");
    start("go-two", "done-two");
    write("go-one");
    wait_for("end of the first question", || is_there("done-one"));
    assert_eq!(world.session("one")["state"], "working");

    agent.kill();
    assert_eq!(world.session("one")["state"], "working");
    write("go-two");
    wait_for("end of the second question", || is_there("done-two"));
    assert_eq!(world.session("one")["state"], "ended");
}

// VERIFIES agents:event-counts-for-its-own-session
#[test]
fn an_agent_inside_one_of_the_user_changes_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let name = world.unknown_session(&shop.dir);
    agent.start_turn("Look for the cause.");
    world.wait_for_session(&name, "state", "working");
    let words = ["claude", "--once", "--", "A question."];
    let _ = agent.run_program(&words).ok();
    assert_eq!(world.session(&name)["state"], "working");
    agent.end_turn();
    world.wait_for_session(&name, "state", "idle");
}

/// The answer would come too late for the agent.
// VERIFIES agents:event-counts-for-its-own-session
#[test]
fn an_open_text_holds_no_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    // The other end of the text stays open while the shell waits.
    let event = "coproc { read -r; }; agents-army event prompt <&${COPROC[0]}";
    let _ = agent.run_program(&["bash", "-c", event]).ok();
    assert_eq!(world.session("one")["state"], "working");
}

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_shorter_context_changes_no_state() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.compact();
    assert_eq!(world.session("one")["state"], "idle");
    agent.start_turn("Go on.");
    agent.compact();
    assert_eq!(world.session("one")["state"], "working");
}
