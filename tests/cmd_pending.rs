//! The command `pending` of the real binary, with the sessions that are stuck.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use serde_json::Value;
use support::{Agent, AgentProfile, Project, Wait, World, never_within, wait_for, wait_up_to};

/// The user opens a session with this agent, and it is idle.
fn open(world: &World, dir: &Path, name: &str, agent: &str) -> Agent {
    let words = ["open", "worker", "--new", "--name", name, "--agent", agent];
    let _ = world.user_in(dir, &words).ok();
    let agent = world.agent(name);
    let _ = agent.wait_until_idle();
    agent
}

fn wait_for_no_item(world: &World) {
    wait_for("end of each item", || {
        world.pending().is_empty().then_some(())
    });
}

// VERIFIES inbox:one-place-for-everything
#[test]
fn each_reader_gets_its_form() {
    let world = World::new();
    let shop = world.project("shop");
    assert_eq!(world.user(&["pending"]).ok().stdout, "");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &shop.dir);
    one.start_turn("Go on.");
    one.wait_for_the_user(Wait::Dialog);
    let first = world.wait_for_item("stuck", Some("one"));
    two.start_turn("Go on.");
    two.wait_for_the_user(Wait::Permission);
    let second = world.wait_for_item("stuck", Some("two"));
    assert_eq!(first["mark"], Value::Null);
    assert_eq!(first["box"], "inbox");
    let since = first["since"].as_str().unwrap();
    assert_eq!(since.len(), "2026-12-28T09:12:00Z".len(), "{since}");
    assert_ne!(first["id"], second["id"]);
    // The oldest item comes first, and a session sees its own ones.
    assert_eq!(world.pending(), [first.clone(), second.clone()]);
    let own = two.run(&["pending", "--json"]).ok().json();
    assert_eq!(own["items"], Value::from(vec![second]));

    // A person reads the time of the own time zone, which is a day ahead here.
    let list = world.command(&["pending"]).env("TZ", "ZONE-24").run().ok();
    let time = since.parse::<Timestamp>().unwrap() + Duration::from_hours(24);
    let time = time.strftime("%Y-%m-%d %H:%M").to_string();
    let line: Vec<&str> = list.stdout.lines().next().unwrap().split('\t').collect();
    let id = first["id"].as_str().unwrap();
    assert_eq!(line, [id, "stuck", "one", "dialog: one", "-", &time]);
}

