//! The rules of `_docs/specs/SPEC-closing.md`.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::dashboard;
use crate::handoff::ready;
use crate::support::{
    Agent, AgentProfile, BRIEF, Output, Pty, World, is_running, never_within, wait_for, wait_up_to,
};

#[track_caller]
fn add_task(owner: &Agent, id: &str) {
    let words = [
        "task",
        "add",
        id,
        "--summary",
        "A part.",
        "--order",
        "Do it.",
        "--done-when",
        "It works.",
    ];
    let _ = owner.run(&words).ok();
}

/// Add a task, start it, and give its worker.
#[track_caller]
fn worker_of(world: &World, owner: &Agent, id: &str) -> Agent {
    add_task(owner, id);
    let _ = owner.run(&["task", "start", id]).ok();
    let name = format!("worker-{id}");
    world.wait_for_session(&name, "state", "idle");
    world.agent(&name)
}

#[track_caller]
fn task_status(owner: &Agent, id: &str) -> String {
    let task = owner.run(&["task", "show", id, "--json"]).ok().json();
    task["task"]["status"].as_str().unwrap().to_owned()
}

/// An authorization that the user gave.
#[track_caller]
fn authorized(world: &World, agent: &Agent, action: &str) -> String {
    let words = ["ask", "Can I do this?", "--authorize", action];
    let output = agent.run(&words).ok();
    let id = output
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("id="));
    let id = id.unwrap_or_else(|| panic!("no line `id=` in {output}"));
    let _ = world.user(&["answer", id, "1"]).ok();
    id.to_owned()
}

fn is_listed(world: &World, session: &str) -> bool {
    world.session_names().iter().any(|name| name == session)
}

#[track_caller]
fn ends(world: &World, agent: &Agent) {
    let name = agent.session().unwrap().to_owned();
    agent.kill();
    world.wait_for_session(&name, "state", "ended");
}

// VERIFIES closing:retirement-waits-for-the-report
#[test]
fn retirement_waits_for_the_report() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let before = worker.messages().len();
    worker.long_turns(true);
    worker.on_next_message(&["message", "captain-shop", "done: the login works"]);
    let retire = captain.start(&["retire", "worker-login"], "");
    let _ = captain.wait_for_message("done: the login works");
    // The report is there, and its turn goes on.
    assert!(worker.runs());
    assert!(is_listed(&world, "worker-login"));
    assert_eq!(worker.messages().len(), before + 1);
    worker.end_turn();
    let _ = retire.wait().ok();
    assert!(!is_listed(&world, "worker-login"));
    assert!(!worker.runs());

    // Another message is no report, and the time of the wait passes.
    let worker = world.open_under(&captain, "worker-cart", "worker", &shop.dir);
    worker.on_next_message(&["message", "captain-shop", "info: the cart is red"]);
    let words = ["retire", "worker-cart", "--wait", "2s"];
    let _ = captain
        .run(&words)
        .refused()
        .error_says("closing/no-report");
    let _ = captain.wait_for_message("info: the cart is red");
    assert!(worker.runs());
    world.wait_for_session("worker-cart", "state", "idle");

    // The report goes to the superior, also when the user retires the session.
    worker.on_next_message(&["message", "captain-shop", "done: the cart works"]);
    let _ = world.user(&["retire", "worker-cart"]).ok();
    let _ = captain.wait_for_message("done: the cart works");
    assert!(!is_listed(&world, "worker-cart"));

    // A session that ended sends none.
    let worker = world.open_under(&captain, "worker-form", "worker", &shop.dir);
    let before = worker.messages();
    ends(&world, &worker);
    let _ = captain.run(&["retire", "worker-form"]).ok();
    assert!(!is_listed(&world, "worker-form"));
    assert_eq!(worker.messages(), before);

    // Neither does one that has to go now.
    let worker = worker_of(&world, &captain, "add-login");
    let before = worker.messages();
    let _ = captain.run(&["retire", "worker-add-login", "--now"]).ok();
    assert!(!is_listed(&world, "worker-add-login"));
    assert!(!worker.runs());
    assert_eq!(worker.messages(), before);
    assert_eq!(task_status(&captain, "add-login"), "todo");
    let worker = world.open_under(&captain, "worker-slow", "worker", &shop.dir);
    worker.start_turn("Look for the cause.");
    world.wait_for_session("worker-slow", "state", "working");
    // A turn that runs still ends first.
    let words = ["retire", "worker-slow", "--now", "--wait", "1m"];
    let retire = captain.start(&words, "");
    never_within(Duration::from_secs(1), "the end of the turn", || {
        (!worker.runs()).then_some(())
    });
    worker.end_turn();
    let _ = retire.wait().ok();
    assert!(!worker.runs());
    assert!(!is_listed(&world, "worker-slow"));
}

