//! The rules of `docs/specs/SPEC-closing.md`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::dashboard;
use crate::handoff::{ready, refresh};
use crate::soldiers;
use crate::support::{
    Agent, AgentProfile, BRIEF, Doing, Output, Project, Pty, WIDE, Way, World, is_running, marked,
    never_within, wait_for, wait_up_to,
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
    world.wait_for_soldier(&name, "state", "idle");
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

fn is_listed(world: &World, soldier: &str) -> bool {
    world.soldier_names().iter().any(|name| name == soldier)
}

#[track_caller]
fn ends(world: &World, agent: &Agent) {
    let name = agent.soldier().unwrap().to_owned();
    agent.kill();
    world.wait_for_soldier(&name, "state", "ended");
}

// VERIFIES closing:retirement-waits-for-the-report
#[test]
#[ignore = "A soldier retires after its final report: needs `agents-army retire`, `agents-army task start`, and `agents-army task show`"]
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
    world.wait_for_soldier("worker-cart", "state", "idle");

    // The report goes to the superior, also when the user retires the soldier.
    worker.on_next_message(&["message", "captain-shop", "done: the cart works"]);
    let _ = world.user(&["retire", "worker-cart"]).ok();
    let _ = captain.wait_for_message("done: the cart works");
    assert!(!is_listed(&world, "worker-cart"));

    // A soldier that ended sends none.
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
    world.wait_for_soldier("worker-slow", "state", "working");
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

// VERIFIES closing:retirement-waits-for-the-report
#[test]
#[ignore = "A soldier retires after its final report: needs `agents-army retire` and `agents-army message user`"]
fn a_terminal_out_of_reach_keeps_the_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let words = ["agents-army", "open", "worker", "--name", "worker-far"];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    let agent = world.agent_on(&terminal);
    world.wait_for_soldier("worker-far", "state", "idle");
    let runs_on = |words: &[&str]| {
        let output = world.user(words).refused();
        let output = output.error_says("closing/no-terminal");
        let mut words = output.stderr.split(|sign: char| !sign.is_alphabetic());
        let ends = words.any(|word| word.eq_ignore_ascii_case("end"));
        assert!(ends, "{output}");
        let _ = output.error_says("agents-army retire worker-far");
        assert!(agent.runs());
        assert!(is_listed(&world, "worker-far"));
    };
    let _ = agent.first_message();
    let before = agent.messages();
    runs_on(&["retire", "worker-far", "--now"]);
    assert_eq!(agent.messages(), before);
    agent.on_next_message(&["message", "user", "done: the shop works"]);
    runs_on(&["retire", "worker-far"]);
    assert!(agent.messages().len() > before.len());

    agent.end();
    world.wait_for_soldier("worker-far", "state", "ended");
    let _ = world.user(&["retire", "worker-far"]).ok();
    assert!(!is_listed(&world, "worker-far"));
}

// VERIFIES closing:report-carries-the-work
#[test]
#[ignore = "The final report says where the work is: needs `agents-army retire`"]
fn report_carries_the_work() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    shop.git_in(&login, &["switch", "--quiet", "-c", "heron"]);
    shop.commit_in(&login, "login.rs", "fn login() {}\n");
    let commit = shop.git_in(&login, &["rev-parse", "HEAD"]);
    fs::write(login.join("coins.txt"), "five\n").unwrap();
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &login);
    let _ = worker.first_message();
    let known = worker.messages().len();
    let own = "done: the login works\n\n## Result\n\nThe login opens.\n\n\
               ## Worktrees\n\nNone";
    worker.on_next_message(&["message", "captain-shop", own]);
    let _ = captain.run(&["retire", "worker-login"]).ok();
    assert!(!is_listed(&world, "worker-login"));

    // The request names each part, and says what goes.
    let request = &worker.messages()[known];
    for part in [
        "## Result",
        "## Open points",
        "## Findings",
        "## Where it is",
        "scratch",
        "background",
    ] {
        assert!(request.contains(part), "no `{part}` in {request}");
    }

    let message = captain.wait_for_message("done: the login works");
    let first = message.lines().next().unwrap();
    let id = first.strip_prefix("[message ").unwrap();
    let id = id.split(' ').next().unwrap().to_owned();
    let words = ["message", "show", &id];
    let shown = [
        captain.run(&words).ok().stdout,
        world.user(&words).ok().stdout,
    ];
    for report in [&message, &shown[0], &shown[1]] {
        let (above, below) = report.split_once("\n## Worktrees").unwrap();
        // The words of the soldier have their mark, also a part that only the
        // program writes.
        assert!(above.contains(&marked(own)), "{report}");
        let folder = login.file_name().unwrap().to_str().unwrap();
        for part in [folder, "heron", "coins.txt"] {
            assert!(below.contains(part), "no `{part}` in {report}");
        }
        let named = below.contains(&commit[..7]) || below.contains("Change login.rs");
        assert!(named, "no commit in {report}");
        assert!(!below.contains("Change README.md"), "{report}");
    }
}