// VERIFIES questions:reminder-is-short
#[test]
fn a_session_sees_the_items_that_its_reminder_counts() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("chief", "captain", &shop.dir);
    let worker = world.open_under(&captain, "hand", "worker", &shop.dir);
    let aide = world.open_under(&captain, "aide-chief-one", "aide", &shop.dir);
    let free = world.open("free", "worker", &shop.dir);
    let of_the_worker = worker.ask("Which way?");
    let of_the_free_one = free.ask("Which door?");
    let answered = captain.ask("Which color?");
    let _ = world.user(&["answer", &answered, "1"]).ok();
    let seen = |agent: &Agent| -> Vec<String> {
        let list = agent.run(&["pending", "--json"]).ok().json();
        let items = list["items"].as_array().unwrap().iter();
        items
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(seen(&captain), [&*of_the_worker]);
    assert_eq!(seen(&worker), [&*of_the_worker]);
    assert_eq!(seen(&free), [&*of_the_free_one]);
    assert_eq!(seen(&aide), [] as [&str; 0]);
    let _ = free
        .run(&["assign", &of_the_free_one, "aide-chief-one"])
        .ok();
    assert_eq!(seen(&aide), [&*of_the_free_one]);
    assert_eq!(world.pending().len(), 3);
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn a_wait_keeps_its_item_until_the_agent_goes_on() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    let first = world.wait_for_item("stuck", Some("one"));
    agent.wait_for_the_user(Wait::Permission);
    assert_eq!(world.pending(), std::slice::from_ref(&first));
    // The state holds the item, whatever happens to the service.
    world.service.crash();
    wait_for("same item after the crash", || {
        let output = world.user(&["pending", "--json"]);
        let items = (output.code == 0).then(|| output.json()["items"].clone())?;
        (items == Value::from(vec![first.clone()])).then_some(())
    });
    let _ = agent.run(&["event", "tool"]).ok();
    assert_eq!(world.pending(), [] as [Value; 0]);
    assert_eq!(world.session("one")["state"], "working");
    // The next wait is another item.
    agent.wait_for_the_user(Wait::Permission);
    let next = world.wait_for_item("stuck", Some("one"));
    assert_ne!(next["id"], first["id"]);
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn a_menu_of_a_tool_waits_with_any_text() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let long = "x".repeat(3 * 1024 * 1024);
    let tool = |name: &str| format!("{{\"tool_name\": \"{name}\", \"input\": \"{long}\"}}");
    let _ = agent
        .run_with_stdin(&["event", "tool"], &tool("write_file"))
        .ok();
    assert_eq!(world.session("one")["state"], "working");
    let _ = agent
        .run_with_stdin(&["event", "tool"], &tool("ask_user"))
        .ok();
    assert_eq!(world.pending()[0]["title"], "menu: one");
    // Fields of a wrong type tell no kind, and the event still counts.
    for text in ["{\"reason\": [1]}", "[]", "\"x\"", "no JSON", ""] {
        let _ = agent.run(&["event", "prompt"]).ok();
        let _ = agent.run_with_stdin(&["event", "needs_user"], text).ok();
        let items = world.pending();
        let is_it = |item: &Value| item["title"] == "unknown: one";
        assert!(items.iter().any(is_it), "{text}: {items:?}");
    }
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn the_end_of_the_agent_ends_its_item() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    // Another program of the session goes on after the agent.
    let _ = agent
        .run_program(&["sh", "-c", "sleep 60 >/dev/null 2>&1 &"])
        .ok();
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Menu);
    let _ = world.wait_for_item("stuck", Some("one"));
    agent.kill();
    wait_for_no_item(&world);
    assert_eq!(world.session("one")["state"], "ended");
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn an_agent_of_the_user_is_stuck_too() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let name = world.unknown_session(&shop.dir);
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    let item = world.wait_for_item("stuck", Some(&name));
    assert_eq!(item["title"], format!("permission: {name}"));
    assert_eq!(world.session(&name)["state"], "stuck");
    let _ = agent.run(&["event", "tool"]).ok();
    assert_eq!(world.pending(), [] as [Value; 0]);
    agent.wait_for_the_user(Wait::Permission);
    let _ = world.wait_for_item("stuck", Some(&name));
    agent.kill();
    wait_for_no_item(&world);
}

/// The user can leave a prompt, and no event tells it.
// VERIFIES agents:stuck-session-is-noticed
#[test]
fn an_agent_tells_that_it_waits_no_more() {
    let world = World::new();
    let profile = "~/.config/agents-army/agents/claude.toml";
    let status = "\n[status]\nargs = [\"agents\", \"--json\"]\nlist = \"all\"\n\
                  conversation = \"id\"\nstate = \"now.state\"\nwaiting = [\"waiting\"]\n\
                  live = { runs = true }\n";
    world.write(profile, &(world.read(profile) + status));
    // The question goes through the tool that starts the agent.
    let tool = "if [ \"$1\" = agents ]; then echo \"$*\" >> ~/asked; cat ~/states.json; \
                else exec claude \"$@\"; fi";
    world.install_shell_program("tool", tool);
    world.enable_agent("claude", &["tool"], "claude");
    let shop = world.project("shop");
    let agents: Vec<Agent> = ["one", "two", "three"]
        .iter()
        .map(|name| world.open(name, "worker", &shop.dir))
        .collect();
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.start_turn("Go on.");
    let tell = |states: [&str; 3]| {
        let own = [&agents[0], &agents[1], &by_hand].into_iter().zip(states);
        let own: Vec<Value> = own
            .map(|(agent, state)| {
                let now = serde_json::json!({ "state": state });
                serde_json::json!({ "id": agent.conversation(), "now": now, "runs": true })
            })
            .collect();
        world.write(
            "~/states.json",
            &serde_json::json!({ "all": own }).to_string(),
        );
    };
    // An early answer can tell the state from before the prompt.
    tell(["busy", "waiting", "waiting"]);
    for agent in agents.iter().chain([&by_hand]) {
        agent.start_turn("Go on.");
        agent.wait_for_the_user(Wait::Permission);
    }
    wait_for("each item", || (world.pending().len() == 4).then_some(()));
    never_within(Duration::from_secs(3), "end of an item", || {
        (world.pending().len() != 4).then_some(())
    });
    let left = |count: usize| {
        wait_up_to(Duration::from_secs(20), "end of an item", || {
            (world.pending().len() == count).then_some(())
        });
    };
    left(3);
    assert_eq!(world.session("one")["state"], "working");
    assert_eq!(world.session("two")["state"], "stuck");
    tell(["busy", "idle", "idle"]);
    left(1);
    // Without a clear answer, the item stays.
    assert_eq!(world.pending()[0]["session"], "three");
    let asked = world.read("~/asked");
    assert!(asked.lines().all(|line| line == "agents --json"), "{asked}");
}

