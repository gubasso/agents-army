//! The rules of `docs/specs/SPEC-questions.md`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::dashboard;
use crate::support::{Agent, BRIEF, Doing, Output, World, never_within, wait_for};
use crate::times;

const A_MOMENT: Duration = Duration::from_millis(500);

/// How often a text reached the agent.
fn count(agent: &Agent, text: &str) -> usize {
    agent.messages().join("\n").matches(text).count()
}

/// The id that `agents-army ask` prints.
#[track_caller]
fn id_of(output: &Output) -> String {
    let id = output.stdout.trim_end().strip_prefix("id=").unwrap_or("");
    let number = id.strip_prefix('d').unwrap_or("");
    let is_a_number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    assert!(is_a_number, "no line `id=d<number>` alone in {output}");
    id.to_owned()
}

/// The question that waits, or nothing after its end.
#[track_caller]
fn item(world: &World, id: &str) -> Option<Value> {
    world.pending().into_iter().find(|item| item["id"] == id)
}

#[track_caller]
fn box_of(world: &World, id: &str) -> Value {
    item(world, id).map_or(Value::Null, |item| item["box"].clone())
}

/// Ask an open question.
#[track_caller]
fn ask_openly(agent: &Agent, question: &str) -> String {
    let words = ["ask", question, "--context", "Any word works.", "--open"];
    id_of(&agent.run(&words).ok())
}

// VERIFIES questions:answer-goes-to-the-asker
#[test]
fn a_typed_answer_goes_to_the_asker() {
    let world = World::new();
    let _ = typed_answers_go_to_the_asker(&world);
}

#[track_caller]
fn typed_answers_go_to_the_asker(world: &World) -> Agent {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let question = worker.ask("Which way?");

    let _ = world.user(&["answer", &question, "2"]).ok();
    let message = times::without_the_time(&worker.wait_for_message("the second way"));
    let form = |id: &str, question: &str, answer: &str| {
        format!("[answer to {id} from the user]\nquestion:\n> {question}\nanswer:\n> {answer}")
    };
    let expected = form(&question, "Which way?", "2, the second way");
    assert_eq!(message.trim_end(), expected);
    never_within(A_MOMENT, "another message", || {
        let again = count(&worker, "the second way") != 1;
        let above = count(&captain, "the second way") + count(&general, "the second way");
        (again || above > 0).then_some(())
    });
    assert_eq!(captain.messages().len(), 1, "only its brief");
    assert_eq!(general.messages().len(), 1, "only its brief");

    // A long text arrives whole.
    let openly = ask_openly(&worker, "Which bird?");
    let text = format!("a heron {} at the pond", "-".repeat(9000));
    let _ = world.user(&["answer", &openly, &text]).ok();
    let message = times::without_the_time(&worker.wait_for_message("at the pond"));
    assert_eq!(message.trim_end(), form(&openly, "Which bird?", &text));
    worker
}

// VERIFIES questions:answer-goes-to-the-asker
#[test]
#[ignore = "An answer goes only to the soldier that asked: needs the dashboard"]
fn answer_goes_to_the_asker() {
    let world = World::new();
    let worker = typed_answers_go_to_the_asker(&world);
    // An edit is an answer too.
    let edited = worker.ask("Which door?");
    let inbox = dashboard::open_item(&world, &edited, "Which door?");
    dashboard::edit(&world, &inbox, "Which door?", |text| {
        text.replace("the second way", "the second way, by boat")
    });
    // The editor shows the title too, but not the boxes.
    inbox.shows("Drafts").keys("s");
    inbox.keys("y");
    let message = times::without_the_time(&worker.wait_for_message(&edited));
    let start =
        format!("[answer to {edited} from the user]\nquestion:\n> Which door?\nanswer: edited\n> ");
    let change = message.strip_prefix(&start);
    let change = change.unwrap_or_else(|| panic!("no `{start}` in {message}"));
    assert!(change.contains("the second way, by boat"), "{message}");
    // This text stands far from the change.
    assert!(!change.contains("Both ways work."), "{message}");
}

// VERIFIES questions:only-the-user-answers
#[test]
fn no_soldier_answers_a_question() {
    let world = World::new();
    let _ = soldiers_answer_no_question(&world);
}

