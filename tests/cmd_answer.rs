//! The command `answer` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use support::{Agent, AgentProfile, Way, World, never_within};

const SOCKET: &str = "AGENTS_ARMY_SOCKET";
const A_MOMENT: Duration = Duration::from_millis(500);

/// Each text of the program that holds this one.
fn with(agent: &Agent, text: &str) -> Vec<String> {
    let all = agent.messages().into_iter();
    all.filter(|message| message.contains(text)).collect()
}

/// The session leaves the records, and its agent runs on.
fn drop_the_saved_session(world: &World, name: &str) {
    let folder = world.state_dir().join("sessions");
    let is_it = |record: &Path| {
        let text = fs::read_to_string(record.join("session.json")).unwrap();
        let session: Value = serde_json::from_str(&text).unwrap();
        session["name"] == name
    };
    let mut all = fs::read_dir(folder).unwrap().map(|one| one.unwrap().path());
    let record = all.find(|record| is_it(record)).unwrap();
    fs::remove_dir_all(record).unwrap();
}

fn box_of(world: &World, id: &str) -> Value {
    let all = world.pending();
    let item = all.iter().find(|item| item["id"] == id);
    item.map_or(Value::Null, |item| item["box"].clone())
}

// VERIFIES questions:answer-goes-to-the-asker
#[test]
fn the_answer_goes_whole_and_once_to_the_asker_alone() {
    let world = World::new();
    world.configure("[messages]\ninline = 100\n");
    let shop = world.project("shop");
    let captain = world.open("captain", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker", "worker", &shop.dir);
    let words = ["ask", "Which bird?", "--context", "Any.", "--open"];
    let output = worker.run(&words).ok();
    let id = output.stdout.trim().strip_prefix("id=").unwrap().to_owned();
    let text = format!("--a heron\n{}\nat the pond", "x".repeat(500));
    let _ = world.user(&["answer", &id, &text]).ok().says("`worker`");
    let expected = format!("[answer to {id} from the user]\nquestion: Which bird?\nanswer: {text}");
    assert_eq!(worker.wait_for_message("at the pond"), expected);
    never_within(A_MOMENT, "the answer again", || {
        let is_right = with(&worker, "at the pond").len() == 1;
        (!is_right || !with(&captain, "at the pond").is_empty()).then_some(())
    });
    assert_ne!(box_of(&world, &id), "inbox");
}

// VERIFIES questions:answer-goes-to-the-asker
#[test]
fn an_answer_waits_for_a_session_that_cannot_get_it_now() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").way(Way::Event));
    let shop = world.project("shop");
    let words = ["open", "captain", "--name", "one", "--agent", "robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_session("one", "state", "idle");
    let robin = world.agent("one");
    let id = robin.ask("Which way?");
    let _ = world.user(&["answer", &id, " 2 "]).ok().says("waits");
    world.service.crash();
    world.service.wait_until_ready();
    robin.start_turn("Go on.");
    let answer = robin.wait_for_message("answer: 2, the second way");
    assert!(
        answer.starts_with(&format!("[answer to {id} from the user]\n")),
        "{answer}"
    );
    robin.end_turn();
    robin.start_turn("Go on.");
    assert_eq!(with(&robin, "the second way").len(), 1);
}

// VERIFIES questions:only-the-user-answers
#[test]
fn no_agent_answers() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let _ = one.run(&["answer", &id, "1"]).refused();
    // Without its variable, the session is still no user.
    let words = [
        "env",
        "-u",
        "AGENTS_ARMY_SOCKET",
        "agents-army",
        "answer",
        &id,
        "1",
    ];
    let _ = one.run_program(&words).refused();
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let _ = by_hand.run(&["answer", &id, "1"]).refused();
    assert_eq!(box_of(&world, &id), "inbox");
    assert_eq!(with(&one, "[answer to"), [""; 0]);
    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = one.wait_for_message("answer: 1, the first way");
}