// VERIFIES agents:missing-events-are-found
#[test]
fn an_event_ends_the_item_about_missing_ones() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    let agent = open(&world, &shop.dir, "one", "robin");
    // The name of one session is the start of the name of the other one.
    let _ = open(&world, &shop.dir, "one-more", "robin");
    agent.start_turn("Go on.");
    agent.end_turn();
    let item = world.wait_for_item("stuck", Some("one"));
    let title = "events: agents-army agent settings robin, and then agents-army restart one";
    assert_eq!(item["title"], title);
    // This item is no wait of the agent for the user.
    assert_eq!(world.session("one")["state"], "idle");
    // Nothing tells that the first turn of the other one is over.
    let time = Duration::from_secs(5);
    never_within(time, "second item", || {
        let items = world.pending();
        (items.len() != 1).then_some(items)
    });
    let _ = agent.run(&["event", "prompt"]).ok();
    assert_eq!(world.pending(), [] as [Value; 0]);
    assert_eq!(world.session("one")["state"], "working");
}

/// The id of the agent is the name of no profile.
// VERIFIES agents:missing-events-are-found
#[test]
fn an_agent_with_another_id_than_its_profile_is_silent_too() {
    let world = World::new();
    world.install_disabled_agent(&AgentProfile::new("robin").without_its_settings());
    world.enable_agent("mine", &["robin"], "robin");
    let shop = world.project("shop");
    let agent = open(&world, &shop.dir, "one", "mine");
    agent.start_turn("Go on.");
    agent.end_turn();
    let item = world.wait_for_item("stuck", Some("one"));
    let title = "events: agents-army agent settings mine, and then agents-army restart one";
    assert_eq!(item["title"], title);
}

// VERIFIES agents:missing-events-are-found
#[test]
fn the_end_of_a_silent_agent_ends_its_item() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    let agent = open(&world, &shop.dir, "one", "robin");
    agent.start_turn("Go on.");
    let _ = world.wait_for_item("stuck", Some("one"));
    agent.kill();
    wait_for_no_item(&world);
    assert_eq!(world.session("one")["state"], "ended");
}

// VERIFIES agents:missing-events-are-found
#[test]
fn the_end_of_another_program_ends_no_item() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    // It is older than the agent, and holds the variable of the same session.
    let socket = world.runtime_dir().join("sessions/one/sock");
    let mut other = std::process::Command::new("sleep")
        .arg("600")
        .env("AGENTS_ARMY_SOCKET", socket)
        .spawn()
        .unwrap();
    let agent = open(&world, &shop.dir, "one", "robin");
    agent.start_turn("Go on.");
    agent.end_turn();
    let _ = world.wait_for_item("stuck", Some("one"));
    other.kill().unwrap();
    other.wait().unwrap();
    never_within(Duration::from_millis(1500), "the end of the item", || {
        world.pending().is_empty().then_some(())
    });
    agent.kill();
    wait_for_no_item(&world);
}