#[track_caller]
fn soldiers_answer_no_question(world: &World) -> Agent {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let question = ask_openly(&captain, "Which bird?");

    let _ = captain.run(&["answer", &question, "a swan"]).refused();
    let _ = worker.run(&["answer", &question, "a swan"]).refused();
    assert_eq!(box_of(world, &question), "inbox");

    let _ = world.user(&["answer", &question, "a heron"]).ok();
    let second = world
        .user(&["answer", &question, "a robin"])
        .refused()
        .says("a heron");
    assert!(dashboard::holds_a_time(&second.text()), "{second}");
    let message = captain.wait_for_message("a heron");
    assert_eq!(message.lines().last(), Some("> a heron"));
    never_within(A_MOMENT, "another answer", || {
        let refused = count(&captain, "a swan") + count(&captain, "a robin");
        (refused > 0 || count(&captain, "a heron") != 1).then_some(())
    });
    captain
}

// VERIFIES questions:only-the-user-answers
#[test]
#[ignore = "Only the user answers: needs the refusal of an answer with no sign of the user"]
fn only_the_user_answers() {
    let world = World::new();
    let captain = soldiers_answer_no_question(&world);
    // A call with no sign of the user is no answer of the user.
    let open = ask_openly(&captain, "Which tree?");
    let hidden = world
        .command(&["answer", &open, "an oak"])
        .with_no_terminal();
    let _ = hidden.run().refused().error_says("agents-army inbox");
    assert_eq!(box_of(&world, &open), "inbox");
    let _ = world.user(&["answer", &open, "a lime"]).ok();
    let _ = captain.wait_for_message("a lime");
    assert_eq!(count(&captain, "an oak"), 0);
}

// VERIFIES questions:only-the-user-answers
#[test]
fn the_user_answers_from_stdin() {
    let world = World::new();
    let _ = answers_come_from_stdin(&world);
}

#[track_caller]
fn answers_come_from_stdin(world: &World) -> (Agent, String) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let answer = |id: &str, text: &str| world.command(&["answer", id, "-"]).stdin(text).run();

    // A line end after the number is no part of it.
    let way = captain.ask("Which way?");
    let _ = answer(&way, "2\n").ok();
    let _ = captain.wait_for_message("the second way");
    let open = ask_openly(&captain, "Which bird?");
    let _ = answer(&open, "").refused();
    assert_eq!(box_of(world, &open), "inbox");
    let _ = answer(&open, "a heron\nand a swan\n").ok();
    let message = captain.wait_for_message("a heron");
    assert!(message.contains("and a swan"), "{message}");
    (captain, way)
}

// VERIFIES questions:only-the-user-answers
#[test]
#[ignore = "Only the user answers: needs `agents-army close` and the dashboard"]
fn an_answer_comes_from_stdin() {
    let world = World::new();
    let (captain, way) = answers_come_from_stdin(&world);
    // The result of a question comes in the same way.
    let words = ["close", &way, "--result", "-"];
    let _ = captain.run_with_stdin(&words, "The bridge stands.\n").ok();
    assert!(item(&world, &way).is_none());
    let done = dashboard::open(&world, &["--tab", "decisions"]);
    dashboard::go_to_box(&done, "Done");
    done.shows("The bridge stands.");
}

/// Neither the user nor an agent with no rank can ask.
#[track_caller]
fn only_a_ranked_soldier_asks(world: &World, dir: &Path) {
    let words = ["ask", "Which one?", "--context", "Two doors.", "--open"];
    let no_question = || {
        let items = world.pending();
        assert!(
            items.iter().all(|item| item["kind"] != "decision"),
            "{items:?}"
        );
    };
    let _ = world.user_in(dir, &words).refused();
    no_question();
    let agent = world.agent_on(world.in_lark(dir, &["claude"]).main());
    let _ = agent.wait_until_idle();
    let _ = world.unknown_soldier(dir);
    let _ = agent.run(&words).refused().error_says("agents-army adopt");
    no_question();
    agent.kill();
}

const DOORS: [&str; 2] = ["--context", "The shop has two doors."];
const LEFT: [&str; 2] = ["--option", "the left one"];
const RIGHT: [&str; 2] = ["--option", "the right one"];