// VERIFIES closing:open-work-stops-a-retirement
#[test]
fn open_work_stops_a_retirement() {
    let world = World::new();
    world.install_command("push");
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let question = captain.ask("Which way?");
    let order = authorized(&world, &general, "retire captain-shop");
    // The name of the session itself says nothing about its work.
    let names = |output: Output, session: &str, pieces: &[&str]| {
        let output = output.refused().error_says("closing/open-work");
        let text = output.stderr.replace(session, "");
        for piece in pieces {
            assert!(text.contains(piece), "no `{piece}` in {output}");
        }
        assert_ne!(world.session(session)["state"], "ended");
        assert!(world.agent(session).runs());
    };
    let words = ["retire", "captain-shop", "--order", &order];
    let both = ["worker-shop", question.as_str()];
    names(general.run(&words), "captain-shop", &both);
    names(
        world.user(&["retire", "captain-shop", "--now"]),
        "captain-shop",
        &both,
    );

    let lead = world.open("captain-blog", "captain", &blog.dir);
    add_task(&lead, "paint-it");
    let sender = world.open("sender", "worker", &blog.dir);
    sender.send_script("push-it", &["push"]);
    let waiter = world.open("waiter", "worker", &blog.dir);
    let _ = waiter.run(&["handoff", "new", "--for", "reboot"]).ok();
    let list = waiter.run(&["handoff", "list", "--json"]).ok().json();
    let handoff = list["handoffs"][0]["id"].as_str().unwrap().to_owned();
    let cases = [
        ("captain-blog", "paint-it"),
        ("sender", "push-it"),
        ("waiter", handoff.as_str()),
    ];
    for (session, piece) in cases {
        names(world.user(&["retire", session]), session, &[piece]);
        names(world.user(&["retire", session, "--now"]), session, &[piece]);
    }
    // A script that runs did not end either.
    let run = world.command(&["run", "sender/push-it", "--yes"]).start();
    let push = world.running_command("push");
    names(
        world.user(&["retire", "sender", "--now"]),
        "sender",
        &["push-it"],
    );
    push.end(0);
    let _ = run.wait().ok();
    let _ = world.user(&["retire", "sender", "--now"]).ok();

    // A task in `doing` stops only a retirement that is not for now.
    let worker = worker_of(&world, &lead, "add-login");
    let session = "worker-add-login";
    names(lead.run(&["retire", session]), session, &["add-login"]);
    let words = ["task", "report", "--result", "It works."];
    let _ = worker.run(&words).ok();
    assert_eq!(task_status(&lead, "add-login"), "review");
    names(lead.run(&["retire", session]), session, &["add-login"]);
    names(
        lead.run(&["retire", session, "--now"]),
        session,
        &["add-login"],
    );
    let _ = lead.run(&["task", "close", "add-login"]).ok();
    let _ = lead.run(&["retire", session, "--now"]).ok();
    assert!(!is_listed(&world, session));
}