/// What the history of the items tells about each version, from the first one on.
fn subjects(world: &World, project: &Project) -> Vec<String> {
    let items = world.state_dir().join("items");
    if !items.join(".git/refs/heads/items").exists() {
        return Vec::new();
    }
    let log = project.git_in(&items, &["log", "--reverse", "--format=%s"]);
    log.lines().map(str::to_owned).collect()
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_number_of_an_ended_item_never_comes_back() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let state = world.state_dir();
    let (folder, file) = (state.join("waits"), state.join("items/w1.md"));
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Menu);
    assert_eq!(world.wait_for_item("stuck", Some("one"))["id"], "w1");
    assert!(fs::read_to_string(&file).unwrap().starts_with("# w1: "));
    agent.kill();
    wait_for("the end of the file", || (!file.exists()).then_some(()));
    // Only the history tells the number now.
    wait_for("the versions in the history", || {
        let ends = |line: &String| line == "w1: the end of the item";
        subjects(&world, &shop)
            .last()
            .is_some_and(ends)
            .then_some(())
    });
    assert_eq!(
        fs::read_to_string(folder.join("last-number")).unwrap(),
        "1\n"
    );
    world.service.stop();
    fs::remove_file(folder.join("last-number")).unwrap();
    world.start_service();
    let agent = world.open("two", "worker", &shop.dir);
    let _ = agent.run(&["event", "a failure"]).ok();
    assert_eq!(world.wait_for_item("stuck", Some("two"))["id"], "w2");

    // An item that waits keeps its number, and a damaged record keeps its text.
    world.service.stop();
    fs::write(folder.join("last-number"), "no number").unwrap();
    world.start_service();
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Menu);
    let ids = wait_for("both items", || {
        let ids: Vec<Value> = world
            .pending()
            .iter()
            .map(|one| one["id"].clone())
            .collect();
        (ids.len() == 2).then_some(ids)
    });
    assert_eq!(ids, ["w2", "w3"]);
    let aside = fs::read_to_string(folder.join("last-number.damaged-1"));
    assert_eq!(aside.unwrap(), "no number");
    assert_eq!(
        fs::read_to_string(folder.join("last-number")).unwrap(),
        "3\n"
    );
}

/// The record is right, and it is lower than an item that still waits.
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_new_number_is_above_each_item_that_waits() {
    let world = World::new();
    let shop = world.project("shop");
    let (one, two) = (
        world.open("one", "worker", &shop.dir),
        world.open("two", "worker", &shop.dir),
    );
    let fails = |agent: &Agent, session: &str, id: &str| {
        let _ = agent.run(&["event", "a failure"]).ok();
        assert_eq!(world.wait_for_item("stuck", Some(session))["id"], id);
    };
    let state = world.state_dir();
    let lower = |number: u8| {
        world.service.stop();
        fs::write(state.join("waits/last-number"), "0\n").unwrap();
        fs::remove_file(state.join(format!("items/w{number}.md"))).unwrap();
        world.start_service();
    };
    // Only the list of the failures knows the first one now.
    fails(&one, "one", "w1");
    lower(1);
    two.start_turn("Go on.");
    two.wait_for_the_user(Wait::Menu);
    assert_eq!(world.wait_for_item("stuck", Some("two"))["id"], "w2");
    // And only the record of the session knows the second one.
    lower(2);
    let three = world.open("three", "worker", &shop.dir);
    fails(&three, "three", "w3");
}

// VERIFIES service:damaged-file-stops-only-itself
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn an_item_waits_for_a_lost_number() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    world.service.stop();
    let state = world.state_dir();
    let record = state.join("waits/last-number");
    let _ = fs::remove_file(&record);
    fs::create_dir_all(state.join("questions/7.json")).unwrap();
    world.start_service();
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Menu);
    wait_for("the prompt", || {
        (world.session("one")["state"] == "stuck").then_some(())
    });
    let of_the_letter = || {
        let shown = world.user(&["doctor", "service", "--json"]).json();
        let checks = shown["checks"].as_array().unwrap().clone();
        let own = |one: &Value| one["text"].as_str().unwrap().contains("the letter `w`");
        checks.into_iter().find(own)
    };
    assert_eq!(of_the_letter().unwrap()["result"], "failed");
    // Nobody can use an item with no id, and it stays over a restart.
    assert_eq!(world.pending(), Vec::<Value>::new());
    world.service.stop();
    world.start_service();
    assert_eq!(world.pending(), Vec::<Value>::new());
    // The user writes the number.
    fs::create_dir_all(state.join("waits")).unwrap();
    fs::write(&record, "8\n").unwrap();
    assert_eq!(of_the_letter(), None);
    assert_eq!(world.wait_for_item("stuck", Some("one"))["id"], "w9");
}

// VERIFIES agents:stuck-session-is-noticed
#[test]
fn an_agent_by_hand_leaves_no_file_of_an_item() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    agent.wait_until_idle();
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Menu);
    assert_eq!(world.wait_for_item("stuck", None)["id"], "w1");
    let file = world.state_dir().join("items/w1.md");
    assert!(file.is_file());
    agent.kill();
    wait_for("the end of the file", || (!file.exists()).then_some(()));
}