// VERIFIES questions:question-carries-its-context
#[test]
fn a_question_with_a_missing_part_is_refused() {
    let world = World::new();
    let _ = each_missing_part_is_named(&world);
}

#[track_caller]
fn each_missing_part_is_named(world: &World) -> Agent {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let refused = |words: &[&[&str]], missing: &str| {
        let output = captain.run(&[&["ask"], &words.concat()[..]].concat());
        let output = output.ends_with(2);
        let text = output.text().to_lowercase();
        assert!(text.contains(missing), "no `{missing}` in {output}");
        assert!(world.pending().is_empty(), "after {output}");
    };
    refused(&[&["Which one?"]], "context");
    refused(&[&["Which one?"], &LEFT, &RIGHT], "context");
    refused(&[&["Which one?"], &DOORS], "option");
    refused(&[&["Which one?"], &DOORS, &LEFT], "option");
    let third = ["--recommend", "3"];
    refused(&[&["Which one?"], &DOORS, &LEFT, &RIGHT, &third], "3");
    refused(&[&DOORS, &LEFT, &RIGHT], "question");
    // The question and each option have one line.
    refused(&[&["Which one?\nThis one?"], &DOORS, &LEFT, &RIGHT], "line");
    let two_lines = ["--option", "the left one\nor the right one"];
    refused(&[&["Which one?"], &DOORS, &LEFT, &two_lines], "line");
    only_a_ranked_soldier_asks(world, &shop.dir);
    captain
}

// VERIFIES questions:question-carries-its-context
#[test]
#[ignore = "A question carries its context: needs the dashboard"]
fn question_carries_its_context() {
    let world = World::new();
    let captain = each_missing_part_is_named(&world);
    let words = [
        &["ask", "Which one?"][..],
        &DOORS,
        &LEFT,
        &RIGHT,
        &["--recommend", "2"],
    ];
    let with_options = id_of(&captain.run(&words.concat()).ok());
    let inbox = dashboard::open_item(&world, &with_options, "Which one?");
    inbox.shows("The shop has two doors.").shows("the left one");
    let marked: Vec<String> = inbox
        .lines()
        .into_iter()
        .filter(|line| line.to_lowercase().contains("recommend"))
        .collect();
    assert_eq!(marked.len(), 1, "{marked:#?}");
    assert!(marked[0].contains("the right one"), "{marked:#?}");
    dashboard::leave(&inbox);

    let words = ["ask", "Which name?", "--context", "-", "--open"];
    let context = "The shop needs a name.\nIt sells tea.\n";
    let openly = id_of(&captain.run_with_stdin(&words, context).ok());
    let inbox = dashboard::open_item(&world, &openly, "Which name?");
    inbox.shows("The shop needs a name.").shows("It sells tea.");
}

// VERIFIES questions:soldier-corrects-its-question
#[test]
#[ignore = "A soldier corrects its open question: needs `agents-army reply` and the dashboard"]
fn soldier_corrects_its_question() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let title = "Which way?";
    let id = captain.ask(title);
    dashboard::send_a_message(&world, &id, title, "What does option 1 cost?", &captain);
    assert_eq!(box_of(&world, &id), "sent");

    let words = [
        "reply",
        &id,
        "It costs five coins.",
        "--option",
        "the way for five coins",
        "--option",
        "the second way",
    ];
    let _ = captain.run(&words).ok();
    assert_eq!(box_of(&world, &id), "inbox");
    let inbox = dashboard::open_item(&world, &id, title);
    inbox
        .shows("the way for five coins")
        .shows("Both ways work.")
        .hides("the first way");
    inbox.keys("h");
    inbox.shows("the first way");
    inbox.close();

    // A draft of the user stays, and the new version shows beside it.
    let inbox = dashboard::open_item(&world, &id, title);
    dashboard::edit(&world, &inbox, title, |text| {
        text.replace("## Notes", "## Notes\n\nI like the heron.")
            .replace("the second way", "the second way, by boat")
    });
    assert_eq!(box_of(&world, &id), "drafts");
    let words = [
        "reply",
        &id,
        "One more fact.",
        "--context",
        "A bridge is new.",
    ];
    let _ = captain.run(&words).ok();
    inbox.shows("A bridge is new.").shows("I like the heron.");
    inbox.shows("the second way, by boat");
    inbox.keys("e");
    let editor = world.editor();
    let draft = editor.read();
    assert!(draft.contains("I like the heron."), "{draft}");
    assert!(draft.contains("the second way, by boat"), "{draft}");
    editor.close();
    inbox.shows(title);

    // Only the named part changed, so the options are the ones from before.
    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = captain.wait_for_message("the way for five coins");
}