// VERIFIES closing:go-before-a-close
#[test]
fn go_before_a_close() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let _ = world.open_under(&general, "aide-news", "aide", &shop.dir);
    let of_the_captain = "aide-captain-shop-login";
    let _ = world.open_under(&captain, of_the_captain, "aide", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&blog.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    by_hand.start_turn("Hello.");
    by_hand.end_turn();
    let name = world.unknown_session(&blog.dir);
    let before = world.sessions();
    let agents: Vec<i32> = world.agents().iter().map(Agent::pid).collect();
    let refuses = |caller: &Agent, words: &[&str]| {
        let output = caller.run(words).refused();
        let output = output.error_says("closing/needs-the-user");
        let _ = output.says("agents-army ask --authorize");
    };

    refuses(&general, &["retire", "captain-shop"]);
    refuses(&general, &["retire", "captain-shop", "--now"]);
    refuses(
        &general,
        &["promote", "captain-shop", "captain", "--name", "head"],
    );
    for session in ["captain-shop", "colonel-move", "aide-news"] {
        refuses(&general, &["restart", session]);
    }
    refuses(&captain, &["retire", of_the_captain]);
    refuses(&captain, &["restart", of_the_captain]);
    refuses(&general, &["adopt", &name, "captain"]);
    // Only the user stands above the general, and nobody restarts it alone.
    let _ = general.run(&["restart", "general"]).refused();
    assert_eq!(world.sessions(), before);
    let now: Vec<i32> = world.agents().iter().map(Agent::pid).collect();
    assert_eq!(now, agents);

    // The authorization is for its own action.
    let order = authorized(&world, &general, "restart captain-shop");
    refuses(&general, &["retire", "captain-shop", "--order", &order]);
    let _ = general
        .run(&["restart", "captain-shop", "--order", &order])
        .ok();
    assert_ne!(world.agent("captain-shop").pid(), captain.pid());
    world.wait_for_session("captain-shop", "state", "idle");
    refuses(&general, &["restart", "captain-shop", "--order", &order]);

    // The user needs none, and neither does a worker of the general.
    let _ = world.user(&["restart", "captain-shop"]).ok();
    let worker = world.open_under(&general, "worker-shop", "worker", &shop.dir);
    let _ = general.run(&["restart", "worker-shop"]).ok();
    assert_ne!(world.agent("worker-shop").pid(), worker.pid());
}

/// The user types a text into the tab of a session, and does not send it.
#[track_caller]
fn type_into(world: &World, session: &str, text: &str) {
    let tab = world.terminal.tab_of(session);
    tab.main().keys(text);
    let _ = tab.main().shows(text);
}

// VERIFIES closing:unsent-text-stops-a-close
#[test]
fn unsent_text_stops_a_close() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("input_line"));
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let order = authorized(&world, &general, "restart captain-shop");
    let text = "please also check";
    type_into(&world, "captain-shop", text);

    let stops = |output: Output| {
        let output = output.refused().error_says("closing/unsent-text");
        let _ = output.says(text);
        assert!(captain.runs());
        let item = world.wait_for_item("stuck", Some("captain-shop"));
        assert_eq!(item["title"], format!("draft: {text}"));
        let _ = world.terminal.tab_of("captain-shop").main().shows(text);
    };
    let restart = ["restart", "captain-shop", "--order", &order];
    stops(general.run(&restart));
    stops(world.user(&["restart", "captain-shop"]));
    stops(world.user(&["retire", "captain-shop", "--now"]));

    // The user clears the line, and the authorization still serves.
    world.terminal.tab_of("captain-shop").main().keys("\x15");
    wait_for("end of the stuck item", || {
        let items = world.pending();
        let stuck = items.iter().any(|item| item["kind"] == "stuck");
        (!stuck).then_some(())
    });
    let _ = general.run(&restart).ok();
    assert!(!captain.runs());

    // This agent cannot show its line, so the program asks the user.
    let folder = shop.dir.display().to_string();
    let words = [
        "open",
        "worker",
        &folder,
        "--name",
        "worker-robin",
        "--agent",
        "robin",
        "--brief",
        "-",
    ];
    let captain = world.agent("captain-shop");
    let _ = captain.run_with_stdin(&words, crate::support::BRIEF).ok();
    world.wait_for_session("worker-robin", "state", "idle");
    let worker = world.agent("worker-robin");
    a_no_or_no_answer_stops_the_close(&world, &shop.dir, &worker);
    a_refresh_asks_too(&world, &worker);
    let worker = world.agent("worker-robin");
    let close = captain.start(&["retire", "worker-robin", "--now"], "");
    let _ = world.user(&["answer", &question(&world), "1"]).ok();
    let _ = close.wait().ok();
    assert!(!worker.runs());
    assert!(!is_listed(&world, "worker-robin"));
}