// VERIFIES agents:missing-events-are-found
#[test]
fn an_older_conversation_tells_nothing_about_a_new_session() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    world.long_turns_from_the_start("robin");
    // An earlier session had the same name, and its first turn is over.
    let scratch = world.state_dir().join("scratch/one");
    let old = format!(
        "{{\"role\": \"user\", \"text\": \"Your folder is `{}`.\"}}\n\
         {{\"role\": \"agent\", \"text\": \"Yes.\"}}\n\
         {{\"role\": \"user\", \"text\": \"Go on.\"}}\n",
        scratch.display()
    );
    let words = ["open", "worker", "--name", "one", "--agent", "robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert!(scratch.is_dir());
    let _ = wait_for("new conversation", || {
        fs::read_dir(world.path("~/.robin/sessions")).ok()?.next()
    });
    // Several files, so that one of them is found before the new conversation.
    let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);
    for number in 0..8 {
        let path = format!("~/.robin/sessions/old-{number}.jsonl.new");
        world.write(&path, &old);
        let path = world.path(&path);
        let file = File::options().append(true).open(&path).unwrap();
        file.set_modified(an_hour_ago).unwrap();
        fs::rename(&path, path.with_extension("")).unwrap();
    }
    never_within(Duration::from_secs(4), "item of a first turn", || {
        world.pending().first().cloned()
    });
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_failure_of_the_user_without_a_terminal_is_one_item() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let alone = |words: &[&str]| world.command(words).with_no_terminal().run();
    let _ = alone(&["focus", "two"]).refused();
    let first = world.wait_for_item("stuck", None);
    let title = first["title"].as_str().unwrap();
    assert!(
        title.starts_with("failure: agents-army focus two: "),
        "{title}"
    );
    assert!(title.contains("no session has the name `two`"), "{title}");
    assert!(first["id"].as_str().unwrap().starts_with('w'));
    assert_eq!(first["last"], first["since"]);
    let _ = alone(&["focus", "two"]).refused();
    let again = world.pending();
    assert_eq!(again.len(), 1, "{again:?}");
    assert_eq!(
        (&again[0]["id"], &again[0]["since"]),
        (&first["id"], &first["since"])
    );
    // Another command, another mistake, and a wrong use are other failures.
    let _ = alone(&["focus", "three"]).refused();
    let _ = alone(&["no-such-command"]).ends_with(2);
    let items = world.pending();
    assert_eq!(items.len(), 3, "{items:?}");
    // A crash of the service keeps each item.
    world.service.crash();
    world.service.wait_until_ready();
    assert_eq!(world.pending(), items);

    // An agent reads the error of its command, and a person the one in a terminal.
    let _ = agent.run(&["focus", "\u{1b}[31mfour"]).ends_with(2);
    let terminal = world.in_terminal(&["agents-army", "focus", "five"]);
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert_eq!(world.pending(), items);
    let log = world.read("~/.local/state/agents-army/log/service.log");
    let counts = |text: &str| log.lines().filter(|line| line.contains(text)).count();
    assert_eq!(counts("agents-army focus two"), 2, "{log}");
    let own = log.lines().find(|line| line.contains("four")).unwrap();
    let parts: Vec<&str> = own.split('\t').collect();
    assert_eq!(parts[2], "one", "{own}");
    assert!(!own.contains('\u{1b}'), "{own}");
    assert_eq!(counts("focus five"), 0, "{log}");
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_list_of_failures_stops_nothing() {
    let world = World::new();
    world.service.stop();
    let file = world.state_dir().join("failures.json");
    std::fs::write(&file, "[{").unwrap();
    world.start_service();
    let command = world.command(&["focus", "robin"]).with_no_terminal();
    let _ = command.run().refused();
    let items = world.pending();
    let title = items[0]["title"].as_str().unwrap();
    assert!(
        title.starts_with("failure: agents-army focus robin"),
        "{items:?}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[{");
}

