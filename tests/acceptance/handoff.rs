//! The rules of `_docs/specs/SPEC-handoff.md`.

use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::dashboard::holds_a_time;
use crate::support::{Agent, AgentProfile, Output, World, wait_for};

/// Each part of the story of a handoff for a restart of the host.
const PARTS: [(&str, &str); 8] = [
    ("## Goal", "The screen shows the shop."),
    ("## Done", "The new driver is on the disk."),
    (
        "## Why it waits",
        "Only a start of the host loads the driver.",
    ),
    ("## Findings", "The old driver breaks at the word heron."),
    ("## Next steps", "1. Open the shop."),
    ("## Check", "The shop shows its door."),
    ("## If the check fails", "Take the old driver back."),
    ("## Words of the user", "None"),
];
const ONLY_FOR_A_REBOOT: [&str; 3] = ["## Why it waits", "## Check", "## If the check fails"];

/// A story, with another text for some parts. No text leaves the part out.
pub fn story(purpose: &str, changes: &[(&str, Option<&str>)]) -> String {
    let parts = PARTS
        .iter()
        .filter(|(heading, _)| purpose == "reboot" || !ONLY_FOR_A_REBOOT.contains(heading));
    parts
        .filter_map(|(heading, text)| {
            let change = changes.iter().find(|(changed, _)| changed == heading);
            let text = change.map_or(Some(*text), |(_, text)| *text)?;
            Some(format!("{heading}\n\n{text}\n\n"))
        })
        .collect()
}

#[track_caller]
fn handoffs(agent: &Agent) -> Vec<Value> {
    let list = agent.run(&["handoff", "list", "--json"]).ok().json();
    list["handoffs"].as_array().unwrap().clone()
}

/// Start a handoff, and give its id.
#[track_caller]
pub fn new(agent: &Agent, purpose: &str) -> String {
    let before = handoffs(agent);
    let _ = agent.run(&["handoff", "new", "--for", purpose]).ok();
    let mut after = handoffs(agent);
    after.retain(|handoff| !before.iter().any(|old| old["id"] == handoff["id"]));
    assert_eq!(after.len(), 1, "{after:#?}");
    assert_eq!(after[0]["for"], purpose);
    after[0]["id"].as_str().unwrap().to_owned()
}

#[track_caller]
pub fn write_story(agent: &Agent, id: &str, text: &str) -> Output {
    agent.run_with_stdin(&["handoff", "story", "--id", id, "-"], text)
}

#[track_caller]
pub fn check(agent: &Agent, id: &str) -> Output {
    agent.run(&["handoff", "check", id])
}

/// Start a handoff that passes its check, and give its id.
#[track_caller]
pub fn ready(agent: &Agent, purpose: &str) -> String {
    let id = new(agent, purpose);
    let _ = write_story(agent, &id, &story(purpose, &[])).ok();
    let _ = check(agent, &id).ok();
    id
}

/// Read a file of a handoff.
#[track_caller]
fn read(agent: &Agent, id: &str, file: &str) -> Output {
    agent.run(&["handoff", "show", id, "--file", file])
}

/// Start the next generation of a session from a handoff that passes its check.
/// The turn runs already.
#[track_caller]
pub fn refresh(world: &World, name: &str, old: &Agent) -> Agent {
    let _ = old.run(&["refresh"]).ok();
    old.end_turn();
    let next = wait_for("next generation", || {
        let agent = world.agent(name);
        (agent.pid() != old.pid()).then_some(agent)
    });
    world.wait_for_session(name, "state", "idle");
    next
}

// VERIFIES handoff:story-is-complete
#[test]
fn story_is_complete() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);

    for purpose in ["reboot", "refresh"] {
        let id = new(&worker, purpose);
        let needed = PARTS
            .map(|(heading, _)| heading)
            .into_iter()
            .filter(|heading| purpose == "reboot" || !ONLY_FOR_A_REBOOT.contains(heading));
        let needed: Vec<&str> = needed.collect();
        for heading in &needed {
            // The part is not there, or it says nothing.
            for text in [None, Some("")] {
                let _ = write_story(&worker, &id, &story(purpose, &[(*heading, text)])).ok();
                let output = check(&worker, &id).refused();
                for known in &needed {
                    let named = output.text().lines().any(|line| {
                        line.find(known).is_some_and(|start| {
                            !line[start + known.len()..].starts_with(char::is_alphanumeric)
                        })
                    });
                    assert_eq!(named, known == heading, "`{known}` in {output}");
                }
            }
        }

        // The headings stand in the order of the contract.
        let (first, rest) = story(purpose, &[])
            .split_once("## Done")
            .map(|(first, rest)| (first.to_owned(), format!("## Done{rest}")))
            .unwrap();
        let _ = write_story(&worker, &id, &format!("{rest}{first}")).ok();
        let _ = check(&worker, &id).refused();
        let _ = write_story(&worker, &id, &story(purpose, &[])).ok();
        let _ = check(&worker, &id).ok();
    }
}

