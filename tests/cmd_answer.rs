//! The command `answer` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Duration;

use jiff::Timestamp;
use serde_json::Value;
use support::{Agent, AgentProfile, Output, Way, World, never_within, wait_for};

const SOCKET: &str = "AGENTS_ARMY_SOCKET";
const A_MOMENT: Duration = Duration::from_millis(500);

/// Each text of the program that holds this one.
fn with(agent: &Agent, text: &str) -> Vec<String> {
    let all = agent.messages().into_iter();
    all.filter(|message| message.contains(text)).collect()
}

/// The soldier leaves the records, and its agent runs on.
fn drop_the_saved_soldier(world: &World, name: &str) {
    let folder = world.state_dir().join("soldiers");
    let is_it = |record: &Path| {
        let text = fs::read_to_string(record.join("soldier.json")).unwrap();
        let soldier: Value = serde_json::from_str(&text).unwrap();
        soldier["name"] == name
    };
    let mut all = fs::read_dir(folder).unwrap().map(|one| one.unwrap().path());
    let record = all.find(|record| is_it(record)).unwrap();
    fs::remove_dir_all(record).unwrap();
}

/// The service was down, and each record with this time has an earlier one now. In a
/// test, everything else happens within one minute.
#[track_caller]
fn it_was_at(world: &World, folder: &str, at: &str, earlier: &str) {
    world.service.stop();
    let mut changed = 0;
    for file in fs::read_dir(world.state_dir().join(folder)).unwrap() {
        let file = file.unwrap().path();
        let text = fs::read_to_string(&file).unwrap();
        if text.contains(at) {
            fs::write(&file, text.replace(at, earlier)).unwrap();
            changed += 1;
        }
    }
    assert_ne!(changed, 0, "no record holds {at}");
    world.start_service();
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
    let captain = world.open("chief", "captain", &shop.dir);
    let worker = world.open_under(&captain, "hand", "worker", &shop.dir);
    let words = ["ask", "Which bird?", "--context", "Any.", "--open"];
    let output = worker.run(&words).ok();
    let id = output.stdout.trim().strip_prefix("id=").unwrap().to_owned();
    let text = format!("--a heron\n{}\nat the pond", "x".repeat(500));
    let _ = world.user(&["answer", &id, &text]).ok();
    let answer = format!("> --a heron\n> {}\n> at the pond", "x".repeat(500));
    let expected =
        format!("[answer to {id} from the user]\nquestion:\n> Which bird?\nanswer:\n{answer}");
    assert_eq!(worker.wait_for_message("at the pond"), expected);
    never_within(A_MOMENT, "the answer again", || {
        let is_right = with(&worker, "at the pond").len() == 1;
        (!is_right || !with(&captain, "at the pond").is_empty()).then_some(())
    });
    assert_ne!(box_of(&world, &id), "inbox");
}

// VERIFIES questions:answer-goes-to-the-asker
#[test]
fn an_answer_waits_for_a_soldier_that_cannot_get_it_now() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").way(Way::Event));
    let shop = world.project("shop");
    let words = ["open", "captain", "--name", "one", "--agent", "robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("one", "state", "idle");
    let robin = world.agent("one");
    let id = robin.ask("Which way?");
    let _ = world.user(&["answer", &id, " 2 "]).ok().says("waits");
    world.service.crash();
    world.service.wait_until_ready();
    robin.start_turn("Go on.");
    let answer = robin.wait_for_message("answer:\n> 2, the second way");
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
    // Without its variable, the soldier is still no user.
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
    let _ = one.wait_for_message("answer:\n> 1, the first way");
}