/// Add a task to the file of a soldier.
#[track_caller]
fn add_task(owner: &Agent, id: &str) {
    let words = [
        "task",
        "add",
        id,
        "--summary",
        "One part of the work.",
        "--order",
        "Build that part.",
        "--done-when",
        "The part works.",
    ];
    let _ = owner.run(&words).ok();
}

#[track_caller]
fn task(owner: &Agent, id: &str) -> Value {
    let task = owner.run(&["task", "show", id, "--json"]).ok().json();
    task["task"].clone()
}

// VERIFIES questions:waiting-task-is-blocked
#[test]
#[ignore = "A question can block a task: needs `agents-army task start` and `agents-army task show`"]
fn waiting_task_is_blocked() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_task(&captain, "add-login");
    add_task(&captain, "add-cart");
    let ready = || captain.run(&["task", "ready", "--json"]).ok().json();
    // The specs give no order for the ready tasks with no track.
    let mut both = ready()["no_track"].as_array().unwrap().clone();
    both.sort_by_key(ToString::to_string);
    assert_eq!(both, ["add-cart", "add-login"]);
    let ask = |agent: &Agent, task: &str| {
        let words = [
            "ask",
            "Which method?",
            "--context",
            "Both work.",
            "--open",
            "--task",
            task,
        ];
        agent.run(&words)
    };

    let question = id_of(&ask(&captain, "add-login").ok());
    let entry = format!("decision:{question}");
    let waits = serde_json::json!([entry]);
    assert_eq!(task(&captain, "add-login")["waits_for"], waits);
    let now = ready();
    assert_eq!(now["no_track"], serde_json::json!(["add-cart"]));
    assert_eq!(now["blocked"][0]["id"], "add-login");
    assert_eq!(now["blocked"][0]["by"], waits);

    // A task in `doing` stays there. Its worker names no other task.
    let _ = captain.run(&["task", "start", "add-cart"]).ok();
    let worker = world.agent("worker-add-cart");
    worker.wait_until_idle();
    let of_the_worker = id_of(&ask(&worker, "add-cart").ok());
    let _ = ask(&worker, "add-login").refused();
    assert_eq!(world.pending().len(), 2);
    assert_eq!(task(&captain, "add-login")["waits_for"], waits);
    assert_eq!(task(&captain, "add-cart")["status"], "doing");
    let _ = captain.run(&["task", "list"]).ok().says(&of_the_worker);
    let waits_for = || {
        let list = captain.run(&["task", "list", "--json"]).ok().json();
        let mut tasks = list["tasks"].as_array().unwrap().iter();
        let cart = tasks.find(|task| task["id"] == "add-cart").unwrap();
        assert_eq!(cart["ready"], false, "{cart}");
        cart["blocked_by"].clone()
    };
    let entry = format!("decision:{of_the_worker}");
    assert_eq!(waits_for(), serde_json::json!([entry]));
    let _ = world.user(&["answer", &of_the_worker, "a cup"]).ok();
    assert_eq!(waits_for(), serde_json::json!([]));
    assert_eq!(task(&captain, "add-cart")["status"], "doing");

    // One message can name the task more than once.
    let news = |agent: &Agent| {
        let messages = agent.messages().into_iter();
        messages.filter(|text| text.contains("add-login")).count()
    };
    assert_eq!(news(&captain), 0);
    let _ = world.user(&["answer", &question, "the magic link"]).ok();
    assert_eq!(ready()["no_track"], serde_json::json!(["add-login"]));
    let _ = captain.wait_for_message("add-login");
    never_within(A_MOMENT, "the news again", || {
        (news(&captain) != 1 || news(&worker) > 0).then_some(())
    });
}