/// The one question of the program itself about a close.
#[track_caller]
fn question(world: &World) -> String {
    let item = world.wait_for_item("decision", None);
    assert!(item["session"].is_null(), "{item}");
    assert_eq!(world.pending().len(), 1, "{item}");
    item["id"].as_str().unwrap().to_owned()
}

/// The agent of `worker` cannot show its input line.
#[track_caller]
fn a_no_or_no_answer_stops_the_close(world: &World, dir: &Path, worker: &Agent) {
    let by_hand = world.agent_on(world.in_lark(dir, &["robin"]).main());
    let _ = by_hand.wait_until_idle();
    by_hand.start_turn("Hello.");
    by_hand.end_turn();
    let unknown = world.unknown_session(dir);
    let adopt = ["adopt", &unknown, "worker", "--name", "worker-hand"];
    let before = world.sessions();
    let mut last = String::new();
    for (words, agent) in [
        (&["retire", "worker-robin", "--now"][..], worker),
        (&["restart", "worker-robin"], worker),
        (&["promote", "worker-robin", "lieutenant"], worker),
        (&adopt, &by_hand),
    ] {
        let mut close = world.command(words).start();
        last = question(world);
        never_within(Duration::from_secs(1), "close with no answer", || {
            (!close.runs() || !agent.runs()).then_some(())
        });
        if words[0] == "retire" {
            let inbox = dashboard::open(world, &[&last]);
            let _ = inbox.wait_until("both options", |screen| {
                let has = |number: char, word: &str| {
                    let mut lines = screen.lines().map(str::to_lowercase);
                    lines.any(|line| line.contains(number) && line.contains(word))
                };
                has('1', "close") && has('2', "keep")
            });
            dashboard::leave(&inbox);
        }
        let _ = world.user(&["answer", &last, "2"]).ok();
        let _ = close.wait().refused().error_says("closing/unsent-text");
        assert!(agent.runs(), "after {words:?}");
        assert_eq!(world.sessions(), before, "after {words:?}");
        assert!(world.pending().is_empty(), "after {words:?}");
    }

    // The time of the wait ends with no answer.
    for words in [
        &["retire", "worker-robin", "--now", "--wait", "10s"][..],
        &["restart", "worker-robin", "--wait", "10s"],
    ] {
        let close = world.command(words).start();
        let id = question(world);
        assert_ne!(id, last);
        let _ = close.wait().refused().error_says("closing/unsent-text");
        assert!(worker.runs());
        assert!(world.pending().is_empty(), "after {words:?}");
        let _ = world.user(&["answer", &id, "1"]).refused();
    }
    by_hand.end();
}

#[track_caller]
fn a_refresh_asks_too(world: &World, worker: &Agent) {
    let story = "## Goal\n\nThe shop works.\n\n## Done\n\nNone\n\n## Findings\n\n\
        None\n\n\
    ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n## Words of the user\n\nNone\n";
    let refresh = || {
        worker.start_turn("Go on in a fresh context.");
        let _ = worker.run(&["refresh"]).ok();
        worker.end_turn();
        let id = question(world);
        never_within(Duration::from_secs(1), "end with no answer", || {
            (!worker.runs()).then_some(())
        });
        id
    };
    let _ = worker.run(&["handoff", "new"]).ok();
    let _ = worker
        .run_with_stdin(&["handoff", "story", "-"], story)
        .ok();
    let ends = || {
        wait_for("end of the question", || {
            world.pending().is_empty().then_some(())
        });
    };
    let _ = world.user(&["answer", &refresh(), "2"]).ok();
    ends();
    never_within(Duration::from_secs(1), "another try", || {
        (!worker.runs() || !world.pending().is_empty()).then_some(())
    });
    // The same handoff serves the next request.
    let list = worker.run(&["handoff", "list", "--json"]).ok().json();
    let state = |entry: &Value| entry["state"].clone();
    let states: Vec<Value> = list["handoffs"]
        .as_array()
        .unwrap()
        .iter()
        .map(state)
        .collect();
    assert_eq!(states, ["waiting"], "{list}");
    // The same request asks again, and so does the next restart.
    let _ = world.user(&["answer", &refresh(), "2"]).ok();
    ends();
    let restart = world.command(&["restart", "worker-robin"]).start();
    let _ = world.user(&["answer", &question(world), "1"]).ok();
    let _ = restart.wait().ok();
    wait_for("second generation", || {
        (world.session("worker-robin")["generation"] == 2).then_some(())
    });
    assert!(!worker.runs());
    ends();
    let _ = world.agent("worker-robin").wait_until_idle();
}