// VERIFIES closing:open-work-stops-a-retirement
#[test]
#[ignore = "Open work stops a retirement: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, `agents-army retire`, `agents-army handoff`, `agents-army script`, and `agents-army run`"]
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
    // The name of the soldier itself says nothing about its work.
    let names = |output: Output, soldier: &str, pieces: &[&str]| {
        let output = output.refused().error_says("closing/open-work");
        let text = output.stderr.replace(soldier, "");
        for piece in pieces {
            assert!(text.contains(piece), "no `{piece}` in {output}");
        }
        assert_ne!(world.soldier(soldier)["state"], "ended");
        assert!(world.agent(soldier).runs());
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
    for (soldier, piece) in cases {
        names(world.user(&["retire", soldier]), soldier, &[piece]);
        names(world.user(&["retire", soldier, "--now"]), soldier, &[piece]);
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
    let soldier = "worker-add-login";
    names(lead.run(&["retire", soldier]), soldier, &["add-login"]);
    let words = ["task", "report", "--result", "It works."];
    let _ = worker.run(&words).ok();
    assert_eq!(task_status(&lead, "add-login"), "review");
    names(lead.run(&["retire", soldier]), soldier, &["add-login"]);
    names(
        lead.run(&["retire", soldier, "--now"]),
        soldier,
        &["add-login"],
    );
    let _ = lead.run(&["task", "close", "add-login"]).ok();
    let _ = lead.run(&["retire", soldier, "--now"]).ok();
    assert!(!is_listed(&world, soldier));
}

// VERIFIES closing:go-before-a-close
#[test]
#[ignore = "The user agrees before a soldier that they work with closes: needs `agents-army restart`, `agents-army retire`, `agents-army adopt`, and `agents-army promote`"]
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
    let name = world.unknown_soldier(&blog.dir);
    let before = world.soldiers();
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
    for soldier in ["captain-shop", "colonel-move", "aide-news"] {
        refuses(&general, &["restart", soldier]);
    }
    refuses(&captain, &["retire", of_the_captain]);
    refuses(&captain, &["restart", of_the_captain]);
    refuses(&general, &["adopt", &name, "captain"]);
    // Only the user stands above the general, and nobody restarts it alone.
    let _ = general.run(&["restart", "general"]).refused();
    assert_eq!(world.soldiers(), before);
    let now: Vec<i32> = world.agents().iter().map(Agent::pid).collect();
    assert_eq!(now, agents);

    // The authorization is for its own action.
    let order = authorized(&world, &general, "restart captain-shop");
    refuses(&general, &["retire", "captain-shop", "--order", &order]);
    let _ = general
        .run(&["restart", "captain-shop", "--order", &order])
        .ok();
    assert_ne!(world.agent("captain-shop").pid(), captain.pid());
    world.wait_for_soldier("captain-shop", "state", "idle");
    refuses(&general, &["restart", "captain-shop", "--order", &order]);

    // The user needs none, and neither does a worker of the general.
    let _ = world.user(&["restart", "captain-shop"]).ok();
    let worker = world.open_under(&general, "worker-shop", "worker", &shop.dir);
    let _ = general.run(&["restart", "worker-shop"]).ok();
    assert_ne!(world.agent("worker-shop").pid(), worker.pid());
}

/// The user types a text into the tab of a soldier, and does not send it.
#[track_caller]
pub fn type_into(world: &World, soldier: &str, text: &str) {
    let tab = world.terminal.tab_of(soldier);
    tab.main().keys(text);
    let _ = tab.main().shows(text);
}

/// The start of the text `blue harbor 42` that the user does not send. A list can
/// cut a long text at its end.
pub const HARBOR: &str = "blue harbor";

/// The title of the item for an unsent text. It never holds the text.
pub const DRAFT: &str = "draft: unsent text in the input line";

/// Each object in the history of the items: the message of each commit, and each
/// file, also one that no commit names now.
#[track_caller]
fn history_of_the_items(world: &World, project: &Project) -> Option<String> {
    let dir = world.state_dir().join("items");
    let words = ["cat-file", "--batch-all-objects", "--batch"];
    dir.exists().then(|| project.git_in(&dir, &words))
}

/// The unsent text is in no file of the program, and not in the history of the
/// items.
#[track_caller]
pub fn is_in_no_file(world: &World, project: &Project) {
    for folder in ["~/.local", "~/.cache", "~/../run/agents-army"] {
        for (path, (_, content)) in world.snapshot_if_any(folder).unwrap_or_default() {
            let holds = String::from_utf8_lossy(&content).contains(HARBOR);
            assert!(!holds, "`{HARBOR}` in {}", path.display());
        }
    }
    let log = world.read("~/../service.log");
    assert!(!log.contains(HARBOR), "`{HARBOR}` in {log}");
    let history = history_of_the_items(world, project).unwrap_or_default();
    assert!(!history.contains(HARBOR), "`{HARBOR}` in {history}");
}

/// No list of the program shows the unsent text, to the user and to an agent.
#[track_caller]
fn is_in_no_list(world: &World, agents: &[&Agent]) {
    for words in [
        &["pending"][..],
        &["pending", "--json"],
        &["list"],
        &["list", "--json"],
    ] {
        let _ = world.user(words).ok().never_says(HARBOR);
        for agent in agents {
            let _ = agent.run(words).ok().never_says(HARBOR);
        }
    }
}

/// The refusal of a close for an unsent text, and the id of its item. The error
/// names both, and what the user does.
#[track_caller]
pub fn unsent(world: &World, soldier: &str, output: Output) -> String {
    let output = output.refused().error_says("closing/unsent-text");
    let item = world.wait_for_item("stuck", Some(soldier));
    assert_eq!(item["title"], DRAFT);
    let id = item["id"].as_str().unwrap();
    let output = output.error_says(soldier).error_says(id);
    let words = output.stderr.to_lowercase();
    for part in ["tab", "send", "clear", "run the command again"] {
        assert!(words.contains(part), "no `{part}` in {output}");
    }
    id.to_owned()
}

/// The user clears the input line, and the item goes away.
#[track_caller]
pub fn clears_the_line(world: &World, soldier: &str) {
    world.terminal.tab_of(soldier).main().keys("\x15");
    wait_for("end of the stuck item", || {
        let items = world.pending();
        let stuck = items.iter().any(|item| item["kind"] == "stuck");
        (!stuck).then_some(())
    });
}