// VERIFIES questions:only-the-user-answers
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_refused_answer_needs_no_number_of_a_message() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let open = one.ask("Which door?");
    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = one.wait_for_message("answer:\n> 1, the first way");
    world.service.stop();
    let folder = world.state_dir().join("messages");
    fs::write(folder.join("last-number"), "x").unwrap();
    fs::create_dir(folder.join("77.json")).unwrap();
    world.start_service();
    let refused = |shown: Output, cause: &str| {
        let shown = shown.ends_with(1).error_says(cause);
        let _ = shown.never_says("last-number");
    };
    let again = world.user(&["answer", &id, "2"]);
    refused(again, "it has the answer `1, the first way` since ");
    refused(one.run(&["answer", &open, "1"]), "only the user answers");
    refused(
        world.user(&["answer", "d99", "1"]),
        "no question has the id",
    );
    refused(
        world.user(&["answer", &open, " "]),
        "the answer holds no text",
    );
    // This answer needs a number.
    let _ = world
        .user(&["answer", &open, "1"])
        .ends_with(1)
        .error_says("last-number");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn an_agent_that_outlives_its_soldier_does_not_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let lost = world.open("lost", "worker", &shop.dir);
    let id = one.ask("Which way?");
    drop_the_saved_soldier(&world, "lost");
    let _ = lost.run(&["answer", &id, "1"]).failed();
    let words = ["env", "-u", SOCKET, "agents-army", "answer", &id, "1"];
    let _ = lost.run_program(&words).refused();
    assert_eq!(box_of(&world, &id), "inbox");
    assert_eq!(with(&one, "[answer to"), [""; 0]);
    let _ = world.user(&["answer", &id, "1"]).ok();
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn an_agent_with_no_entry_does_not_answer() {
    let world = World::new();
    world.install_disabled_agent(&AgentProfile::new("robin"));
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let robin = world.agent_on(world.in_lark(&shop.dir, &["robin"]).main());
    let name = world.unknown_soldier(&shop.dir);
    let _ = robin.run(&["answer", &id, "1"]).refused();
    assert_eq!(box_of(&world, &id), "inbox");
    // It sends under its own name, and not as the user.
    let _ = robin.run(&["message", "one", "info: hello."]).ok();
    let message = one.wait_for_message("info: hello.");
    assert!(message.contains(&format!(" from {name}]")), "{message}");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn a_mistake_in_its_profile_makes_no_agent_the_user() {
    let world = World::new();
    let file = "~/.config/agents-army/agents/robin.toml";
    // The program has another name than the profile.
    world.install_agent_program("heron");
    let right = AgentProfile::new("robin").process(&["heron"]).toml();
    let own = "process = [\"heron\"]\n";
    assert_eq!(right.matches(own).count(), 1, "{right}");
    world.write(file, &right);
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let heron = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let name = world.unknown_soldier(&shop.dir);
    let changed = |new: &str| right.replace(own, new);
    let is_an_agent = |text: &str| {
        world.write(file, text);
        let _ = heron.run(&["answer", &id, "1"]).refused();
        assert_eq!(world.soldier(&name)["agent"], "robin", "{text}");
    };
    // The names are lost, so the last ones count.
    is_an_agent(&changed("process = 5\n"));
    is_an_agent(&changed("bird = [\"heron\"]\n"));
    is_an_agent(&changed("process = [\"heron\n"));
    is_an_agent("");
    // The names are there, so a new service knows them too.
    world.service.stop();
    world.write(file, &format!("{own}start = 5\nbird = \n"));
    world.start_service();
    let name = world.unknown_soldier(&shop.dir);
    let _ = heron.run(&["answer", &id, "1"]).refused();
    assert_eq!(world.soldier(&name)["agent"], "robin");
    assert_eq!(box_of(&world, &id), "inbox");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn a_profile_that_breaks_before_the_first_call_names_its_program() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    world.service.stop();
    let file = "~/.config/agents-army/agents/robin.toml";
    let robin = AgentProfile::new("robin").process(&["heron"]);
    world.install_agent_program("heron");
    world.write(file, &robin.toml());
    // The agent runs before the service, so none of its events reaches it.
    let heron = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    world.start_service();
    world.write(file, "process = 5\n");
    let _ = heron.run(&["answer", &id, "1"]).refused();
    assert_eq!(box_of(&world, &id), "inbox");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn a_profile_with_no_readable_process_has_the_shipped_one_or_its_name() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    // Both shipped profiles of Claude Code name this program.
    let programs = ["robin", "claude.exe"];
    for name in programs {
        world.install_agent_program(name);
    }
    world.service.stop();
    for name in ["robin", "claude", "claude-session"] {
        let file = format!("~/.config/agents-army/agents/{name}.toml");
        world.write(&file, "process = 5\n");
    }
    world.start_service();
    for name in programs {
        let agent = world.agent_on(world.in_lark(&shop.dir, &[name]).main());
        let _ = agent.run(&["answer", &id, "1"]).refused();
    }
    assert_eq!(box_of(&world, &id), "inbox");
    let _ = world.user(&["answer", &id, "1"]).ok();
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn an_agent_of_another_service_does_not_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let socket = format!(
        "{SOCKET}={}",
        world.path("~/other/soldiers/far/sock").display()
    );
    let far = world.agent_on(world.in_lark(&shop.dir, &["env", &socket, "claude"]).main());
    let words = ["env", "-u", SOCKET, "agents-army", "answer", &id, "1"];
    let _ = far.run_program(&words).refused();
    assert_eq!(box_of(&world, &id), "inbox");
}

// VERIFIES chain:caller-is-soldier-or-user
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

// VERIFIES questions:only-the-user-answers
#[test]
fn of_two_answers_that_wait_for_a_number_only_one_counts() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let id = one.ask("Which way?");
    let state = world.state_dir();
    wait_for("the history of the question", || {
        let branch = state.join("items/.git/refs/heads/items");
        branch.exists().then_some(())
    });
    // The look for the number waits at the gate, and both answers wait for the look.
    let git = fs::canonicalize(world.path("~").with_file_name("bin").join("git")).unwrap();
    let gate = world.path("~/gate");
    let made = std::process::Command::new("mkfifo").arg(&gate).status();
    assert!(made.unwrap().success());
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in *batch-check*) read -r word < '{}' ;; esac\nexec '{}' \"$@\"\n",
        gate.display(),
        git.display()
    );
    world.install_shell_program("git", &script);
    fs::remove_file(state.join("messages/last-number")).unwrap();
    let mut calls = ["1", "2"].map(|text| world.command(&["answer", &id, text]).start());
    never_within(A_MOMENT, "the end of an answer", || {
        (!calls.iter_mut().all(support::UserRun::runs)).then_some(())
    });
    fs::write(&gate, "go\n").unwrap();
    let mut codes = calls.map(|call| call.wait().code);
    codes.sort_unstable();
    assert_eq!(codes, [0, 1]);
    let _ = one.wait_for_message("[answer to");
    never_within(A_MOMENT, "another answer", || {
        (with(&one, "[answer to").len() != 1).then_some(())
    });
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
    assert!(answer.ends_with("\nanswer:\n> 2, no"), "{answer}");
}