/// The program writes the question and its options, and the words of the soldier
/// are the reason.
#[track_caller]
fn only_a_reason_stands_beside_the_action(world: &World, general: &Agent) {
    let action = ["ask", "--authorize", "retire captain-shop"];
    let before = world.pending();
    for wrong in [
        &["--option", "the left one"][..],
        &["--recommend", "1"],
        &["--open"],
    ] {
        let _ = general.run(&[&action[..], wrong].concat()).ends_with(2);
        assert_eq!(world.pending(), before, "after {wrong:?}");
    }
    let reason = ["Can the captain go?", "--context", "The shop is closed."];
    let order = id_of(&general.run(&[&action[..], &reason].concat()).ok());
    let title = item(world, &order).unwrap()["title"].clone();
    assert!(title.as_str().unwrap().contains("captain-shop"), "{title}");
    let inbox = dashboard::open_item(world, &order, "captain-shop");
    inbox.shows(reason[0]).shows(reason[2]);
    dashboard::leave(&inbox);
    let _ = general
        .run(&["close", &order, "--result", "It stays."])
        .ok();
}

/// The question of an adoption names the agent, its command, and the folder, and
/// it permits no other agent.
#[track_caller]
fn an_adoption_names_its_agent(world: &World, general: &Agent, unknown: &str, dir: &Path) {
    world.enable_agent("claude-safe", &["env", "claude"], "claude");
    let agents = world.agents();
    let by_hand = agents.iter().find(|agent| agent.soldier().is_none());
    let by_hand = by_hand.unwrap();
    by_hand.start_turn("Hello.");
    by_hand.end_turn();
    let ask = |action: &str| general.run(&["ask", "--authorize", action]);
    let action = format!("adopt {unknown} worker captain-blog");
    // Two entries have the profile, so the action has to name one of them.
    let _ = ask(&action).failed();
    let order = id_of(&ask(&format!("{action} claude-safe")).ok());
    let inbox = dashboard::open_item(world, &order, unknown);
    inbox.shows("claude-safe").shows("env claude");
    inbox.shows(&dir.display().to_string());
    dashboard::leave(&inbox);
    let _ = world.user(&["answer", &order, "1"]).ok();
    let words = ["adopt", unknown, "worker", "--superior", "captain-blog"];
    let words = [&words[..], &["--order", &order, "--agent"]].concat();
    let _ = general.run(&[&words[..], &["claude"]].concat()).refused();
    assert!(by_hand.runs());
    let _ = general.run(&[&words[..], &["claude-safe"]].concat()).ok();
    world.disable_agent("claude-safe");
}

/// The general asks for an action, and the title of the item holds the words.
#[track_caller]
fn authorize(world: &World, general: &Agent, action: &str, words: &[&str]) -> String {
    let order = id_of(&general.run(&["ask", "--authorize", action]).ok());
    let title = item(world, &order).unwrap()["title"].clone();
    for word in words {
        assert!(title.as_str().unwrap().contains(word), "{title}");
    }
    order
}

// VERIFIES questions:authorization-names-one-action
#[test]
fn the_item_names_the_action() {
    let world = World::new();
    let _ = items_name_their_action(&world);
}