// VERIFIES closing:close-waits-for-the-turn
#[test]
fn close_waits_for_the_turn() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let busy = |agent: &Agent| {
        agent.start_turn("Look for the cause.");
        world.wait_for_session("worker-shop", "state", "working");
    };
    busy(&worker);
    let mut restart = world.command(&["restart", "worker-shop"]).start();
    never_within(Duration::from_secs(1), "the end of the turn", || {
        (!restart.runs() || !worker.runs()).then_some(())
    });
    worker.end_turn();
    let _ = restart.wait().ok();
    let again = world.agent("worker-shop");
    assert_ne!(again.pid(), worker.pid());
    assert!(!is_running(worker.pid()));
    assert_eq!(again.conversation(), worker.conversation());

    // The turn goes on after the time of the wait.
    world.wait_for_session("worker-shop", "state", "idle");
    busy(&again);
    let words = ["restart", "worker-shop", "--wait", "1s"];
    let refused = captain.run(&words).refused();
    let _ = refused.error_says("closing/still-working");
    assert!(again.runs());
    again.end_turn();
    world.wait_for_session("worker-shop", "state", "idle");

    // Here the report is there, and only the turn is missing.
    again.long_turns(true);
    again.on_next_message(&["message", "captain-shop", "done: the shop works"]);
    let words = ["retire", "worker-shop", "--wait", "8s"];
    let refused = captain.run(&words).refused();
    let _ = refused.error_says("closing/still-working");
    let _ = captain.wait_for_message("done: the shop works");
    assert!(again.runs());
    assert!(is_listed(&world, "worker-shop"));

    // With `--now`, the turn ends first where the time allows it, and the end
    // of the time refuses nothing.
    let words = ["retire", "worker-shop", "--now", "--wait", "3s"];
    let retire = captain.start(&words, "");
    never_within(Duration::from_secs(1), "the end of the turn", || {
        (!again.runs()).then_some(())
    });
    let _ = retire.wait().ok();
    assert!(!again.runs());
}

/// A program of the user still runs, and shows the text that no file holds.
#[track_caller]
fn runs_on_with(program: &Pty, text: &str) {
    assert_eq!(program.end(), None, "the program beside the agent ended");
    assert!(program.screen().contains(text), "{}", program.screen());
}