// VERIFIES program:output-fits-its-reader
#[test]
fn an_answer_tells_its_facts() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let id = agent.ask("Which way? id=d9");
    let output = world.user(&["answer", &id, "1"]).ok();
    let facts = output.stdout.lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        (!key.contains(' ')).then_some((key, value))
    });
    let facts: Vec<(&str, &str)> = facts.collect();
    let keys: Vec<&str> = facts.iter().map(|(key, _)| *key).collect();
    assert_eq!(
        keys,
        ["id", "question", "answer", "answered_at"],
        "{output}"
    );
    assert_eq!(facts[0].1, id);
    assert_eq!(facts[1].1, "Which way? id=d9");
    assert!(facts[2].1.starts_with('1'), "{output}");
    let form = "2026-12-28T09:12:00Z";
    assert_eq!(facts[3].1.len(), form.len(), "{output}");

    // A text of several lines stays one fact, with its columns.
    let words = ["ask", "Which\tdoor?", "--context", "Any.", "--open"];
    let id = agent.run(&words).ok().stdout.trim().replace("id=", "");
    let output = world
        .user(&["answer", &id, "left\tdoor\nanswer=right"])
        .ok();
    for line in [
        "question=Which\\tdoor?",
        "answer=left\\tdoor\\nanswer=right",
    ] {
        let all = output.stdout.lines();
        assert_eq!(all.filter(|one| *one == line).count(), 1, "{output}");
    }

    // A person gets the same facts in a layout, with the local time.
    let id = agent.ask("Which door?");
    let terminal = world.in_terminal(&["agents-army", "answer", &id, "2"]);
    assert_eq!(terminal.wait_for_the_end(), 0);
    let shown = terminal.shows(&id).shows("`one`").shows("Which door?");
    assert!(!shown.screen().contains("id="), "{}", shown.screen());
}