// VERIFIES handoff:handoff-is-used-by-command
#[test]
fn handoff_is_used_by_command() {
    let world = World::new();
    world.install_cage(&["--no-network"]);
    world.configure("[sandbox]\ndefault = \"cage\"\n");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let log = format!("{}/build.log", worker.env("AGENTS_ARMY_SCRATCH").unwrap());
    fs::write(&log, "The heron stops the build.\n").unwrap();

    worker.start_turn("Go on in a fresh context.");
    let id = new(&worker, "refresh");
    let _ = write_story(&worker, &id, &story("refresh", &[])).ok();
    let words = ["handoff", "add", &log, "--shows", "Why the build stops."];
    let _ = worker.run(&words).ok();
    let _ = worker.run(&["handoff", "log", "The first line."]).ok();
    let _ = check(&worker, &id).ok();
    let next = refresh(&world, "worker-shop", &worker);

    // The sandbox closes every folder of the state but the scratch folder.
    let folder = world.state_dir().display().to_string();
    let state = next.run_program(&["ls", &folder]);
    assert!(
        !state.stdout.lines().any(|name| name != "scratch"),
        "{state}"
    );
    let _ = read(&next, &id, "build.log")
        .ok()
        .says("The heron stops the build.");
    let _ = next
        .run(&["handoff", "show", &id])
        .ok()
        .says("The old driver breaks at the word heron.");
    let _ = read(&next, &id, "log.md").ok().says("The first line.");
}

// VERIFIES handoff:each-handoff-has-an-id
#[test]
fn each_handoff_has_an_id() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);

    // A command with no id takes the only open one.
    let first = new(&worker, "reboot");
    let of_the_first = story("reboot", &[("## Goal", Some("The first goal."))]);
    let _ = worker
        .run_with_stdin(&["handoff", "story", "-"], &of_the_first)
        .ok();
    let _ = worker.run(&["handoff", "check"]).ok();

    let second = new(&worker, "refresh");
    assert_ne!(first, second);
    for words in [
        &["handoff", "check"][..],
        &["handoff", "show"],
        &["handoff", "log", "A line."],
        &["handoff", "story", "-"],
    ] {
        let _ = worker
            .run_with_stdin(words, &of_the_first)
            .refused()
            .says(&first)
            .says(&second);
    }
    let of_the_second = story("refresh", &[("## Goal", Some("The second goal."))]);
    let _ = write_story(&worker, &second, &of_the_second).ok();
    let third = new(&worker, "reboot");
    let of_the_third = story("reboot", &[("## Goal", Some("The third goal."))]);
    let _ = write_story(&worker, &third, &of_the_third).ok();
    for (id, goal) in [
        (&first, "The first goal."),
        (&second, "The second goal."),
        (&third, "The third goal."),
    ] {
        let _ = check(&worker, id).ok();
        let text = worker.run(&["handoff", "show", id]).ok().says(goal);
        assert_eq!(text.stdout.matches(" goal.").count(), 1, "{text}");
    }

    // A second one for a refresh does not stand beside the first one.
    let _ = worker.run(&["handoff", "new"]);
    let mut open = handoffs(&worker);
    open.retain(|handoff| handoff["for"] == "refresh" && handoff["state"] != "closed");
    assert_eq!(open.len(), 1, "{open:#?}");
}