// VERIFIES closing:restart-keeps-the-place
#[test]
fn restart_keeps_the_place() {
    let world = World::new();
    world.configure("[places]\ndesktop = \"roost\"\n");
    let shop = world.project("shop");
    let words = ["open", "captain", "--new", "--desktop", "3", "--brief", "-"];
    let command = world.command(&words);
    let _ = command.dir(&shop.dir).stdin(BRIEF).run().ok();
    world.wait_for_session("captain-shop", "state", "idle");
    let captain = world.agent("captain-shop");
    // Two tabs after its own, so that the order can change.
    for name in ["worker-one", "worker-two"] {
        let words = ["open", "worker", "--new", "--name", name];
        let place = ["--superior", "captain-shop", "--desktop", "3"];
        let _ = world
            .user_in(&shop.dir, &[&words[..], &place].concat())
            .ok();
    }
    captain.start_turn("The word is heron.");
    captain.end_turn();
    let place = || {
        let tab = world.terminal.tab_of("captain-shop");
        let desktop = world.desktop.desktop_of(&tab.desktop_window);
        (
            tab.window,
            desktop,
            world.terminal.titles_beside("captain-shop"),
        )
    };
    let before = place();
    assert_eq!(before.1.as_deref(), Some("3"));
    let own = before.2.iter().position(|title| title == "captain-shop");
    assert!(own.unwrap() + 1 < before.2.len(), "{before:?}");

    world.write(
        "~/.config/agents-army/rules/mine.toml",
        "[captain-coordinates]\ntext = \"Lead the project, and drink some water.\"\n",
    );
    world
        .configure("[places]\ndesktop = \"roost\"\n\n[ranks.captain]\nargs = [\"--model=blue\"]\n");
    let _ = world.user(&["restart", "captain-shop"]).ok();
    let again = world.agent("captain-shop");
    assert_ne!(again.pid(), captain.pid());
    assert_eq!(again.conversation(), captain.conversation());
    let known = again.context();
    assert!(known.iter().any(|entry| entry.text == "The word is heron."));
    assert!(
        again
            .rules()
            .contains("Lead the project, and drink some water.")
    );
    assert!(again.argv().iter().any(|word| word == "--model=blue"));
    assert_eq!(place(), before);
    assert_eq!(world.session("captain-shop")["generation"], 1);
    let me = again.run(&["whoami", "--json"]).ok().json();
    let order = me["order"].as_str().unwrap_or_default();
    assert_eq!(order.trim_end(), BRIEF.trim_end(), "{me}");

    // What the user opened beside the agent, in the same tab, runs on.
    let beside = world.unsaved_text_beside("captain-shop", "buy red ink");
    let _ = world.user(&["restart", "captain-shop"]).ok();
    let last = world.agent("captain-shop");
    assert_ne!(last.pid(), again.pid());
    assert_eq!(last.conversation(), captain.conversation());
    runs_on_with(&beside, "buy red ink");
    // The new tab stands directly before the part that stays.
    let new = world.terminal.tab_of("captain-shop");
    let old = world.terminal.tab_with(&beside);
    let tabs = world.terminal.tabs();
    let place = tabs.iter().position(|tab| tab.id == new.id).unwrap();
    assert_eq!(new.window, old.window);
    assert_eq!(tabs.get(place + 1).map(|tab| &tab.id), Some(&old.id));
}

/// The lines of an output that name a session, in the list of the closed ones
/// too.
#[track_caller]
fn recorded(world: &World, output: &Output, session: &str) -> String {
    let closed = world.user(&["list", "--closed"]).ok();
    let is_kept = |line: &&str| closed.stdout.lines().any(|kept| kept == *line);
    let mut lines = output.stdout.lines().filter(|line| line.contains(session));
    let line = lines.find(is_kept);
    line.unwrap_or_else(|| panic!("no line about `{session}` of {output} in {closed}"))
        .to_owned()
}

// VERIFIES closing:each-close-is-recorded
#[test]
fn each_close_is_recorded() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let holds = |line: &str, words: &[&str]| {
        for word in words {
            assert!(line.contains(word), "no `{word}` in `{line}`");
        }
        assert!(dashboard::holds_a_time(line), "no time in `{line}`");
    };

    let restarted = captain.run(&["restart", "worker-shop"]).ok();
    let line = recorded(&world, &restarted, "worker-shop");
    holds(&line, &["restart", "captain-shop"]);
    world.wait_for_session("worker-shop", "state", "idle");
    let retired = world.user(&["retire", "worker-shop", "--now"]).ok();
    let line = recorded(&world, &retired, "worker-shop");
    holds(&line, &["retire", "user"]);

    let order = authorized(&world, &general, "retire captain-shop");
    captain.on_next_message(&["message", "general", "done: the shop works"]);
    let words = ["retire", "captain-shop", "--order", &order];
    let retired = general.run(&words).ok();
    let line = recorded(&world, &retired, "captain-shop");
    holds(&line, &["retire", "general", &order]);
    let closed = world.user(&["list", "--closed"]).ok().stdout;
    assert_eq!(
        closed
            .lines()
            .filter(|line| line.contains("worker-shop"))
            .count(),
        2
    );
}