// VERIFIES closing:unsent-text-stops-a-close
#[test]
#[ignore = "Text that the user did not send stops a close: needs `agents-army retire`"]
fn a_refused_close_keeps_no_copy_of_the_text() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let agents = [&captain, &worker];
    type_into(&world, "worker-shop", &format!("{HARBOR} 42"));
    is_in_no_file(&world, &shop);
    is_in_no_list(&world, &agents);

    let retire = ["retire", "worker-shop", "--now"];
    let output = captain.run(&retire).never_says(HARBOR);
    let id = unsent(&world, "worker-shop", output);
    assert!(worker.runs());
    is_in_no_file(&world, &shop);
    is_in_no_list(&world, &agents);

    // A service that starts again finds the item, and no text with it.
    world.service.stop();
    is_in_no_file(&world, &shop);
    world.start_service();
    let item = world.wait_for_item("stuck", Some("worker-shop"));
    assert_eq!(item["id"], *id);
    assert_eq!(item["title"], DRAFT);
    is_in_no_list(&world, &agents);
    let output = captain.run(&retire).never_says(HARBOR);
    assert_eq!(unsent(&world, "worker-shop", output), id);
    is_in_no_file(&world, &shop);

    clears_the_line(&world, "worker-shop");
    is_in_no_list(&world, &agents);
    // The service has no more work that a later write could finish.
    world.service.stop();
    is_in_no_file(&world, &shop);
    let history = history_of_the_items(&world, &shop);
    assert!(history.is_some_and(|text| !text.is_empty()), "no history");
}

// VERIFIES closing:unsent-text-stops-a-close
#[test]
#[ignore = "Text that the user did not send stops a close: needs `agents-army restart` and the desktop notification"]
fn a_notification_shows_no_unsent_text() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    type_into(&world, "captain-shop", &format!("{HARBOR} 42"));
    let _ = world.user(&["restart", "captain-shop"]).refused();
    wait_for("notification", || desktop.shown().pop());
    // The program can still replace it.
    never_within(Duration::from_secs(1), "the text in a notification", || {
        let shown = format!("{:?}", desktop.shown());
        shown.contains(HARBOR).then_some(shown)
    });
    assert!(captain.runs());
}

// VERIFIES closing:unsent-text-stops-a-close
#[test]
#[ignore = "Text that the user did not send stops a close: needs `agents-army restart`, `agents-army retire`, `agents-army adopt`, `agents-army promote`, `agents-army handoff`, `agents-army refresh`, and the dashboard"]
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
        let _ = unsent(&world, "captain-shop", output.never_says(text));
        assert!(captain.runs());
        let _ = world.terminal.tab_of("captain-shop").main().shows(text);
    };
    let restart = ["restart", "captain-shop", "--order", &order];
    stops(general.run(&restart));
    stops(world.user(&["restart", "captain-shop"]));
    stops(world.user(&["retire", "captain-shop", "--now"]));

    // The user clears the line, and the authorization still serves.
    clears_the_line(&world, "captain-shop");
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
    world.wait_for_soldier("worker-robin", "state", "idle");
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

/// The terminal does not give the screen, so the program asks before this command
/// ends the agent.
#[track_caller]
fn the_program_asks_first(world: &World, agent: &Agent, words: &[&str]) {
    world.before_the_action("lark-screen", "exit 3\n");
    for answer in ["2", "1"] {
        let mut close = world.command(words).start();
        let id = question(world);
        never_within(Duration::from_secs(1), "close with no answer", || {
            (!close.runs() || !agent.runs()).then_some(())
        });
        let _ = world.user(&["answer", &id, answer]).ok();
        let output = close.wait();
        if answer == "2" {
            let _ = output.refused();
            assert!(agent.runs());
        } else {
            let _ = output.ok();
            assert!(!agent.runs());
        }
    }
    world.mend_the_action("lark-screen");
}

// VERIFIES closing:unsent-text-stops-a-close
#[test]
#[ignore = "Text that the user did not send stops a close: needs `agents-army restart`"]
fn a_screen_with_no_answer_asks_the_user() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    the_program_asks_first(&world, &captain, &["restart", "captain-shop"]);
}

// VERIFIES closing:unsent-text-stops-a-close
#[test]
#[ignore = "Text that the user did not send stops a close: needs `agents-army promote` and `agents-army adopt`"]
fn a_screen_with_no_answer_asks_before_a_new_rank() {
    let world = World::new();
    world.script_the_actions();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("Look at the door.");
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let promote = ["promote", "worker-shop", "captain"];
    the_program_asks_first(&world, &worker, &promote);
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let unknown = world.unknown_soldier(&blog.dir);
    world.wait_for_soldier(&unknown, "state", "idle");
    let adopt = ["adopt", &unknown, "worker"];
    the_program_asks_first(&world, &by_hand, &adopt);
}

// VERIFIES closing:unsent-text-stops-a-close
#[test]
#[ignore = "Text that the user did not send stops a close: needs `agents-army refresh` and `agents-army handoff`"]
fn a_screen_with_no_answer_asks_before_a_refresh() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let _ = ready(&worker, "refresh");
    worker.start_turn("Go on in a fresh context.");
    let _ = worker.run(&["refresh"]).ok();
    world.before_the_action("lark-screen", "exit 3\n");
    worker.end_turn();
    let id = question(&world);
    never_within(Duration::from_secs(1), "end with no answer", || {
        (!worker.runs()).then_some(())
    });
    let _ = world.user(&["answer", &id, "1"]).ok();
    wait_for("next generation", || {
        (world.soldier("worker-shop")["generation"] == 2).then_some(())
    });
    assert!(!worker.runs());
}

/// The one question of the program itself about a close.
#[track_caller]
fn question(world: &World) -> String {
    let item = world.wait_for_item("decision", None);
    assert!(item["soldier"].is_null(), "{item}");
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
    let unknown = world.unknown_soldier(dir);
    let adopt = ["adopt", &unknown, "worker", "--name", "worker-hand"];
    let before = world.soldiers();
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
        assert_eq!(world.soldiers(), before, "after {words:?}");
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
        (world.soldier("worker-robin")["generation"] == 2).then_some(())
    });
    assert!(!worker.runs());
    ends();
    let _ = world.agent("worker-robin").wait_until_idle();
}