// VERIFIES handoff:evidence-is-copied
#[test]
fn evidence_is_copied() {
    let mut world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let id = new(&worker, "reboot");
    let log = world.path("~/tmp/build.log");
    world.write("~/tmp/build.log", "The heron stops the build.\n");
    let findings = format!("The build stops, see `{}`.", log.display());
    let with_the_log = story("reboot", &[("## Findings", Some(&findings))]);
    let _ = write_story(&worker, &id, &with_the_log).ok();
    let _ = check(&worker, &id).refused().says("build.log");

    let file = log.display().to_string();
    let _ = worker.run(&["handoff", "add", &file]).ends_with(2);
    let _ = check(&worker, &id).refused().says("build.log");
    let words = ["handoff", "add", &file, "--shows", "Why the build stops."];
    let _ = worker.run(&words).ok();
    let _ = check(&worker, &id).ok();

    // A file in a commit needs no copy, and a file beside it does.
    shop.commit("src/cart.rs", "fn main() {}\n");
    let new_file = shop.dir.join("src/form.rs");
    fs::write(&new_file, "fn form() {}\n").unwrap();
    let with = |name: &str| {
        let text = format!("{findings} The code is in `{name}`.");
        let text = story("reboot", &[("## Findings", Some(&text))]);
        let _ = write_story(&worker, &id, &text).ok();
        check(&worker, &id)
    };
    let _ = with("src/form.rs").refused().says("src/form.rs");
    let _ = with("src/cart.rs").ok();

    fs::remove_file(&log).unwrap();
    world.restart_the_host();
    let _ = world.user(&["recover"]).ok();
    let next = world.agent("worker-shop");
    let _ = read(&next, &id, "build.log")
        .ok()
        .says("The heron stops the build.");
    let list = read(&next, &id, "files.md").ok();
    let lines: Vec<&str> = list.stdout.lines().collect();
    let of_the_log = lines.iter().filter(|line| line.contains("build.log"));
    let of_the_log: Vec<_> = of_the_log.collect();
    assert_eq!(of_the_log.len(), 1, "{list}");
    assert!(of_the_log[0].contains("Why the build stops."), "{list}");
}

// VERIFIES handoff:state-is-recorded
#[test]
fn state_is_recorded() {
    let world = World::new();
    world.install_command("push");
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let cart = shop.worktree("cart");
    shop.commit_in(&login, "login.rs", "fn login() {}\n");
    shop.commit_in(&cart, "cart.rs", "fn cart() {}\n");
    fs::write(cart.join("coins.txt"), "five\n").unwrap();
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-login", "worker", &login);
    let words = [
        "task",
        "add",
        "add-door",
        "--summary",
        "A door.",
        "--order",
        "Build it.",
        "--done-when",
        "It opens.",
    ];
    let _ = captain.run(&words).ok();
    let question = captain.ask("Which way?");
    captain.send_script("push-the-login", &["push"]);
    captain.start_turn("The word is swan.");
    captain.end_turn();

    let id = new(&captain, "refresh");
    let done = "The worktree of the login holds the form.";
    let _ = write_story(&captain, &id, &story("refresh", &[("## Done", Some(done))])).ok();
    let _ = check(&captain, &id).ok();
    let state = read(&captain, &id, "state.json").ok();
    assert!(state.json().is_object());
    let commit = |dir| shop.git_in(dir, &["rev-parse", "--short=7", "HEAD"]);
    let folders = [&login, &cart].map(|dir| dir.display().to_string());
    for part in [
        "add-door",
        &format!("\"{question}\""),
        "push-the-login",
        "worker-login",
        &folders[0],
        &folders[1],
        "\"login\"",
        "\"cart\"",
        &commit(&login),
        &commit(&cart),
        "coins.txt",
    ] {
        assert!(state.stdout.contains(part), "no `{part}` in {state}");
    }
    let copy = read(&captain, &id, "conversation").ok();
    let _ = copy.says("The word is swan.");
}

/// A session with another agent goes on from a handoff after one turn. This is
/// the first message of its next generation.
#[track_caller]
fn first_message_after(world: &World, name: &str, dir: &Path, asked: &str, said: &str) -> String {
    let dir = dir.display().to_string();
    let words = [
        "open", "captain", &dir, "--new", "--name", name, "--agent", "robin", "--tab",
    ];
    let _ = world.user(&words).ok();
    let session = world.agent(name);
    world.wait_for_session(name, "state", "idle");
    session.start_turn(asked);
    session.says_to_the_user(said);
    let id = new(&session, "refresh");
    let _ = write_story(&session, &id, &story("refresh", &[])).ok();
    let _ = check(&session, &id).ok();
    refresh(world, name, &session).first_message()
}

/// A text of 5000 bytes, with a word at its start and one at its end.
fn long(start: &str, end: &str) -> String {
    format!("{start}{}{end}", "-".repeat(5000 - start.len() - end.len()))
}