/// The one line of `agents-army prune` about a session.
#[track_caller]
fn one_line(output: &Output, session: &str) {
    let about = |line: &&str| {
        line.split(|sign: char| !(sign.is_alphanumeric() || sign == '-'))
            .any(|word| word == session)
    };
    assert_eq!(
        output.stdout.lines().filter(about).count(),
        1,
        "`{session}` in {output}"
    );
}

#[track_caller]
fn script_state(world: &World, script: &str) -> Value {
    let words = ["script", "show", script, "--json"];
    world.user(&words).ok().json()["state"].clone()
}

// VERIFIES closing:prune-archives-ended-sessions
#[test]
fn prune_archives_ended_sessions() {
    let world = World::new();
    world.install_command("copy");
    world.install_command_that_ends("push", 0);
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let first = worker_of(&world, &captain, "one");
    let second = worker_of(&world, &captain, "two");
    let third = worker_of(&world, &captain, "three");
    let reviewed = worker_of(&world, &captain, "four");
    let lead = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let painter = world.open_under(&lead, "worker-paint", "worker", &shop.dir);
    let handoff = ready(&third, "reboot");
    let _ = reviewed
        .run(&["task", "report", "--result", "It works."])
        .ok();
    add_task(&lead, "paint-it");
    let question = first.ask("Which way?");
    first.send_script("push-it", &["push"]);
    second.send_script("copy-it", &["copy"]);
    let run = world
        .command(&["run", "worker-two/copy-it", "--yes"])
        .start();
    let copy = world.running_command("copy");
    for agent in [&first, &second, &third, &reviewed, &lead] {
        ends(&world, agent);
    }
    let before = world.sessions();
    assert_eq!(before.len(), 8);
    // Each session can look first.
    let preview = captain.run(&["prune", "--dry-run"]).ok();
    let refusal = captain.run(&["prune"]).refused();
    for word in ["user", "general", "--dry-run"] {
        let _ = refusal.clone().error_says(word);
    }
    assert_eq!(world.sessions(), before);

    let output = world.user(&["prune"]).ok();
    assert_eq!(preview.stdout, output.stdout);
    let archived = [
        "worker-one",
        "worker-two",
        "worker-three",
        "worker-four",
        "lieutenant-shop",
    ];
    for session in archived {
        one_line(&output, session);
        assert!(!is_listed(&world, session), "{session} after {output}");
    }
    assert!(is_listed(&world, "captain-shop"));
    // The worker of the lieutenant runs on, and moves.
    assert!(painter.runs());
    one_line(&output, "worker-paint");
    let mut lines = output.stdout.lines();
    let line = lines.find(|line| line.contains("worker-paint")).unwrap();
    assert!(line.contains("captain-shop"), "{output}");
    assert_eq!(world.session("worker-paint")["superior"], "captain-shop");
    for (task, status) in [
        ("one", "todo"),
        ("two", "todo"),
        ("three", "todo"),
        ("four", "review"),
    ] {
        assert_eq!(task_status(&captain, task), status, "of {task}");
    }

    // What the sessions held.
    for id in [&question, &handoff] {
        let items = world.pending();
        assert!(items.iter().any(|item| item["id"] == **id), "{items:?}");
    }
    assert_eq!(script_state(&world, "worker-one/push-it"), "waiting");
    let _ = world.user(&["run", "worker-one/push-it", "--yes"]).ok();
    assert_eq!(world.command_starts("push").len(), 1);
    assert_eq!(script_state(&world, "worker-one/push-it"), "ok");
    let _ = world.user(&["answer", &question, "1"]).ok();
    assert_eq!(script_state(&world, "worker-two/copy-it"), "running");
    assert!(copy.runs());
    copy.end(0);
    let _ = run.wait().ok();
    assert_eq!(script_state(&world, "worker-two/copy-it"), "ok");
    let file = ["task", "list", "--owner", "lieutenant-shop"];
    let _ = captain.run(&file).ok().says("paint-it");

    // An archived session finds its answered question, which it closes.
    let _ = world.user(&["resume", "worker-one"]).ok();
    let close = ["close", &question, "--result", "The way is clear."];
    let _ = world.agent("worker-one").run(&close).ok();

    // It comes back with its task file too.
    let _ = captain.run(&["resume", "lieutenant-shop"]).ok();
    let lead = world.agent("lieutenant-shop");
    assert_eq!(task_status(&lead, "paint-it"), "todo");
    world.wait_for_session("lieutenant-shop", "state", "idle");
    ends(&world, &lead);
    one_line(&general.run(&["prune"]).ok(), "lieutenant-shop");
    assert!(!is_listed(&world, "lieutenant-shop"));
}