// VERIFIES closing:close-waits-for-the-turn
#[test]
#[ignore = "A close waits for the turn: needs `agents-army restart` and `agents-army retire`"]
fn close_waits_for_the_turn() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let busy = |agent: &Agent| {
        agent.start_turn("Look for the cause.");
        world.wait_for_soldier("worker-shop", "state", "working");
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
    world.wait_for_soldier("worker-shop", "state", "idle");
    busy(&again);
    let words = ["restart", "worker-shop", "--wait", "1s"];
    let refused = captain.run(&words).refused();
    let _ = refused.error_says("closing/still-working");
    assert!(again.runs());
    again.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");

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

// VERIFIES closing:close-waits-for-the-turn
#[test]
#[ignore = "A close waits for the turn: needs `agents-army restart`"]
fn a_restart_waits_for_the_first_turn() {
    let world = World::new();
    let (_, worker) = in_its_first_turn(&world);
    let words = ["restart", "worker-shop", "--wait", "1s"];
    let refused = world.user(&words).refused();
    let _ = refused.error_says("closing/still-working");
    assert!(worker.runs());
    let mut restart = world.command(&["restart", "worker-shop"]).start();
    never_within(Duration::from_secs(1), "the end of the turn", || {
        (!restart.runs() || !worker.runs()).then_some(())
    });
    worker.end_turn();
    let _ = restart.wait().ok();
    assert_ne!(world.agent("worker-shop").pid(), worker.pid());
}

// VERIFIES closing:close-waits-for-the-turn
#[test]
#[ignore = "A close waits for the turn: needs `agents-army retire`"]
fn a_retirement_waits_for_the_first_turn() {
    let world = World::new();
    let (captain, worker) = in_its_first_turn(&world);
    let words = ["retire", "worker-shop", "--now", "--wait", "10s"];
    let retire = captain.start(&words, "");
    never_within(Duration::from_secs(1), "the end of the turn", || {
        (!worker.runs()).then_some(())
    });
    worker.end_turn();
    let _ = retire.wait().ok();
    assert!(!worker.runs());
}

/// A captain, and its worker in the first turn. The agent of the worker does not
/// tell the begin of a turn.
#[track_caller]
fn in_its_first_turn(world: &World) -> (Agent, Agent) {
    world.install_agent(&AgentProfile::new("robin").without("prompt"));
    world.long_turns_from_the_start("robin");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = [
        "open",
        "worker",
        &dir,
        "--name",
        "worker-shop",
        "--agent",
        "robin",
        "--brief",
        "-",
    ];
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let worker = world.agent("worker-shop");
    let _ = worker.wait_until(Doing::Working);
    (captain, worker)
}

/// A program of the user still runs, and shows the text that no file holds.
#[track_caller]
fn runs_on_with(program: &Pty, text: &str) {
    assert_eq!(program.end(), None, "the program beside the agent ended");
    assert!(program.screen().contains(text), "{}", program.screen());
}

// VERIFIES closing:restart-keeps-the-place
#[test]
#[ignore = "A restart keeps the conversation and the place: needs `agents-army restart`"]
fn restart_keeps_the_place() {
    let world = World::new();
    world.configure("[places]\ndesktop = \"roost\"\n");
    let shop = world.project("shop");
    let words = ["open", "captain", "--new", "--desktop", "3", "--brief", "-"];
    let command = world.command(&words);
    let _ = command.dir(&shop.dir).stdin(BRIEF).run().ok();
    world.wait_for_soldier("captain-shop", "state", "idle");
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
            tab.session,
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
    world.enable_agent_with("claude", &["claude"], "claude", &["--model=blue"]);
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
    assert_eq!(world.soldier("captain-shop")["generation"], 1);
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
    assert_eq!(new.session, old.session);
    assert_eq!(tabs.get(place + 1).map(|tab| &tab.id), Some(&old.id));
}

/// Open a worker with a brief, with the agent `robin`.
#[track_caller]
fn open_robin(world: &World, dir: &Path, name: &str) -> Output {
    let words = ["open", "worker", "--new", "--agent", "robin", "--name"];
    let words = [&words[..], &[name, "--brief", "-"]].concat();
    world.command(&words).dir(dir).stdin(BRIEF).run()
}

/// The place of an entry with a text in the context of an agent.
#[track_caller]
fn place_of(agent: &Agent, text: &str) -> usize {
    wait_for(&format!("`{text}` in the context"), || {
        let entries = agent.context();
        entries.iter().position(|entry| entry.text.contains(text))
    })
}

/// The session of a soldier, and the titles of the tabs there in their order.
fn stands_among(world: &World, soldier: &str) -> (String, Vec<String>) {
    let tab = world.terminal.tab_of(soldier);
    (tab.session, world.terminal.titles_beside(soldier))
}

/// The agent of this worker never reported, and then the user corrects the cause.
#[track_caller]
fn starts_anew(broken: AgentProfile, correct: &AgentProfile) -> (World, Agent, Output) {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&broken);
    drop(broken);
    let _ = open_robin(&world, &shop.dir, "worker-shop").refused();
    // A tab after its own, so that the order can change.
    let _ = world.open("worker-last", "worker", &shop.dir);
    let first = world.agent("worker-shop");
    let before = stands_among(&world, "worker-shop");
    assert!(
        texts(&first)
            .iter()
            .all(|text| !text.contains("Do the work."))
    );

    world.install_agent(correct);
    let output = world.user(&["restart", "worker-shop"]).ok();
    let next = world.agent("worker-shop");
    assert_ne!(next.pid(), first.pid());
    assert_ne!(next.conversation(), first.conversation());
    assert!(next.argv().iter().all(|word| !word.starts_with("--resume")));
    let _ = place_of(&next, "Do the work.");
    assert_eq!(stands_among(&world, "worker-shop"), before);
    world.wait_for_soldier("worker-shop", "state", "idle");
    let soldier = world.soldier("worker-shop");
    assert_eq!(soldier["conversation"], next.conversation());
    assert_eq!(soldier["generation"], 1);
    (world, first, output)
}