/// The list cannot be kept, so each source of a failure waits for its repair.
// VERIFIES program:failure-without-a-screen-is-seen
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_list_of_failures_loses_none() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let file = world.state_dir().join("failures.json");
    let own = world.state_dir().join("scratch/one/failures.log");
    let titles = || -> Vec<String> {
        let items = world.pending().into_iter();
        items
            .map(|item| item["title"].as_str().unwrap().to_owned())
            .collect()
    };
    let _ = agent.run(&["event", "first"]).ok();
    world.service.stop();
    let whole = std::fs::read(&file).unwrap();
    let _ = agent.run(&["event", "tool"]).ok();
    std::fs::write(&own, "of the session\n").unwrap();
    std::fs::write(&file, "[{").unwrap();
    for _ in 0..2 {
        world.start_service();
        assert_eq!(titles(), [] as [&str; 0]);
        assert!(own.exists());
        world.service.stop();
    }
    world.start_service();
    let _ = agent.run(&["event", "second"]).ok();
    let alone = world.command(&["focus", "robin"]).with_no_terminal();
    let _ = alone.run().refused();
    assert_eq!(titles().len(), 2);
    world.service.stop();

    std::fs::write(&file, whole).unwrap();
    for _ in 0..2 {
        world.start_service();
        let shown = titles();
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert!(shown.iter().any(|title| title.contains("event first:")));
        assert!(shown.iter().any(|title| title.contains("focus robin:")));
        let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let all = kept["waiting"].as_array().unwrap();
        let of_the_session = all.iter().find(|one| one["count"] != 1).unwrap();
        // The first one, two that waited in a file, and one in a damaged list.
        assert_eq!(of_the_session["count"], 4, "{kept}");
        assert!(!own.exists());
        world.service.stop();
    }
}

/// The list holds the items, and not what the program knows of a session.
// VERIFIES sessions:list-shows-the-real-state
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_list_of_failures_hides_no_missing_event() {
    let world = World::new();
    let shop = world.project("shop");
    let [one, two] = ["one", "two"].map(|name| world.open(name, "worker", &shop.dir));
    let states = || ["one", "two"].map(|name| world.session(name)["state"].clone());
    let own = world.state_dir().join("scratch/two/failures.log");
    let log = world.state_dir().join("log/service.log");
    let list = world.state_dir().join("failures.json");
    one.start_turn("Go on.");
    two.start_turn("Go on.");
    world.service.stop();
    fs::write(&list, "[{").unwrap();
    let ends = |agent: &Agent| agent.run(&["event", "turn_ended"]).ok();
    let _ = ends(&one);
    // A sandbox can close the log to its session.
    let mode = |mode| fs::set_permissions(&log, fs::Permissions::from_mode(mode));
    mode(0o400).unwrap();
    let _ = ends(&two);
    mode(0o600).unwrap();
    let line = fs::read(&own).unwrap();
    world.start_service();
    assert_eq!(states(), ["unknown", "unknown"]);

    // Both lines stay, and after the next event they count no more.
    for agent in [&one, &two] {
        let _ = agent.run(&["event", "tool"]).ok();
    }
    assert_eq!(states(), ["working", "working"]);
    world.service.stop();
    world.start_service();
    assert_eq!(states(), ["working", "working"]);
    assert_eq!(fs::read(&own).unwrap(), line);
    assert_eq!(fs::read_to_string(&list).unwrap(), "[{");
}

/// An event fails with no service, and a later one arrives. Then `change` gets the list and
/// its content from before the failure, and the first failure counts no more.
#[track_caller]
fn a_failure_counts_once(is_damaged: bool, change: impl FnOnce(&Path, &[u8])) {
    let world = World::new();
    let shop = world.project("shop");
    let [one, two] = ["one", "two"].map(|name| world.open(name, "worker", &shop.dir));
    let states = || ["one", "two"].map(|name| world.session(name)["state"].clone());
    let list = world.state_dir().join("failures.json");
    let _ = one.run(&["event", "first"]).ok();
    one.start_turn("Go on.");
    two.start_turn("Go on.");
    world.service.stop();
    let whole = fs::read(&list).unwrap();
    if is_damaged {
        fs::write(&list, "[{").unwrap();
    }
    let _ = one.run(&["event", "turn_ended"]).ok();
    // This line tells no time, so the file tells it.
    let own = world.state_dir().join("scratch/two/failures.log");
    fs::write(&own, "of the session\n").unwrap();
    let before = SystemTime::now() - Duration::from_secs(60);
    let file = File::options().append(true).open(&own).unwrap();
    file.set_modified(before).unwrap();
    world.start_service();
    assert_eq!(states(), ["unknown", "unknown"]);
    for agent in [&one, &two] {
        let _ = agent.run(&["event", "tool"]).ok();
    }
    assert_eq!(states(), ["working", "working"]);

    // Times have whole seconds, so only a later one tells a second look from the first.
    let first = Timestamp::now().as_second();
    wait_for("the next second", || {
        (Timestamp::now().as_second() > first).then_some(())
    });
    world.service.stop();
    change(&list, &whole);
    world.start_service();
    assert_eq!(states(), ["working", "working"]);

    // A later failure counts.
    world.service.stop();
    let _ = one.run(&["event", "turn_ended"]).ok();
    world.start_service();
    assert_eq!(states(), ["unknown", "working"]);
}

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_failure_counts_once_with_the_same_list() {
    a_failure_counts_once(false, |_, _| {});
}

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_failure_counts_once_after_the_list_moves_away() {
    a_failure_counts_once(false, |list, _| {
        fs::rename(list, list.with_extension("moved")).unwrap();
    });
}

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_failure_counts_once_after_a_damaged_list_moves_away() {
    a_failure_counts_once(true, |list, _| {
        fs::rename(list, list.with_extension("moved")).unwrap();
    });
}

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_failure_counts_once_after_the_repair_of_the_list() {
    a_failure_counts_once(true, |list, whole| fs::write(list, whole).unwrap());
}