#[track_caller]
fn items_name_their_action(world: &World) -> (PathBuf, Agent, Agent, String, String) {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let _ = world.open("colonel-move", "colonel", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let blog = world.project("blog");
    let _ = world.open_under(&general, "captain-blog", "captain", &blog.dir);
    let _ = general
        .run(&["ask", "--authorize", "praise captain-shop"])
        .ends_with(2);
    let retire = authorize(
        world,
        &general,
        "retire captain-shop",
        &["retire", "captain-shop", "general"],
    );
    for wrong in ["later", "3"] {
        let output = world.user(&["answer", &retire, wrong]).failed();
        let text = output.text().to_lowercase();
        for choice in ["1", "yes", "2", "no"] {
            assert!(text.contains(choice), "no `{choice}` in {output}");
        }
        assert_eq!(box_of(world, &retire), "inbox");
    }
    let _ = world.user(&["answer", &retire, "2"]).ok();
    let _ = authorize(
        world,
        &general,
        "move captain-shop colonel-move",
        &["move", "captain-shop", "colonel-move"],
    );

    let _ = authorize(
        world,
        &general,
        "promote captain-shop lieutenant captain-blog",
        &["promote", "captain-shop", "lieutenant", "captain-blog"],
    );
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let _ = by_hand.wait_until_idle();
    by_hand.start_turn("Hello.");
    by_hand.end_turn();
    let unknown = world.unknown_soldier(&shop.dir);
    let _ = authorize(
        world,
        &general,
        &format!("adopt {unknown} worker captain-blog"),
        &["adopt", &unknown, "worker", "captain-blog"],
    );
    (shop.dir, general, captain, unknown, retire)
}

// VERIFIES questions:authorization-names-one-action
#[test]
#[ignore = "An authorization is for one action: needs `agents-army restart`, `agents-army retire`, `agents-army close`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, `agents-army move`, the dashboard, and the failure of an opening whose agent ends at once"]
fn authorization_names_one_action() {
    let world = World::new();
    let (shop, general, captain, unknown, retire) = items_name_their_action(&world);
    only_a_reason_stands_beside_the_action(&world, &general);
    let words = ["retire", "captain-shop", "--order", &retire];
    let _ = general.run(&words).refused();
    assert!(captain.runs());
    an_adoption_names_its_agent(&world, &general, &unknown, &shop);

    // An action that failed does not use the authorization up.
    let order = authorize(
        &world,
        &general,
        "restart captain-shop",
        &["restart", "captain-shop", "general"],
    );
    let _ = world.user(&["answer", &order, "1"]).ok();
    let restart = ["restart", "captain-shop", "--order", &order];
    world.program_fails("claude", "Please log in");
    let _ = general.run(&restart).failed();
    world.program_works("claude");
    let _ = general.run(&["resume", "captain-shop"]).ok();
    world.wait_for_soldier("captain-shop", "state", "idle");
    let _ = general.run(&restart).ok();
    world.wait_for_soldier("captain-shop", "state", "idle");
    let again = world.agent("captain-shop");
    let _ = general.run(&restart).refused();
    assert!(again.runs());
}

// VERIFIES questions:asker-closes-its-question
#[test]
#[ignore = "The soldier closes its question after its work: needs `agents-army close` and the dashboard"]
fn asker_closes_its_question() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let question = captain.ask("Which way?");
    let _ = world.user(&["answer", &question, "2"]).ok();
    let _ = captain.wait_for_message("the second way");
    assert_eq!(box_of(&world, &question), "sent");

    let close = ["close", &question, "--result", "The bridge stands."];
    let _ = worker.run(&close).refused();
    let _ = captain.run(&close[..2]).ends_with(2);
    assert_eq!(box_of(&world, &question), "sent");
    let _ = captain.run(&close).ok();
    assert!(item(&world, &question).is_none());

    // Nobody answered this one, so the soldier takes it back.
    let second = captain.ask("Which bird?");
    let words = ["close", &second, "--result", "The heron left."];
    let _ = captain.run(&words).ok();
    assert!(item(&world, &second).is_none());
    let _ = world.user(&["answer", &second, "1"]).refused();

    for (title, result) in [
        ("Which way?", "The bridge stands."),
        ("Which bird?", "The heron left."),
    ] {
        let done = dashboard::open(&world, &["--tab", "decisions"]);
        dashboard::go_to_box(&done, "Done");
        done.shows("Which way?").shows("Which bird?");
        done.keys("/");
        done.keys(title);
        done.keys("\r");
        done.shows(title).shows(result);
        dashboard::leave(&done);
    }
}

// VERIFIES questions:asker-closes-its-question
#[test]
#[ignore = "The soldier closes its question after its work: needs `agents-army close` and the dashboard"]
fn a_superior_or_the_user_closes_an_answered_question() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let other = world.open_under(&captain, "worker-late", "worker", &shop.dir);
    let callers = [
        ("Which way?", "The user is done.", None),
        ("Which bird?", "The captain is done.", Some(&captain)),
        ("Which door?", "The general is done.", Some(&general)),
    ];
    for (title, reason, caller) in callers {
        let run =
            |words: &[&str]| caller.map_or_else(|| world.user(words), |agent| agent.run(words));
        let question = worker.ask(title);
        let close = ["close", &question, "--result", reason];
        // Only the soldier that asked can take it back.
        let open = item(&world, &question).unwrap();
        let _ = run(&close).refused();
        assert_eq!(item(&world, &question).unwrap(), open, "{reason}");

        let _ = world.user(&["answer", &question, "1"]).ok();
        assert_eq!(box_of(&world, &question), "sent");
        let _ = other.run(&close).refused();
        assert_eq!(box_of(&world, &question), "sent");
        let _ = run(&close).ok();
        assert!(item(&world, &question).is_none(), "{reason}");
        let done = dashboard::open(&world, &["--tab", "decisions"]);
        dashboard::go_to_box(&done, "Done");
        done.keys("/");
        done.keys(title);
        done.keys("\r");
        done.shows(reason);
        dashboard::leave(&done);
    }
}