/// The text of each entry in the context of an agent.
fn texts(agent: &Agent) -> Vec<String> {
    let entries = agent.context();
    entries.into_iter().map(|entry| entry.text).collect()
}

// VERIFIES closing:restart-keeps-the-place
#[test]
#[ignore = "A restart keeps the conversation and the place: needs the report of a start, the rules in the answer at the event `started`, and `agents-army restart`"]
fn a_conversation_with_no_report_starts_anew() {
    // The user went on with no trust in the hook, which gives the rules.
    let robin = || AgentProfile::new("robin").with_rules_from_its_hook();
    let (world, first, output) = starts_anew(robin().without_its_settings(), &robin());
    // Nothing gave the program the id of this conversation, and the user learns
    // that it does not go on.
    let about = |line: &str| line.contains("conversation") && line.contains("not");
    assert!(output.text().lines().any(about), "{output}");
    // The first turn ran with the notice alone.
    assert!(
        texts(&first)
            .iter()
            .any(|text| text.contains("message show"))
    );
    let next = world.agent("worker-shop");
    let rules = place_of(&next, "Only these rules of `agents-army` count now.");
    assert!(rules < place_of(&next, "Do the work."));
}

// VERIFIES closing:restart-keeps-the-place
#[test]
#[ignore = "A restart keeps the conversation and the place: needs the field `message.own_words`, `agents-army restart`, and the value `plugin` of `message.way`"]
fn a_conversation_with_no_turn_starts_anew() {
    // The plugin did not load, and it gives the first message.
    let robin = || AgentProfile::new("robin").with_an_id_and_a_plugin();
    let (world, first, _) = starts_anew(robin().without_its_settings(), &robin());
    let log = world.snapshot("~/.local/state/agents-army/log");
    let keeps = |content: &[u8]| String::from_utf8_lossy(content).contains(&first.conversation());
    assert!(log.values().any(|(_, content)| keeps(content)));

    // This conversation had its turn, so it goes on.
    let known = world.agent("worker-shop");
    let _ = world.user(&["restart", "worker-shop"]).ok();
    let again = world.agent("worker-shop");
    assert_ne!(again.pid(), known.pid());
    assert_eq!(again.conversation(), known.conversation());
}

/// The commands that give the work of a soldier again, in an error.
#[track_caller]
fn names_the_way(output: &Output, commands: &[&str]) {
    for command in commands {
        assert!(
            output.stderr.contains(command),
            "no `{command}` in {output}"
        );
    }
}

// VERIFIES closing:restart-keeps-the-place
#[test]
#[ignore = "A restart keeps the conversation and the place: needs `agents-army task start`, `agents-army restart`, `agents-army resume`, and `agents-army handoff`"]
fn an_unknown_conversation_stops_the_restart() {
    for ability in ["fields.conversation", "resume"] {
        let mut world = World::new();
        let robin = AgentProfile::new("robin").way(Way::Event);
        world.install_agent(&robin.without(ability));
        let shop = world.project("shop");
        let captain = world.open("captain-shop", "captain", &shop.dir);
        let _ = open_robin(&world, &shop.dir, "worker-shop").ok();
        world.configure("[ranks.worker]\nagent = \"robin\"\n");
        add_task(&captain, "add-login");
        let _ = captain.run(&["task", "start", "add-login"]).ok();
        let words = ["open", "captain", "--new", "--agent", "robin"];
        let blog = world.project("blog");
        let _ = world.user_in(&blog.dir, &words).ok();

        for (name, commands) in [
            ("worker-shop", &["agents-army open"][..]),
            (
                "worker-add-login",
                &[
                    "agents-army task return add-login",
                    "agents-army task start add-login",
                ],
            ),
            ("captain-blog", &["agents-army open", "--new"]),
        ] {
            world.wait_for_soldier(name, "state", "idle");
            let agent = world.agent(name);
            let output = world.user(&["restart", name]).refused();
            names_the_way(&output, commands);
            assert!(agent.runs(), "without `{ability}`");
            assert_eq!(world.agent(name).pid(), agent.pid());
            assert_eq!(world.soldier(name)["state"], "idle");
        }

        // A ready handoff for a restart of the host is something to go on from.
        let worker = world.agent("worker-shop");
        let _ = ready(&worker, "reboot");
        world.restart_the_host();
        let _ = world.user(&["resume", "worker-shop"]).ok();
        let next = world.agent("worker-shop");
        assert_ne!(next.conversation(), worker.conversation());
        let first = next.first_message();
        let known = "The old driver breaks at the word heron.";
        assert!(first.contains(known), "{first}");
    }
}

// VERIFIES closing:restart-keeps-the-place
#[test]
#[ignore = "A restart keeps the conversation and the place: needs `agents-army resume`"]
fn an_unclear_turn_keeps_the_conversation() {
    let world = World::new();
    let robin = AgentProfile::new("robin").without("conversation");
    // No event tells the program of the turn, and the agent reads no text.
    world.install_agent(&robin.without("prompt").without("turn_ended"));
    world.long_turns_from_the_start("robin");
    world.leaves_notices_from_the_start("robin");
    let shop = world.project("shop");
    for name in ["worker-shop", "worker-gone"] {
        let _ = open_robin(&world, &shop.dir, name).ok();
        let first = world.agent(name);
        let _ = first.wait_until(Doing::Working);
        first.kill();
        world.wait_for_soldier(name, "state", "ended");
        let conversation = first.conversation();
        let resume = ["resume", name];
        if name == "worker-shop" {
            let _ = world.user(&resume).ok();
            let next = world.agent(name);
            assert_eq!(next.conversation(), conversation);
            assert_eq!(world.soldier(name)["conversation"], conversation);
            continue;
        }
        // The agent does not know this conversation any more.
        let file = format!("~/.robin/sessions/{conversation}.jsonl");
        fs::remove_file(world.path(&file)).unwrap();
        let output = world.user(&resume).refused();
        names_the_way(&output, &["agents-army message show ", "agents-army open"]);
        let error = output.error_says("possibly");
        assert!(error.stderr.contains(" turn"), "{error}");
        assert_eq!(world.soldier(name)["state"], "ended");
    }
}

