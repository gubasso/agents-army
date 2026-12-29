//! The command `assign` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use support::{World, wait_for};

// VERIFIES questions:helper-takes-a-question
#[test]
fn an_aide_gets_the_whole_question_once() {
    let world = World::new();
    world.configure("[messages]\ninline = 100\n");
    let shop = world.project("shop");
    let captain = world.open("captain", "captain", &shop.dir);
    let aide = world.open_under(&captain, "aide-captain-shop", "aide", &shop.dir);
    let other = world.open_under(&captain, "aide-captain-other", "aide", &shop.dir);
    let worker = world.open_under(&captain, "worker", "worker", &shop.dir);
    let context = format!("Read this: {}, the end.", "x".repeat(500));
    let words = [
        "ask",
        "Which way?",
        "--context",
        &context,
        "--open",
        "--option",
        "left",
    ];
    let output = worker.run(&words).ok();
    let id = output.stdout.trim().strip_prefix("id=").unwrap().to_owned();

    // Each refusal changes nothing.
    let _ = captain
        .run(&["assign", &id, "worker"])
        .refused()
        .says("no aide");
    let _ = captain
        .run(&["assign", &id, "aide-captain-stp"])
        .refused()
        .says("aide-captain-shop");
    let _ = captain
        .run(&["assign", "d99", "aide-captain-shop"])
        .refused()
        .says("d99");
    let _ = worker.run(&["assign", &id, "aide-captain-shop"]).refused();
    let _ = aide.run(&["assign", &id, "aide-captain-shop"]).refused();

    let _ = captain
        .run(&["assign", &id, "aide-captain-shop"])
        .ok()
        .says("`aide-captain-shop`");
    let text = aide.wait_for_message("the end.");
    for part in [
        "Which way?",
        &context,
        "1. left",
        "`worker`",
        "agents-army answer",
    ] {
        assert!(text.contains(part), "no `{part}` in {text}");
    }
    let _ = captain
        .run(&["assign", &id, "aide-captain-shop"])
        .refused()
        .says("already");
    // The user can give it to another aide too.
    let _ = world.user(&["assign", &id, "aide-captain-other"]).ok();
    let _ = other.wait_for_message("the end.");
    let all = aide.messages().into_iter();
    assert_eq!(all.filter(|text| text.contains("the end.")).count(), 1);

    // The item still waits for the user, whose answer goes to the asker.
    assert_eq!(world.pending()[0]["id"], *id);
    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = worker.wait_for_message("answer: 1, left");
    wait_for("end of the turns", || {
        let messages = aide.messages();
        messages
            .iter()
            .all(|text| !text.contains("[answer to"))
            .then_some(())
    });
    let _ = world
        .user(&["assign", &id, "aide-captain-shop"])
        .refused()
        .says("answered");
}

// VERIFIES questions:helper-takes-a-question
#[test]
fn a_question_leaves_an_aide_that_never_started() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker", "worker", &shop.dir);
    let id = worker.ask("Which way?");
    let file = world.state_dir().join(format!("items/{id}.md"));
    let file = || std::fs::read_to_string(&file).unwrap();
    let words = [
        "open",
        "aide",
        "--new",
        "--name",
        "aide-captain-x",
        "--scope",
        "x",
        "--superior",
        "captain",
    ];
    let never_starts = |assign: &dyn Fn()| {
        let opening = world.hold_the_next_opening(false);
        let call = world.command(&words).dir(&shop.dir).start();
        opening.wait_until_it_starts();
        assign();
        assert!(file().contains("aide-captain-x"));
        opening.go_on();
        let _ = call.wait().failed();
        assert!(!file().contains("aide-captain-x"), "{}", file());
        assert!(file().contains("did not start"), "{}", file());
    };
    never_starts(&|| {
        let _ = captain.run(&["assign", &id, "aide-captain-x"]).ok();
    });
    let news = captain.wait_for_message("`aide-captain-x` did not start");
    assert!(news.contains(&id), "{news}");
    // The user reads it in the item.
    never_starts(&|| {
        let _ = world.user(&["assign", &id, "aide-captain-x"]).ok();
    });

    // The question still waits, and another aide can take it.
    assert_eq!(world.pending()[0]["id"], *id);
    let aide = world.open_under(&captain, "aide-captain-x", "aide", &shop.dir);
    let _ = captain.run(&["assign", &id, "aide-captain-x"]).ok();
    let _ = aide.wait_for_message("Which way?");
    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = worker.wait_for_message("[answer to");
    let all = captain.messages().into_iter();
    assert_eq!(all.filter(|text| text.contains("did not start")).count(), 1);
}