// VERIFIES questions:only-the-user-answers
#[test]
fn an_answer_comes_from_stdin() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let answer = |id: &str, text: &str| world.command(&["answer", id, "-"]).stdin(text).run();
    for (text, end) in [("2", ""), ("2\n", ""), ("2\r\n", "")] {
        let id = one.ask("Which way?");
        let _ = answer(&id, text).ok();
        let shown = world.user(&["message", "show", &id]).ok().stdout;
        let expected = format!("\nanswer:\n> 2, the second way\n{end}");
        assert!(shown.ends_with(&expected), "{text:?}: {shown}");
    }
    // The option has no other form.
    let id = one.ask("Which way?");
    for wrong in ["", "\n", "3\n"] {
        let _ = answer(&id, wrong).refused();
    }
    assert_eq!(box_of(&world, &id), "inbox");

    let words = ["ask", "Which bird?", "--context", "Any.", "--open"];
    let id = one.run(&words).ok().stdout.trim().replace("id=", "");
    let _ = answer(&id, "a heron\nat the pond\n").ok();
    let text = one.wait_for_message("Which bird?");
    assert!(
        text.contains("\nanswer:\n> a heron\n> at the pond"),
        "{text}"
    );
}

// VERIFIES questions:answer-goes-to-the-asker
#[test]
fn an_answer_shows_by_the_id_of_its_question() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &shop.dir);
    let id = one.ask("Which way?");
    for reader in [
        one.run(&["message", "show", &id]),
        world.user(&["message", "show", &id]),
    ] {
        let reader = reader.ends_with(1).error_says("has no answer yet");
        assert_eq!(reader.stdout, "");
    }
    // An id has one form, and nothing else tells of the question.
    let number = &id[1..];
    let others = [
        "d999".to_owned(),
        format!("d0{number}"),
        format!("d+{number}"),
    ];
    let is_unknown = || {
        for other in &others {
            let shown = one.run(&["message", "show", other]).refused();
            let _ = shown
                .error_says(&format!("no message has the id `{other}`"))
                .never_says("answer");
            let answered = world.user(&["answer", other, "1"]).refused();
            let _ = answered.error_says(&format!("no question has the id `{other}`"));
        }
    };
    is_unknown();

    let _ = world.user(&["answer", &id, "1"]).ok();
    let _ = one.wait_for_message("the first way");
    is_unknown();
    for (shown, reader) in [
        (one.run(&["message", "show", &id]), ""),
        (world.user(&["message", "show", &id]), ", to one"),
        (two.run(&["message", "show", &id]), ", to one, not to you"),
    ] {
        let shown = shown.ok().stdout;
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(lines[0], format!("[answer to {id} from the user{reader}]"));
        assert!(lines[1].starts_with("Answered on 2"), "{shown}");
        assert!(lines[1].ends_with('.'), "{shown}");
        let rest = ["question:", "> Which way?", "answer:", "> 1, the first way"];
        assert_eq!(lines[2..], rest);
    }
}

// VERIFIES questions:answer-goes-to-the-asker
#[test]
fn a_shown_answer_has_the_time_of_the_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let id = one.ask("Which way?");
    let output = world.user(&["answer", &id, "1"]).ok().stdout;
    let mut lines = output.lines();
    let at = lines.find_map(|line| line.strip_prefix("answered_at="));
    let at = at.unwrap();
    let _ = one.wait_for_message("the first way");
    let shows = |time: &str| {
        let words = ["message", "show", &id];
        let shown = world.command(&words).env("TZ", "ZONE-24").run().ok();
        // This time zone is a day ahead.
        let time = time.parse::<Timestamp>().unwrap() + Duration::from_hours(24);
        let expected = time.strftime("Answered on %Y-%m-%d %H:%M.").to_string();
        assert_eq!(shown.stdout.lines().nth(1), Some(&*expected));
    };
    shows(at);
    it_was_at(&world, "messages", at, "2026-03-04T05:06:07Z");
    shows("2026-03-04T05:06:07Z");
}