// VERIFIES closing:close-waits-for-the-turn
#[test]
#[ignore = "A close waits for the turn: needs `agents-army restart`"]
fn the_help_tells_the_end_of_a_command_in_the_background() {
    let world = World::new();
    for command in ["restart", "retire"] {
        let output = world.user(&[command, "--help"]).ok();
        assert!(output.stdout.contains("background"), "{output}");
    }
}

// VERIFIES closing:close-waits-for-the-turn
#[test]
#[ignore = "A close waits for the turn: needs `agents-army restart`"]
fn an_interrupt_ends_the_turn_too() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("claude").with_stops(false));
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("Look for the cause.");
    world.wait_for_soldier("worker-shop", "state", "working");
    let mut restart = world.command(&["restart", "worker-shop"]).start();
    never_within(Duration::from_secs(1), "the end of the turn", || {
        (!restart.runs() || !worker.runs()).then_some(())
    });
    world.terminal.tab_of("worker-shop").main().keys("\x1b");
    let _ = restart.wait().ok();
    let next = world.agent("worker-shop");
    assert_ne!(next.pid(), worker.pid());
    assert_eq!(next.conversation(), worker.conversation());
}

// VERIFIES closing:close-waits-for-the-turn
#[test]
#[ignore = "A close waits for the turn: needs `agents-army restart`"]
fn a_command_in_the_background_holds_no_restart() {
    let world = World::new();
    world.install_command("copy");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _copy = worker.start_program(&["copy"]);
    assert!(world.running_command("copy").runs());
    world.wait_for_soldier("worker-shop", "state", "idle");
    let words = ["restart", "worker-shop", "--wait", "5s"];
    let _ = captain.run(&words).ok();
    let next = world.agent("worker-shop");
    assert_ne!(next.pid(), worker.pid());
    assert_eq!(next.conversation(), worker.conversation());
}

/// The lines of an output that name a soldier, in the list of the closed ones
/// too.
#[track_caller]
fn recorded(world: &World, output: &Output, soldier: &str) -> String {
    let closed = world.user(&["list", "--closed"]).ok();
    let is_kept = |line: &&str| closed.stdout.lines().any(|kept| kept == *line);
    let mut lines = output.stdout.lines().filter(|line| line.contains(soldier));
    let line = lines.find(is_kept);
    line.unwrap_or_else(|| panic!("no line about `{soldier}` of {output} in {closed}"))
        .to_owned()
}

// VERIFIES closing:each-close-is-recorded
#[test]
#[ignore = "Each close leaves one line: needs `agents-army restart` and `agents-army retire`"]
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
    world.wait_for_soldier("worker-shop", "state", "idle");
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

// VERIFIES closing:each-close-is-recorded
#[test]
#[ignore = "Each close leaves one line: needs `agents-army refresh` and `agents-army handoff`"]
fn the_next_generation_gets_the_line_of_its_refresh() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = ready(&captain, "refresh");
    captain.start_turn("Go on in a fresh context.");
    let next = refresh(&world, "captain-shop", &captain);
    let first = next.first_message();
    let closed = world.user(&["list", "--closed"]).ok().stdout;
    let mut lines = closed.lines().filter(|line| line.contains("refresh"));
    let line = lines.next().unwrap_or_else(|| panic!("{closed}"));
    assert!(line.contains("captain-shop"), "{line}");
    assert!(dashboard::holds_a_time(line), "{line}");
    assert!(first.contains(line), "no `{line}` in {first}");
}

/// The one line of `agents-army prune` about a soldier.
#[track_caller]
fn one_line(output: &Output, soldier: &str) {
    let about = |line: &&str| {
        line.split(|sign: char| !(sign.is_alphanumeric() || sign == '-'))
            .any(|word| word == soldier)
    };
    assert_eq!(
        output.stdout.lines().filter(about).count(),
        1,
        "`{soldier}` in {output}"
    );
}

#[track_caller]
fn script_state(world: &World, script: &str) -> Value {
    let words = ["script", "show", script, "--json"];
    world.user(&words).ok().json()["state"].clone()
}