/// The whole question reaches the aide.
#[track_caller]
fn whole_item(aide: &Agent, title: &str) {
    let text = aide.wait_for_message(title);
    for part in ["Both ways work.", "the first way", "the second way"] {
        assert!(text.contains(part), "no `{part}` in {text}");
    }
}

#[track_caller]
fn the_answers_go_to_the_asker(
    world: &World,
    worker: &Agent,
    aides: [&Agent; 2],
    [first, second, third]: [&str; 3],
) {
    let of_the_aides = aides.map(|aide| aide.messages().len());
    let _ = world.user(&["answer", first, "1"]).ok();
    let _ = worker.wait_for_message("the first way");
    let _ = world.user(&["answer", second, "2"]).ok();
    let _ = worker.wait_for_message("the second way");
    let answers = count(worker, "the first way");
    let _ = world.user(&["answer", third, "1"]).ok();
    wait_for("answer to the last question", || {
        (count(worker, "the first way") > answers).then_some(())
    });
    never_within(A_MOMENT, "an answer for an aide", || {
        let now = aides.map(|aide| aide.messages().len());
        (now != of_the_aides).then_some(())
    });
}

// VERIFIES questions:helper-takes-a-question
#[test]
fn an_aide_takes_a_question() {
    let world = World::new();
    let (worker, aide, of_the_general, [first, second, third]) = aides_take_the_questions(&world);
    the_answers_go_to_the_asker(
        &world,
        &worker,
        [&aide, &of_the_general],
        [&first, &second, &third],
    );
}

#[track_caller]
fn aides_take_the_questions(world: &World) -> (Agent, Agent, Agent, [String; 3]) {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let aide = world.open_under(&captain, "aide-captain-shop-login", "aide", &shop.dir);
    let of_the_general = world.open_under(&general, "aide-news", "aide", &shop.dir);
    let first = worker.ask("Which way to the shop?");
    let words = ["assign", &first, "aide-captain-shop-login"];
    // The user and each soldier give it, and only to an aide.
    for other in ["worker-shop", "lieutenant-shop", "captain-shop", "general"] {
        let _ = world.user(&["assign", &first, other]).refused();
    }
    let _ = captain
        .run(&["assign", &first, "lieutenant-shop"])
        .refused();
    never_within(A_MOMENT, "a question after a refusal", || {
        let mut aides = [&aide, &of_the_general].into_iter();
        aides
            .find(|aide| count(aide, "Which way to the shop?") > 0)
            .map(Agent::messages)
    });
    let _ = world.user(&words).ok();
    whole_item(&aide, "Which way to the shop?");
    let second = worker.ask("Which way to the sea?");
    let words = ["assign", &second, "aide-captain-shop-login"];
    let _ = worker.run(&words).ok();
    whole_item(&aide, "Which way to the sea?");
    // The aide can stand under another superior, and an aide can give it too.
    let third = worker.ask("Which way to the hill?");
    let _ = captain.run(&["assign", &third, "aide-news"]).ok();
    whole_item(&of_the_general, "Which way to the hill?");
    let words = ["assign", &third, "aide-captain-shop-login"];
    let _ = of_the_general.run(&words).ok();
    whole_item(&aide, "Which way to the hill?");

    // A second aide gets it beside the first one, also when it does not run.
    let other = world.open_under(&captain, "aide-captain-shop-cart", "aide", &shop.dir);
    let words = ["assign", &first, "aide-captain-shop-cart"];
    let _ = captain.run(&words).ok();
    whole_item(&other, "Which way to the shop?");
    other.kill();
    world.wait_for_soldier("aide-captain-shop-cart", "state", "ended");
    let words = ["assign", &second, "aide-captain-shop-cart"];
    let output = captain.run(&words).says("aide-captain-shop-cart");
    let text = output.text().to_lowercase();
    assert!(
        text.contains("not run") || text.contains("ended"),
        "{output}"
    );
    (worker, aide, of_the_general, [first, second, third])
}