// VERIFIES handoff:first-read-is-short
#[test]
fn first_read_is_short() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    world.write("~/tmp/build.log", "Line one of many.\n");
    let blog = world.project("blog");
    let other = world.open("captain-blog", "captain", &blog.dir);
    captain.start_turn("An older wish.");
    captain.says_to_the_user("An older reply.");
    captain.end_turn();
    captain.start_turn("Go on in a fresh context.");
    captain.says_to_the_user("The form is ready.");
    // A text of another session is no text of the user.
    let words = ["message", "captain-shop", "info: the blog is done"];
    let _ = other.run(&words).ok();
    let _ = captain.wait_for_message("the blog is done");
    captain.says_in_parts(&["The button ", "is next."]);
    let id = new(&captain, "refresh");
    let _ = write_story(&captain, &id, &story("refresh", &[])).ok();
    let log = world.path("~/tmp/build.log").display().to_string();
    let words = ["handoff", "add", &log, "--shows", "Why the build stops."];
    let _ = captain.run(&words).ok();

    // 24 KiB is the limit, and a refused story changes nothing.
    let with_a_size = |bytes: usize| {
        let rest = bytes - story("refresh", &[("## Goal", Some(""))]).len();
        story("refresh", &[("## Goal", Some(&"g".repeat(rest)))])
    };
    let _ = write_story(&captain, &id, &with_a_size(24 * 1024 + 1)).refused();
    let _ = captain
        .run(&["handoff", "show", &id])
        .ok()
        .says("The screen shows the shop.");
    let _ = write_story(&captain, &id, &with_a_size(24 * 1024)).ok();
    let _ = write_story(&captain, &id, &story("refresh", &[])).ok();
    let _ = check(&captain, &id).ok();

    let commits = ["cart.rs", "form.rs"].map(|file| {
        shop.commit(file, "fn main() {}\n");
        shop.git(&["rev-parse", "--short=7", "HEAD"])
    });
    let next = refresh(&world, "captain-shop", &captain);
    let message = next.first_message();
    for (heading, text) in PARTS {
        if !ONLY_FOR_A_REBOOT.contains(&heading) {
            assert!(message.contains(heading), "no `{heading}` in {message}");
            assert!(message.contains(text), "no `{text}` in {message}");
        }
    }
    for (commit, file) in commits.iter().zip(["cart.rs", "form.rs"]) {
        let named = message.contains(commit) || message.contains(&format!("Change {file}"));
        assert!(named, "no commit of `{file}` in {message}");
    }
    // This commit was there before the handoff.
    assert!(!message.contains("Change README.md"), "{message}");
    // The other files are in a list, and their texts are not.
    assert!(message.contains("build.log"), "{message}");
    assert!(message.contains("Why the build stops."), "{message}");
    assert!(!message.contains("Line one of many."), "{message}");
    let _ = read(&next, &id, "build.log").ok().says("Line one of many.");

    // The last text of the user, and each text of the agent after it.
    for text in [
        "Go on in a fresh context.",
        "The form is ready.",
        "The button ",
        "is next.",
    ] {
        assert!(message.contains(text), "no `{text}` in {message}");
    }
    assert!(!message.contains("An older"), "{message}");

    // The last 4 KiB of each side.
    world.install_agent(&AgentProfile::new("robin"));
    let asked = long("the first wish", "the last wish");
    let said = long("the first reply", "the last reply");
    let message = first_message_after(&world, "captain-long", &shop.dir, &asked, &said);
    for text in [&asked, &said] {
        assert!(message.contains(&text[text.len() - 4000..]), "{message}");
        assert!(!message.contains(&text[text.len() - 4097..]), "{message}");
    }

    // The profile does not say who wrote an entry.
    world.install_agent(&AgentProfile::new("robin").without("conversation.author"));
    let message = first_message_after(&world, "captain-short", &shop.dir, "A wish.", "A reply.");
    let named = |line: &str| line.contains("exchange") && line.contains("missing");
    assert!(message.lines().any(named), "{message}");
}

// VERIFIES handoff:log-only-grows
#[test]
fn log_only_grows() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let id = new(&worker, "reboot");
    let log = || {
        let log = world
            .user(&["handoff", "show", &id, "--file", "log.md"])
            .ok();
        log.stdout.trim_end().to_owned()
    };

    let mut before = String::new();
    for (session, name, text) in [
        (&worker, "worker-shop", "The driver has a new number."),
        (&captain, "captain-shop", "The number is\nnot the cause."),
        (&general, "general", "The heron is the cause."),
    ] {
        let _ = session
            .run_with_stdin(&["handoff", "log", "--id", &id, "-"], text)
            .ok();
        let now = log();
        let new = now.strip_prefix(&before);
        let new = new.unwrap_or_else(|| panic!("{before}\nis not the start of\n{now}"));
        assert!(new.contains(name), "{new}");
        assert!(holds_a_time(new), "{new}");
        for line in text.lines() {
            assert!(new.contains(line), "{new}");
        }
        before = now;
    }
}

