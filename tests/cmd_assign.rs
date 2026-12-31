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
    let captain = world.open("chief", "captain", &shop.dir);
    let aide = world.open_under(&captain, "aide-chief-shop", "aide", &shop.dir);
    let other = world.open_under(&captain, "aide-chief-other", "aide", &shop.dir);
    let worker = world.open_under(&captain, "hand", "worker", &shop.dir);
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
        .run(&["assign", &id, "hand"])
        .refused()
        .says("no aide");
    let _ = captain
        .run(&["assign", &id, "aide-chief-stp"])
        .refused()
        .says("aide-chief-shop");
    let _ = captain
        .run(&["assign", "d99", "aide-chief-shop"])
        .refused()
        .says("d99");

    // The asker is not the superior of the aide.
    let _ = worker
        .run(&["assign", &id, "aide-chief-shop"])
        .ok()
        .says("`aide-chief-shop`");
    let text = aide.wait_for_message("the end.");
    for part in [
        "Which way?",
        &context,
        "1. left",
        "`hand`",
        "agents-army answer",
    ] {
        assert!(text.contains(part), "no `{part}` in {text}");
    }
    let _ = captain
        .run(&["assign", &id, "aide-chief-shop"])
        .refused()
        .says("already");
    // The user can give it to another aide too.
    let _ = world.user(&["assign", &id, "aide-chief-other"]).ok();
    let _ = other.wait_for_message("the end.");
    let all = aide.messages().into_iter();
    assert_eq!(all.filter(|text| text.contains("the end.")).count(), 1);

    // The item still waits for the user, whose answer goes to the asker.
    assert_eq!(world.pending()[0]["id"], *id);
    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = worker.wait_for_message("answer:\n> 1, left");
    wait_for("end of the turns", || {
        let messages = aide.messages();
        messages
            .iter()
            .all(|text| !text.contains("[answer to"))
            .then_some(())
    });
    let _ = world
        .user(&["assign", &id, "aide-chief-shop"])
        .refused()
        .says("answered");
}

// VERIFIES questions:helper-takes-a-question
// VERIFIES messages:ended-receiver-is-reported
#[test]
fn an_aide_that_does_not_run_keeps_the_question_for_its_next_start() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("chief", "captain", &shop.dir);
    let first = world.open_under(&captain, "aide-chief-one", "aide", &shop.dir);
    let second = world.open_under(&captain, "aide-chief-two", "aide", &shop.dir);
    let id = captain.ask("Which way?");
    let _ = captain.run(&["assign", &id, "aide-chief-one"]).ok();
    let _ = first.wait_for_message("Which way?");
    second.end();
    world.wait_for_soldier("aide-chief-two", "state", "ended");
    let _ = first
        .run(&["assign", &id, "aide-chief-two"])
        .ok()
        .says("`aide-chief-two` does not run");
    let file = world.state_dir().join(format!("items/{id}.md"));
    let file = std::fs::read_to_string(file).unwrap();
    for name in ["aide-chief-one", "aide-chief-two"] {
        assert!(
            file.contains(&format!("`{name}` has the question now")),
            "{file}"
        );
    }
    let _ = captain
        .run(&["assign", &id, "aide-chief-two"])
        .refused()
        .says("already");
}

// VERIFIES questions:helper-takes-a-question
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_refused_question_for_an_aide_needs_no_number_of_a_message() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let _ = world.open_under(&captain, "aide-captain-shop-two", "aide", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let ended = worker.ask("Which way?");
    let _ = world.user(&["answer", &ended, "1"]).ok();
    let open = worker.ask("Which door?");
    let _ = captain
        .run(&["assign", &open, "aide-captain-shop-one"])
        .ok();
    world.service.stop();
    let folder = world.state_dir().join("messages");
    std::fs::write(folder.join("last-number"), "x").unwrap();
    std::fs::create_dir(folder.join("77.json")).unwrap();
    world.start_service();
    for (agent, id, aide, cause) in [
        (
            &captain,
            "d99",
            "aide-captain-shop-two",
            "no question has the id",
        ),
        (
            &captain,
            &open,
            "aide-captain-shop-three",
            "no soldier has the name",
        ),
        (&captain, &open, "worker-shop", "is no aide"),
        (&captain, &ended, "aide-captain-shop-two", "answered"),
        (&captain, &open, "aide-captain-shop-one", "already"),
    ] {
        let shown = agent.run(&["assign", id, aide]).refused();
        let _ = shown.error_says(cause).never_says("last-number");
    }
    // This one needs a number.
    let shown = captain
        .run(&["assign", &open, "aide-captain-shop-two"])
        .ends_with(1);
    let _ = shown.error_says("last-number");
}

// VERIFIES questions:helper-takes-a-question
#[test]
fn a_question_leaves_an_aide_that_never_started() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("chief", "captain", &shop.dir);
    let worker = world.open_under(&captain, "hand", "worker", &shop.dir);
    let id = worker.ask("Which way?");
    let file = world.state_dir().join(format!("items/{id}.md"));
    let file = || std::fs::read_to_string(&file).unwrap();
    let words = [
        "open",
        "aide",
        "--new",
        "--name",
        "aide-chief-x",
        "--scope",
        "x",
        "--superior",
        "chief",
    ];
    let never_starts = |assign: &dyn Fn()| {
        let opening = world.hold_the_next_opening(false);
        let call = world.command(&words).dir(&shop.dir).start();
        opening.wait_until_it_starts();
        assign();
        assert!(file().contains("aide-chief-x"));
        opening.go_on();
        let _ = call.wait().failed();
        assert!(!file().contains("aide-chief-x"), "{}", file());
        assert!(file().contains("did not start"), "{}", file());
    };
    never_starts(&|| {
        let _ = captain.run(&["assign", &id, "aide-chief-x"]).ok();
    });
    let news = captain.wait_for_message("`aide-chief-x` did not start");
    assert!(news.contains(&id), "{news}");
    // The user reads it in the item.
    never_starts(&|| {
        let _ = world.user(&["assign", &id, "aide-chief-x"]).ok();
    });

    // The question still waits, and another aide can take it.
    assert_eq!(world.pending()[0]["id"], *id);
    let aide = world.open_under(&captain, "aide-chief-x", "aide", &shop.dir);
    let _ = captain.run(&["assign", &id, "aide-chief-x"]).ok();
    let _ = aide.wait_for_message("Which way?");
    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = worker.wait_for_message("[answer to");
    let all = captain.messages().into_iter();
    assert_eq!(all.filter(|text| text.contains("did not start")).count(), 1);
}