// VERIFIES questions:helper-takes-a-question
#[test]
#[ignore = "An aide can take over a question: needs `agents-army resume`"]
fn helper_takes_a_question() {
    let world = World::new();
    let (worker, aide, of_the_general, [first, second, third]) = aides_take_the_questions(&world);
    let _ = world.user(&["resume", "aide-captain-shop-cart"]).ok();
    let other = world.agent("aide-captain-shop-cart");
    whole_item(&other, "Which way to the sea?");

    the_answers_go_to_the_asker(
        &world,
        &worker,
        [&aide, &of_the_general],
        [&first, &second, &third],
    );
}

// VERIFIES questions:menus-only-where-the-user-works
#[test]
fn menus_only_where_the_user_works() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let of_the_captain = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    for agent in [&captain, &lieutenant, &of_the_captain, &worker] {
        agent.start_turn("Choose a color.");
        let reason = agent.open_menu();
        let reason = reason.expect("the reason of the refusal");
        assert!(reason.contains("agents-army ask"), "{reason}");
        assert_eq!(agent.doing(), Doing::Working);
        agent.end_turn();
    }

    let aide = world.open("aide-news", "aide", &shop.dir);
    let colonel = world.open("colonel-move", "colonel", &shop.dir);
    let of_the_user = world.open("captain-blog", "captain", &blog.dir);
    let direct = world.open("worker-blog", "worker", &blog.dir);
    for agent in [&general, &aide, &colonel, &of_the_user, &direct] {
        assert_eq!(agent.open_menu(), None, "{:?}", agent.soldier());
        assert_eq!(agent.doing(), Doing::WaitingForTheUser);
        let name = agent.soldier().unwrap();
        let item = world.wait_for_item("stuck", Some(name));
        assert_eq!(item["title"], format!("menu: {name}"));
    }
}

/// What the program adds to a turn that the user starts.
#[track_caller]
fn new_lines(agent: &Agent) -> Vec<String> {
    let before = agent.messages().len();
    agent.start_turn("How does it go?");
    agent.end_turn();
    agent.messages().split_off(before)
}

// VERIFIES questions:reminder-is-short
#[test]
fn reminder_is_short() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let folder = shop.dir.display().to_string();
    let words = [
        "open", "worker", &folder, "--new", "--name", "second", "--brief", "-",
    ];
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let second = world.agent("second");
    let aide = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let free = world.open("free", "worker", &shop.dir);
    assert_eq!(new_lines(&general), Vec::<String>::new());

    let mut questions = ["Which heron?", "Which robin?", "Which swan?", "Which wren?"].into_iter();
    let asked = [&captain, &worker, &worker, &second].map(|agent| {
        let question = questions.next().unwrap();
        agent.ask(question)
    });
    let reminds = |agent: &Agent, count: &str| {
        let new = new_lines(agent);
        assert_eq!(new.len(), 1, "{new:#?}");
        let line = new[0].trim();
        assert_eq!(line.lines().count(), 1, "{line}");
        assert!(line.contains("agents-army inbox"), "{line}");
        let mut words = line.split(|letter: char| !letter.is_alphanumeric());
        assert!(words.any(|word| word == count), "no {count} in {line}");
        for bird in ["heron", "robin", "swan", "wren", "owl"] {
            assert!(!line.contains(bird), "{line}");
        }
    };
    reminds(&general, "4");
    // The user does not work with this one.
    assert_eq!(new_lines(&worker), Vec::<String>::new());

    // Items wait, and none of them for these two.
    for agent in [&aide, &free] {
        assert_eq!(new_lines(agent), Vec::<String>::new());
    }
    let _ = free.ask("Which owl?");
    reminds(&general, "5");
    reminds(&captain, "4");
    reminds(&free, "1");
    for id in &asked[2..] {
        let _ = world.user(&["assign", id, "aide-captain-shop-one"]).ok();
    }
    for question in ["Which swan?", "Which wren?"] {
        let _ = aide.wait_for_message(question);
    }
    let _ = aide.wait_until_idle();
    reminds(&aide, "2");
}