/// Open the only session of a project in its own window, let something happen
/// there, and retire the session. The result is the id of the window and of the
/// decision about it.
#[track_caller]
fn empty_window(world: &World, dir: &Path, before: impl FnOnce(&str)) -> (String, String) {
    let project = dir.file_name().unwrap().to_string_lossy().into_owned();
    let name = format!("captain-{project}");
    let _ = world.open(&name, "captain", dir);
    let window = world.terminal.tab_of(&name).window;
    before(&window);
    let known = world.pending();
    let _ = world.user(&["retire", &name, "--now"]).ok();
    let asked = || {
        let mut items = world.pending();
        items.retain(|item| item["kind"] == "decision" && !known.contains(item));
        items
    };
    let item = wait_for("decision about the window", || asked().pop());
    never_within(Duration::from_secs(1), "second decision", || {
        Some(asked()).filter(|items| items.len() != 1)
    });
    assert!(item["session"].is_null(), "{item}");
    assert!(has_window(world, &window));
    (window, item["id"].as_str().unwrap().to_owned())
}

fn has_window(world: &World, window: &str) -> bool {
    world.terminal.windows().iter().any(|id| id == window)
}

// VERIFIES closing:empty-window-is-kept
#[test]
fn empty_window_is_kept() {
    let world = World::new();
    let shop = world.project("shop");
    let (window, id) = empty_window(&world, &shop.dir, |_| {
        // Another session of the window ends first, and nothing asks yet.
        let _ = world.open("worker-shop", "worker", &shop.dir);
        let _ = world.user(&["retire", "worker-shop", "--now"]).ok();
        assert!(world.pending().is_empty());
        world.empty_editor().draw("quill: shop.rs\nfn shop() {}\n");
    });
    let _ = world.user(&["answer", &id, "1"]);
    wait_for("item that names the editor", || {
        let mut items = world.pending().into_iter();
        items.find(|item| {
            item["title"]
                .as_str()
                .is_some_and(|title| title.contains("quill"))
        })
    });
    never_within(Duration::from_secs(1), "the end of the window", || {
        (!has_window(&world, &window)).then_some(())
    });

    // A program in the shell counts too.
    let blog = world.project("blog");
    let (window, id) = empty_window(&world, &blog.dir, |window| {
        let tabs = world.terminal.tabs();
        let first = tabs.iter().find(|tab| tab.window == *window).unwrap();
        first.panes[1].keys("tail -f README.md\r");
        let _ = first.panes[1].shows("A project.");
    });
    let _ = world.user(&["answer", &id, "1"]);
    never_within(Duration::from_secs(1), "the end of the window", || {
        (!has_window(&world, &window)).then_some(())
    });

    // The user keeps one empty window, and closes another one.
    let wiki = world.project("wiki");
    let (window, id) = empty_window(&world, &wiki.dir, |_| {});
    let _ = world.user(&["answer", &id, "2"]).ok();
    never_within(Duration::from_secs(1), "the end of the window", || {
        (!has_window(&world, &window)).then_some(())
    });
    let news = world.project("news");
    let (window, id) = empty_window(&world, &news.dir, |_| {});
    let _ = world.user(&["answer", &id, "1"]).ok();
    wait_up_to(Duration::from_secs(10), "window that closes", || {
        (!has_window(&world, &window)).then_some(())
    });
}