/// Each line stays in its place, so each start reads it again.
// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_failure_counts_once_while_the_list_is_damaged() {
    a_failure_counts_once(true, |_, _| {});
}

/// The line tells no time, and the time of its file did not come yet.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_file_of_a_later_time_gives_its_failure_the_present_one() {
    let world = World::new();
    let shop = world.project("shop");
    let _one = world.open("one", "worker", &shop.dir);
    world.service.stop();
    let own = world.state_dir().join("scratch/one/failures.log");
    fs::write(&own, "of the session\n").unwrap();
    let later = SystemTime::now() + Duration::from_hours(240);
    let file = File::options().append(true).open(&own).unwrap();
    file.set_modified(later).unwrap();
    let now = || format!("{:.0}", Timestamp::now());
    let start = now();
    world.start_service();
    let items = world.pending();
    let end = now();
    assert_eq!(items.len(), 1, "{items:?}");
    for field in ["since", "last"] {
        let time = items[0][field].as_str().unwrap();
        assert!(*start <= *time && *time <= *end, "{field}: {time}");
    }
}

/// The clock was ahead at an earlier failure, and it is right again.
// VERIFIES sessions:list-shows-the-real-state
#[test]
fn a_failure_counts_after_one_of_a_later_time() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let state = || world.session("one")["state"].clone();
    one.start_turn("Go on.");
    world.service.stop();
    let mut sessions = fs::read_dir(world.state_dir().join("sessions")).unwrap();
    let record = sessions.next().unwrap().unwrap().path();
    let record = record.join("session.json");
    let mut kept: Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    assert_eq!(kept["last_missed"], Value::Null);
    kept["last_missed"] = "2999-01-01T00:00:00Z".into();
    fs::write(&record, kept.to_string()).unwrap();
    let _ = one.run(&["event", "turn_ended"]).ok();
    world.start_service();
    assert_eq!(state(), "unknown");
    let _ = one.run(&["event", "tool"]).ok();
    assert_eq!(state(), "working");

    // With no list, the service reads the same line again.
    world.service.stop();
    fs::remove_file(world.state_dir().join("failures.json")).unwrap();
    world.start_service();
    assert_eq!(state(), "working");
}

/// The time of the login shell does not count for each question.
// VERIFIES agents:stuck-session-is-noticed
#[test]
fn a_slow_login_shell_does_not_keep_an_item() {
    let world = World::new();
    let profile = "~/.config/agents-army/agents/claude.toml";
    let status = "\n[status]\nargs = [\"agents\"]\nconversation = \"id\"\n\
                  state = \"state\"\nwaiting = [\"waiting\"]\n";
    world.write(profile, &(world.read(profile) + status));
    let tool = "if [ \"$1\" = agents ]; then cat ~/states.json; echo >> ~/asked; \
                else exec claude \"$@\"; fi";
    world.install_shell_program("tool", tool);
    world.enable_agent("claude", &["tool"], "claude");
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let tell = |state: &str| {
        let own = serde_json::json!([{ "id": agent.conversation(), "state": state }]);
        world.write("~/states.json", &own.to_string());
    };
    tell("waiting");
    world.write("~/asked", "");
    let login = "~/.bash_profile";
    world.write(login, &format!("sleep 16\n{}", world.read(login)));
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    let _ = world.wait_for_item("stuck", Some("one"));
    wait_up_to(Duration::from_secs(40), "first question", || {
        (!world.read("~/asked").is_empty()).then_some(())
    });
    // The user leaves the prompt just after an answer.
    tell("busy");
    wait_up_to(Duration::from_secs(20), "end of the item", || {
        world.pending().is_empty().then_some(())
    });
}