// VERIFIES closing:prune-archives-ended-soldiers
#[test]
#[ignore = "A prune archives the soldiers that ended: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, `agents-army close`, `agents-army resume`, `agents-army prune`, `agents-army script`, `agents-army run`, and `agents-army handoff`"]
fn prune_archives_ended_soldiers() {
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
    let before = world.soldiers();
    assert_eq!(before.len(), 8);
    // Each soldier can look first.
    let preview = captain.run(&["prune", "--dry-run"]).ok();
    let refusal = captain.run(&["prune"]).refused();
    for word in ["user", "general", "--dry-run"] {
        let _ = refusal.clone().error_says(word);
    }
    assert_eq!(world.soldiers(), before);

    let output = world.user(&["prune"]).ok();
    assert_eq!(preview.stdout, output.stdout);
    let archived = [
        "worker-one",
        "worker-two",
        "worker-three",
        "worker-four",
        "lieutenant-shop",
    ];
    for soldier in archived {
        one_line(&output, soldier);
        assert!(!is_listed(&world, soldier), "{soldier} after {output}");
    }
    assert!(is_listed(&world, "captain-shop"));
    // The worker of the lieutenant runs on, and moves.
    assert!(painter.runs());
    one_line(&output, "worker-paint");
    let mut lines = output.stdout.lines();
    let line = lines.find(|line| line.contains("worker-paint")).unwrap();
    assert!(line.contains("captain-shop"), "{output}");
    assert_eq!(world.soldier("worker-paint")["superior"], "captain-shop");
    for (task, status) in [
        ("one", "todo"),
        ("two", "todo"),
        ("three", "todo"),
        ("four", "review"),
    ] {
        assert_eq!(task_status(&captain, task), status, "of {task}");
    }

    // What the soldiers held.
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

    // An archived soldier finds its answered question, which it closes.
    let _ = world.user(&["resume", "worker-one"]).ok();
    let close = ["close", &question, "--result", "The way is clear."];
    let _ = world.agent("worker-one").run(&close).ok();

    // It comes back with its task file too.
    let _ = captain.run(&["resume", "lieutenant-shop"]).ok();
    let lead = world.agent("lieutenant-shop");
    assert_eq!(task_status(&lead, "paint-it"), "todo");
    world.wait_for_soldier("lieutenant-shop", "state", "idle");
    ends(&world, &lead);
    one_line(&general.run(&["prune"]).ok(), "lieutenant-shop");
    assert!(!is_listed(&world, "lieutenant-shop"));
}

/// Open the only soldier of a project in its own session, let something happen
/// there, and retire the soldier. The result is the id of the session and of the
/// decision about it.
#[track_caller]
fn empty_session(world: &World, dir: &Path, before: impl FnOnce(&str)) -> (String, String) {
    let project = dir.file_name().unwrap().to_string_lossy().into_owned();
    let name = format!("captain-{project}");
    let _ = world.open(&name, "captain", dir);
    let session = world.terminal.tab_of(&name).session;
    before(&session);
    let known = world.pending();
    let _ = world.user(&["retire", &name, "--now"]).ok();
    let asked = || {
        let mut items = world.pending();
        items.retain(|item| item["kind"] == "decision" && !known.contains(item));
        items
    };
    let item = wait_for("decision about the session", || asked().pop());
    never_within(Duration::from_secs(1), "second decision", || {
        Some(asked()).filter(|items| items.len() != 1)
    });
    assert!(item["soldier"].is_null(), "{item}");
    assert!(has_session(world, &session));
    (session, item["id"].as_str().unwrap().to_owned())
}

fn has_session(world: &World, session: &str) -> bool {
    world.terminal.sessions().iter().any(|id| id == session)
}

// VERIFIES closing:empty-session-is-kept
#[test]
#[ignore = "An empty session closes only on a choice of the user: needs `agents-army retire`"]
fn empty_session_is_kept() {
    let world = World::new();
    let shop = world.project("shop");
    let (session, id) = empty_session(&world, &shop.dir, |_| {
        // Another soldier of the session ends first, and nothing asks yet.
        let _ = world.open("worker-shop", "worker", &shop.dir);
        let _ = world.user(&["retire", "worker-shop", "--now"]).ok();
        assert!(world.pending().is_empty());
    });
    // The user opened this file since the question.
    world.empty_editor().draw("quill: shop.rs\nfn shop() {}\n");
    let _ = world.user(&["answer", &id, "1"]);
    wait_for("item that names the editor", || {
        let mut items = world.pending().into_iter();
        items.find(|item| {
            item["title"]
                .as_str()
                .is_some_and(|title| title.contains("quill"))
        })
    });
    never_within(Duration::from_secs(1), "the end of the session", || {
        (!has_session(&world, &session)).then_some(())
    });

    // A program in the shell counts too.
    let follow = |session: &str| {
        let tabs = world.terminal.tabs();
        let first = tabs.iter().find(|tab| tab.session == *session).unwrap();
        first.panes[1].keys("tail -f README.md\r");
        let _ = first.panes[1].shows("A project.");
    };
    let blog = world.project("blog");
    let (session, id) = empty_session(&world, &blog.dir, |_| {});
    follow(&session);
    let _ = world.user(&["answer", &id, "1"]);
    never_within(Duration::from_secs(1), "the end of the session", || {
        (!has_session(&world, &session)).then_some(())
    });

    // Where it runs already at the close, no question comes.
    let tea = world.project("tea");
    let _ = world.open("captain-tea", "captain", &tea.dir);
    let session = world.terminal.tab_of("captain-tea").session;
    follow(&session);
    let known = world.pending();
    let output = world.user(&["retire", "captain-tea", "--now"]).ok();
    assert!(output.text().contains("tail"), "{output}");
    never_within(Duration::from_secs(1), "a decision", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["kind"] == "decision" && !known.contains(item))
    });
    assert!(has_session(&world, &session));

    // The user keeps one empty session, and closes another one.
    let wiki = world.project("wiki");
    let (session, id) = empty_session(&world, &wiki.dir, |_| {});
    let _ = world.user(&["answer", &id, "2"]).ok();
    never_within(Duration::from_secs(1), "the end of the session", || {
        (!has_session(&world, &session)).then_some(())
    });
    let news = world.project("news");
    let (session, id) = empty_session(&world, &news.dir, |_| {});
    let _ = world.user(&["answer", &id, "1"]).ok();
    wait_up_to(Duration::from_secs(10), "session that closes", || {
        (!has_session(&world, &session)).then_some(())
    });
}

/// No decision about a session waits, and none comes.
#[track_caller]
fn asks_nothing(world: &World) {
    never_within(Duration::from_secs(1), "a decision", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["kind"] == "decision")
    });
}