/// Whether an output names a line outside the path of the file.
fn names_the_line(output: &Output, path: &str, line: usize) -> bool {
    let text = output.text().replace(path, "");
    text.split(|letter: char| !letter.is_ascii_digit())
        .any(|number| number == line.to_string())
}

// VERIFIES handoff:secret-is-refused
#[test]
fn secret_is_refused() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let id = new(&worker, "refresh");
    let _ = write_story(&worker, &id, &story("refresh", &[])).ok();
    // The parts stand apart, so that this file holds no secret.
    let token = ["ghp", "_", "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo"].concat();
    let key = ["-----BEGIN OPENSSH ", "PRIVATE KEY-----"].concat();
    let password = ["pass", "word = \"", "x7Kq2ZtV9mWc", "\""].concat();

    for (name, secret) in [
        ("token.log", &token),
        ("key.log", &key),
        ("password.log", &password),
    ] {
        let place = format!("~/tmp/{name}");
        world.write(&place, &format!("{}{secret}\n", "One line.\n".repeat(11)));
        let path = world.path(&place).display().to_string();
        let words = ["handoff", "add", &path, "--shows", "The build."];
        let output = worker.run(&words).refused().never_says(&token);
        assert!(names_the_line(&output, &path, 12), "{output}");
        let _ = read(&worker, &id, name).failed();
        let list = worker.run(&["handoff", "show", &id, "--file", "files.md"]);
        assert!(!list.stdout.contains("The build."), "{list}");

        let text = story("refresh", &[("## Findings", Some(secret))]);
        let line = text.lines().position(|line| line == secret).unwrap() + 1;
        let output = write_story(&worker, &id, &text).refused();
        assert!(names_the_line(&output, "", line), "{output}");
        let _ = worker
            .run(&["handoff", "show", &id])
            .ok()
            .says("The old driver breaks at the word heron.")
            .never_says(secret);
    }

    // The copy of the conversation is not checked.
    worker.start_turn(&format!("The word is {token}"));
    worker.end_turn();
    let _ = check(&worker, &id).ok();
    let _ = read(&worker, &id, "conversation").ok().says(&token);
}

// VERIFIES handoff:handoff-closes-with-a-result
#[test]
fn handoff_closes_with_a_result() {
    let mut world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = world.open("captain-blog", "captain", &blog.dir);
    let ids: Vec<String> = (0..3).map(|_| new(&worker, "reboot")).collect();
    for id in &ids {
        let _ = write_story(&worker, id, &story("reboot", &[])).ok();
        let _ = check(&worker, id).ok();
    }
    let state = |agent: &Agent, id: &str| {
        let all = handoffs(agent);
        let found = all.iter().find(|handoff| handoff["id"] == id);
        found.map_or(Value::Null, |handoff| handoff["state"].clone())
    };
    let ready = |world: &World| {
        let items = world.pending();
        let of_the_worker = |item: &&Value| {
            item["kind"] == "reboot" && item["session"] == "worker-shop" && item["box"] == "inbox"
        };
        items.iter().filter(of_the_worker).count()
    };

    // The check fails after the first restart, so the work waits for another one.
    world.restart_the_host();
    wait_for("ready handoff", || (ready(&world) > 0).then_some(()));
    let _ = world.user(&["recover"]).ok();
    let worker = world.agent("worker-shop");
    worker.wait_until_idle();
    let words = [
        "handoff",
        "log",
        "--id",
        &ids[0],
        "The heron is still there.",
    ];
    let _ = worker.run(&words).ok();
    world.restart_the_host();
    wait_for("ready handoff", || (ready(&world) > 0).then_some(()));
    let _ = world.user(&["recover"]).ok();
    let worker = world.agent("worker-shop");
    worker.wait_until_idle();
    let _ = read(&worker, &ids[0], "log.md")
        .ok()
        .says("The heron is still there.");

    let captain = world.agent("captain-shop");
    let _ = world.user(&["resume", "captain-blog"]).ok();
    let stranger = world.agent("captain-blog");
    for (id, who) in ids.iter().zip([Some(&worker), Some(&captain), None]) {
        let words = ["handoff", "close", id, "--result", "The shop shows."];
        let before = state(&worker, id);
        let _ = worker.run(&words[..3]).ends_with(2);
        let _ = stranger.run(&words).refused();
        assert_eq!(state(&worker, id), before);
        let _ = who
            .map_or_else(|| world.user(&words), |agent| agent.run(&words))
            .ok();
        assert_ne!(state(&worker, id), before);
    }
    assert_eq!(ready(&world), 0);
    world.restart_the_host();
    assert_eq!(ready(&world), 0);
}