/// Another prompt can open while the agent answers, and the answer is about the first one.
// VERIFIES agents:stuck-session-is-noticed
#[test]
fn a_late_answer_does_not_end_the_next_prompt() {
    let world = World::new();
    let profile = "~/.config/agents-army/agents/claude.toml";
    let status = "\n[status]\nargs = [\"agents\"]\nconversation = \"id\"\n\
                  state = \"state\"\nwaiting = [\"waiting\"]\n";
    world.write(profile, &(world.read(profile) + status));
    // The answer is fixed at the question, and arrives when the gate opens.
    let tool = "if [ \"$1\" = agents ]; then own=$(cat ~/states.json); echo >> ~/asked; \
                while [ ! -e ~/gate ]; do sleep 0.05; done; echo \"$own\"; \
                else exec claude \"$@\"; fi";
    world.install_shell_program("tool", tool);
    world.enable_agent("claude", &["tool"], "claude");
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let tell = |state: &str| {
        let own = serde_json::json!([{ "id": agent.conversation(), "state": state }]);
        world.write("~/states.json", &own.to_string());
    };
    tell("busy");
    world.write("~/asked", "");
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    let item = world.wait_for_item("stuck", Some("one"));
    wait_up_to(Duration::from_secs(20), "the question", || {
        (!world.read("~/asked").is_empty()).then_some(())
    });
    tell("waiting");
    agent.wait_for_the_user(Wait::Permission);
    world.write("~/gate", "");
    never_within(Duration::from_secs(3), "end of the item", || {
        world.pending().is_empty().then_some(())
    });
    assert_eq!(world.pending(), [item]);
    // An answer about this prompt counts.
    tell("busy");
    wait_up_to(Duration::from_secs(20), "end of the item", || {
        world.pending().is_empty().then_some(())
    });
}

/// The environment of the login shell serves each question until one fails.
// VERIFIES agents:stuck-session-is-noticed
#[test]
fn the_login_shell_starts_again_only_after_a_failed_question() {
    let world = World::new();
    let profile = "~/.config/agents-army/agents/claude.toml";
    let status = "\n[status]\nargs = [\"agents\"]\nconversation = \"id\"\n\
                  state = \"state\"\nwaiting = [\"waiting\"]\n";
    world.write(profile, &(world.read(profile) + status));
    // Each question opens the file once, so it sees the word and the state of one moment.
    let tool = "if [ \"$1\" = agents ]; then { read -r word; own=$(cat); } < ~/now; \
                echo \"$WORD\" >> ~/asked; [ \"$WORD\" = \"$word\" ] || exit 1; echo \"$own\"; \
                else exec claude \"$@\"; fi";
    world.install_shell_program("tool", tool);
    world.enable_agent("claude", &["tool"], "claude");
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let tell = |word: &str, state: &str| {
        let own = serde_json::json!([{ "id": agent.conversation(), "state": state }]);
        world.write("~/next", &format!("{word}\n{own}\n"));
        fs::rename(world.path("~/next"), world.path("~/now")).unwrap();
    };
    let login = "~/.bash_profile";
    let whole = world.read(login);
    let log_in_with = |word: &str| {
        let own = format!("echo >> ~/logins\nexport WORD={word}\n");
        world.write(login, &(own + &whole));
    };
    let lines = |file: &str| world.read(file).lines().count();
    tell("one", "waiting");
    world.write("~/asked", "");
    world.write("~/logins", "");
    log_in_with("one");
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    wait_up_to(Duration::from_secs(40), "three questions", || {
        (lines("~/asked") >= 3).then_some(())
    });
    assert_eq!(lines("~/logins"), 1);

    // The user changes the files of the shell, and the old value works no more.
    log_in_with("two");
    tell("two", "busy");
    wait_up_to(Duration::from_secs(40), "end of the item", || {
        world.pending().is_empty().then_some(())
    });
    assert_eq!(lines("~/logins"), 2);
    let asked = world.read("~/asked");
    assert_eq!(asked.lines().last(), Some("two"), "{asked}");
}