// VERIFIES chain:caller-is-session-or-user
#[test]
fn an_agent_that_outlives_its_session_does_not_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let lost = world.open("lost", "worker", &shop.dir);
    let id = one.ask("Which way?");
    drop_the_saved_session(&world, "lost");
    let _ = lost.run(&["answer", &id, "1"]).failed();
    let words = ["env", "-u", SOCKET, "agents-army", "answer", &id, "1"];
    let _ = lost.run_program(&words).refused();
    assert_eq!(box_of(&world, &id), "inbox");
    assert_eq!(with(&one, "[answer to"), [""; 0]);
    let _ = world.user(&["answer", &id, "1"]).ok();
}

// VERIFIES chain:caller-is-session-or-user
#[test]
fn an_agent_with_no_entry_does_not_answer() {
    let world = World::new();
    world.install_disabled_agent(&AgentProfile::new("robin"));
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let robin = world.agent_on(world.in_lark(&shop.dir, &["robin"]).main());
    let name = world.unknown_session(&shop.dir);
    let _ = robin.run(&["answer", &id, "1"]).refused();
    assert_eq!(box_of(&world, &id), "inbox");
    // It sends under its own name, and not as the user.
    let _ = robin.run(&["message", "one", "info: hello."]).ok();
    let message = one.wait_for_message("info: hello.");
    assert!(message.contains(&format!(" from {name}]")), "{message}");
}

// VERIFIES chain:caller-is-session-or-user
#[test]
fn an_agent_of_another_service_does_not_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let socket = format!(
        "{SOCKET}={}",
        world.path("~/other/sessions/far/sock").display()
    );
    let far = world.agent_on(world.in_lark(&shop.dir, &["env", &socket, "claude"]).main());
    let words = ["env", "-u", SOCKET, "agents-army", "answer", &id, "1"];
    let refusal = far.run_program(&words).failed();
    let _ = refusal.error_says("next: ").error_says("outside the agent");
    assert_eq!(box_of(&world, &id), "inbox");
}

// VERIFIES chain:caller-is-session-or-user
#[test]
fn an_agent_whose_variables_nobody_can_read_does_not_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    // The kernel closes the environment of a program that its user cannot read.
    let place = world.install_agent_at("claude", "~/closed/claude");
    let text = fs::read(&place).unwrap();
    fs::remove_file(&place).unwrap();
    fs::write(&place, text).unwrap();
    fs::set_permissions(&place, fs::Permissions::from_mode(0o111)).unwrap();
    let program = place.display().to_string();
    let closed = world.agent_on(world.in_lark(&shop.dir, &[&program]).main());
    let environment = fs::read(format!("/proc/{}/environ", closed.pid()));
    assert!(environment.is_err(), "the test can read the environment");
    let refusal = closed.run(&["answer", &id, "1"]).failed();
    let _ = refusal.error_says("next: ").error_says("outside the agent");
    assert_eq!(box_of(&world, &id), "inbox");
}

// VERIFIES questions:only-the-user-answers
#[test]
fn only_the_first_answer_counts() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    for wrong in ["3", "0", "the first way", "", "-1"] {
        let _ = world.user(&["answer", &id, wrong]).refused();
        assert_eq!(box_of(&world, &id), "inbox", "{wrong}");
    }
    let calls = ["1", "2"].map(|text| world.command(&["answer", &id, text]).start());
    let mut codes = calls.map(|call| call.wait().code);
    codes.sort_unstable();
    assert_eq!(codes, [0, 1]);
    let _ = one.wait_for_message("[answer to");
    never_within(A_MOMENT, "another answer", || {
        (with(&one, "[answer to").len() != 1).then_some(())
    });
    for wrong in ["d999", "1", "d", "../d1"] {
        let _ = world.user(&["answer", wrong, "1"]).refused();
    }
}

// VERIFIES questions:authorization-names-one-action
#[test]
fn an_authorization_takes_only_its_two_options() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let output = one.run(&["ask", "--authorize", "retire one"]).ok();
    let id = output.stdout.trim().strip_prefix("id=").unwrap().to_owned();
    for wrong in ["yes", "3", "do it"] {
        let output = world.user(&["answer", &id, wrong]).refused();
        let _ = output.says("`1, yes`").says("`2, no`");
    }
    let _ = world.user(&["answer", &id, "2"]).ok();
    let answer = one.wait_for_message("[answer to");
    assert!(answer.ends_with("\nanswer: 2, no"), "{answer}");
}