// VERIFIES closing:retirement-waits-for-the-report
#[test]
#[ignore = "A soldier retires after its final report: needs `agents-army retire`"]
fn a_process_that_runs_on_stops_a_retirement() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    world.before_the_action("lark-close", "exit 3\n");
    let retire = ["retire", "worker-shop", "--now"];
    let output = world.user(&retire).refused();
    let _ = output
        .error_says("closing/no-terminal")
        .error_says(&worker.pid().to_string())
        .error_says("can still end");
    assert!(worker.runs());
    assert!(is_listed(&world, "worker-shop"));
    world.mend_the_action("lark-close");
    let _ = world.user(&retire).ok();
    assert!(!worker.runs());
    assert!(!is_listed(&world, "worker-shop"));
}

// VERIFIES closing:empty-session-is-kept
#[test]
#[ignore = "An empty session closes only on a choice of the user: needs `agents-army prune`"]
fn a_prune_of_the_last_soldier_asks_about_the_session() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let session = world.terminal.tab_of("captain-shop").session;
    ends(&world, &captain);
    // The soldier can still come back, so nothing asks yet.
    asks_nothing(&world);
    let _ = world.user(&["prune"]).ok();
    assert!(!is_listed(&world, "captain-shop"));
    let item = wait_for("decision about the session", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["kind"] == "decision")
    });
    assert!(item["soldier"].is_null(), "{item}");
    assert!(has_session(&world, &session));
    let id = item["id"].as_str().unwrap();
    let _ = world.user(&["answer", id, "1"]).ok();
    wait_up_to(Duration::from_secs(10), "session that closes", || {
        (!has_session(&world, &session)).then_some(())
    });
}

// VERIFIES closing:empty-session-is-kept
#[test]
#[ignore = "An empty session closes only on a choice of the user: needs `agents-army retire` and `agents-army session close`"]
fn a_session_with_no_known_screen_stays() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let (session, id) = empty_session(&world, &shop.dir, |_| {});
    // Nobody knows now whether the editor is empty.
    world.before_the_action("lark-screen", "exit 3\n");
    let _ = world.user(&["answer", &id, "1"]);
    never_within(Duration::from_secs(1), "the end of the session", || {
        (!has_session(&world, &session)).then_some(())
    });
    world.mend_the_action("lark-screen");

    // The tabs can still close after the action failed.
    world.before_the_action("lark-close", "exit 3\n");
    let output = world.user(&["session", "close", "captain-shop"]);
    assert!(output.text().contains("can still close"), "{output}");
    assert!(has_session(&world, &session));
}

// VERIFIES closing:empty-session-is-kept
#[test]
#[ignore = "An empty session closes only on a choice of the user: needs `agents-army retire`, `agents-army session close`, and `agents-army message user`"]
fn the_user_closes_an_empty_session_by_a_command() {
    let world = World::new();
    let closes = |session: &str| {
        wait_up_to(Duration::from_secs(10), "session that closes", || {
            (!has_session(&world, session)).then_some(())
        });
    };
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let session = world.terminal.tab_of("captain-shop").session;
    captain.on_next_message(&["message", "user", "done: the shop works"]);
    let words = ["retire", "captain-shop", "--session"];
    let _ = world.user(&words).ok();
    assert!(!is_listed(&world, "captain-shop"));
    closes(&session);
    asks_nothing(&world);

    // The command also closes a session that the program already asked about.
    let blog = world.project("blog");
    let (session, _) = empty_session(&world, &blog.dir, |_| {});
    let close = ["session", "close", "captain-blog"];
    let _ = world.user(&close).ok();
    closes(&session);
    asks_nothing(&world);
    // Now the soldier has no session any more.
    let _ = world.user(&close).refused();

    // What runs in the session keeps it, and the output names it.
    let wiki = world.project("wiki");
    let captain = world.open("captain-wiki", "captain", &wiki.dir);
    let session = world.terminal.tab_of("captain-wiki").session;
    let stays = || {
        never_within(Duration::from_secs(1), "the end of the session", || {
            (!has_session(&world, &session)).then_some(())
        });
    };
    let close = ["session", "close", "captain-wiki"];
    for words in [&close, &["retire", "captain-wiki", "--session"]] {
        let _ = captain.run(words).refused();
    }
    assert!(captain.runs());
    world.empty_editor().draw("quill: wiki.md\nA page.\n");
    let words = ["retire", "captain-wiki", "--now", "--session"];
    let output = world.user(&words).ok();
    assert!(output.text().contains("quill"), "{output}");
    assert!(!is_listed(&world, "captain-wiki"));
    stays();
    let _ = world.user(&close).refused().error_says("quill");
    stays();
}

// VERIFIES closing:empty-session-is-kept
#[test]
#[ignore = "An empty session closes only on a choice of the user: needs `agents-army retire` and `agents-army session close`"]
fn no_superior_closes_a_session() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let stays = |session: &str| {
        never_within(Duration::from_secs(1), "the end of the session", || {
            (!has_session(&world, session)).then_some(())
        });
    };

    // The general can retire both captains, so only the session is not allowed.
    let blog = world.project("blog");
    let _ = world.open_under(&general, "captain-blog", "captain", &blog.dir);
    let session = world.terminal.tab_of("captain-blog").session;
    let _ = general.run(&["retire", "captain-blog", "--now"]).ok();
    assert!(!is_listed(&world, "captain-blog"));
    let _ = general.run(&["session", "close", "captain-blog"]).refused();
    stays(&session);

    let wiki = world.project("wiki");
    let _ = world.open_under(&general, "captain-wiki", "captain", &wiki.dir);
    let session = world.terminal.tab_of("captain-wiki").session;
    let retire = ["retire", "captain-wiki", "--now"];
    let _ = general
        .run(&[&retire[..], &["--session"]].concat())
        .refused();
    stays(&session);
    assert!(is_listed(&world, "captain-wiki"));
    let _ = general.run(&retire).ok();
    stays(&session);
}
