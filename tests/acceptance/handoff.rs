//! The rules of `_docs/specs/SPEC-handoff.md`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::dashboard::holds_a_time;
use crate::support::{Agent, AgentProfile, BRIEF, Output, World, never_within, wait_for};
use crate::times;

/// Each part of the story of a handoff for a restart of the host.
const PARTS: [(&str, &str); 10] = [
    ("## Goal", "The screen shows the shop."),
    ("## Done", "The new driver is on the disk."),
    (
        "## Why it waits",
        "Only a start of the host loads the driver.",
    ),
    ("## Findings", "The old driver breaks at the word heron."),
    ("## Orders that bind", "Paint the door red, by my brief."),
    ("## Running work", "None"),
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

/// The entry of `handoff list --json` with this id.
#[track_caller]
fn entry(agent: &Agent, id: &str) -> Value {
    let mut all = handoffs(agent).into_iter();
    let entry = all.find(|handoff| handoff["id"] == id);
    entry.unwrap_or_else(|| panic!("no handoff `{id}`"))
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
    assert_eq!(after[0]["state"], "draft");
    times::is_utc(&after[0]["at"]);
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
        let state = |expected: &str| assert_eq!(entry(&worker, &id)["state"], expected);
        state("draft");
        let _ = write_story(&worker, &id, &story(purpose, &[])).ok();
        state("draft");
        let _ = check(&worker, &id).ok();
        state("waiting");

        // A new story needs a new check. A file and a line of the log do not.
        let goal = ("## Goal", Some("The screen shows the cart."));
        let _ = write_story(&worker, &id, &story(purpose, &[goal])).ok();
        state("draft");
        let _ = check(&worker, &id).ok();
        state("waiting");
        world.write("~/tmp/build.log", "Line one.\n");
        let log = world.path("~/tmp/build.log").display().to_string();
        let words = ["handoff", "add", &log, "--id", &id, "--shows", "The build."];
        let _ = worker.run(&words).ok();
        state("waiting");
        let _ = worker.run(&["handoff", "log", "--id", &id, "A line."]).ok();
        state("waiting");
    }
}

// VERIFIES handoff:handoff-is-used-by-command
#[test]
fn handoff_is_used_by_command() {
    let world = World::new();
    world.install_cage(&["--no-network"]);
    world.configure("[agents]\ndefault = \"caged\"\n");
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
    assert_eq!(entry(&next, &id)["state"], "closed");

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
    // With no open handoff, the command takes the one of this generation.
    for words in [&["handoff", "show", &id][..], &["handoff", "show"]] {
        let _ = next
            .run(words)
            .ok()
            .says("The old driver breaks at the word heron.");
    }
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
    // One is of the generation that wrote it, and one of the next generation.
    assert_eq!(entry(&worker, &first)["generation"], 1);
    assert_eq!(entry(&worker, &second)["generation"], 2);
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
    let _ = worker
        .run(&["handoff", "new"])
        .refused()
        .error_says(&second);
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

/// One entry of `worktrees` in `state.json`.
struct Tree<'a> {
    dir: &'a Path,
    branch: Option<&'a str>,
    /// The one commit since the default branch.
    commit: Option<String>,
    /// The paths from `dir`, in the order of the alphabet.
    changes: &'a [&'a str],
}

impl Tree<'_> {
    #[track_caller]
    fn is_in(&self, state: &Value) {
        let dir = self.dir.display().to_string();
        let mut trees = state["worktrees"].as_array().unwrap().iter();
        let tree = trees.find(|tree| tree["dir"] == dir.as_str());
        let tree = tree.unwrap_or_else(|| panic!("no `{dir}` in {state}"));
        assert_eq!(tree.get("branch"), Some(&json!(self.branch)), "{tree}");
        let changes = tree["changes"].as_array().unwrap().iter();
        let mut changes: Vec<&str> = changes.map(|path| path.as_str().unwrap()).collect();
        changes.sort_unstable();
        assert_eq!(changes, self.changes, "{tree}");
        let commits: Vec<&String> = self.commit.iter().collect();
        assert_eq!(tree["commits"], json!(commits), "{tree}");
    }
}

/// These are all the worktrees in a state.
#[track_caller]
fn only(state: &Value, trees: &[&Tree]) {
    let count = state["worktrees"].as_array().unwrap().len();
    assert_eq!(count, trees.len(), "{state}");
    for tree in trees {
        tree.is_in(state);
    }
}

/// The state in a new handoff that passed its check.
#[track_caller]
fn state_of(agent: &Agent) -> Value {
    let id = new(agent, "refresh");
    let _ = write_story(agent, &id, &story("refresh", &[])).ok();
    let _ = check(agent, &id).ok();
    read(agent, &id, "state.json").ok().json()
}

/// A lieutenant has its folder and the worktrees of its task file, and a worker
/// has only its folder.
#[track_caller]
fn each_rank_has_its_worktrees(
    world: &World,
    captain: &Agent,
    worker: &Agent,
    [login, cart]: [&Tree; 2],
) {
    only(&state_of(worker), &[login]);
    let lead = world.open_under(captain, "lieutenant-shop", "lieutenant", login.dir);
    let dir = cart.dir.display().to_string();
    let words = [
        "track",
        "add",
        "cart",
        "--summary",
        "The cart.",
        "--dir",
        &dir,
    ];
    let _ = lead.run(&words).ok();
    only(&state_of(&lead), &[login, cart]);

    // This repository has no default branch, and its folder has no branch.
    let blog = world.project("blog");
    blog.git(&["remote", "remove", "origin"]);
    blog.git(&["branch", "-m", "main", "trunk"]);
    blog.git(&["switch", "--quiet", "--detach"]);
    let single = Tree {
        dir: &blog.dir,
        branch: None,
        commit: None,
        changes: &[],
    };
    let other = world.open("worker-blog", "worker", &blog.dir);
    only(&state_of(&other), &[&single]);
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
    shop.commit_in(&cart, "src/cart.rs", "fn cart() {}\n");
    fs::write(cart.join("src/cart.rs"), "fn cart() { todo!() }\n").unwrap();
    fs::write(cart.join("coins.txt"), "five\n").unwrap();
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &login);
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
    let state = read(&captain, &id, "state.json").ok().json();
    let script = ["script", "show", "push-the-login", "--json"];
    let script = captain.run(&script).ok().json();
    for (field, expected) in [
        ("version", json!(1)),
        ("tasks", json!([{ "id": "add-door", "status": "todo" }])),
        (
            "questions",
            json!([{ "id": question, "question": "Which way?" }]),
        ),
        (
            "scripts",
            json!([{ "id": script["id"], "slug": "push-the-login", "state": "waiting" }]),
        ),
        ("subordinates", json!(["worker-login"])),
        ("conversation", json!(captain.conversation())),
    ] {
        assert_eq!(state[field], expected, "`{field}` in {state}");
    }
    let login = Tree {
        dir: &login,
        branch: Some("login"),
        commit: Some(shop.git_in(&login, &["rev-parse", "HEAD"])),
        changes: &[],
    };
    let cart = Tree {
        dir: &cart,
        branch: Some("cart"),
        commit: Some(shop.git_in(&cart, &["rev-parse", "HEAD"])),
        changes: &["coins.txt", "src/cart.rs"],
    };
    let main = Tree {
        dir: &shop.dir,
        branch: Some("main"),
        commit: None,
        changes: &[],
    };
    only(&state, &[&main, &login, &cart]);
    each_rank_has_its_worktrees(&world, &captain, &worker, [&login, &cart]);
    let copy = read(&captain, &id, "conversation").ok();
    let _ = copy.says("The word is swan.");
    a_closed_worktree_is_named();
}

/// The sandbox of the captain closes one worktree of its project.
#[track_caller]
fn a_closed_worktree_is_named() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    shop.commit_in(&login, "login.rs", "fn login() {}\n");
    let login = login.display().to_string();
    world.install_cage(&[&format!("--close={login}")]);
    world.configure("[agents]\ndefault = \"caged\"\n");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = new(&captain, "refresh");
    let _ = write_story(&captain, &id, &story("refresh", &[])).ok();
    let _ = check(&captain, &id).ok().says(&login);
    let state = read(&captain, &id, "state.json").ok().json();
    let mut worktrees = state["worktrees"].as_array().unwrap().iter();
    let closed = worktrees.find(|tree| tree["dir"] == login.as_str());
    let expected = json!({ "dir": login, "unread": true });
    assert_eq!(closed, Some(&expected), "{state}");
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

/// The first message names the session, its rank, its generation, and its
/// superior, in this order and before the story.
#[track_caller]
fn starts_with_the_seat(message: &str) {
    let begin = message.split("## Goal").next().unwrap();
    let mut rest = begin;
    for word in ["captain-shop", "captain", "2", "user"] {
        let place = rest.find(word);
        let place = place.unwrap_or_else(|| panic!("no `{word}` in its place in {begin}"));
        rest = &rest[place + word.len()..];
    }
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
    // The summary of a shorter context is an entry of the user in the file.
    captain.compact();
    // A text of another session begins the last exchange too.
    let words = ["message", "captain-shop", "info: the blog is done"];
    let _ = other.run(&words).ok();
    let _ = captain.wait_for_message("the blog is done");
    captain.says_in_parts(&["The button ", "is next."]);
    captain.says_to_the_user("The door comes after it.");
    let id = new(&captain, "refresh");
    // The handoff started, so this text comes too late for the last exchange.
    captain.says_to_the_user("I write the handoff.");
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
    fs::write(shop.dir.join("coins.txt"), "five\n").unwrap();
    let next = refresh(&world, "captain-shop", &captain);
    let message = next.first_message();
    starts_with_the_seat(&message);
    for (heading, text) in PARTS {
        if !ONLY_FOR_A_REBOOT.contains(&heading) {
            assert!(message.contains(heading), "no `{heading}` in {message}");
            assert!(message.contains(text), "no `{text}` in {message}");
        }
    }
    let shown = next.run(&["handoff", "show"]).ok().stdout;
    for text in [&message, &shown] {
        assert!(text.contains("coins.txt"), "{text}");
        for (commit, file) in commits.iter().zip(["cart.rs", "form.rs"]) {
            let named = text.contains(commit) || text.contains(&format!("Change {file}"));
            assert!(named, "no commit of `{file}` in {text}");
        }
        // This commit was there before the handoff.
        assert!(!text.contains("Change README.md"), "{text}");
    }
    // The other files are in a list, and their texts are not.
    assert!(message.contains("build.log"), "{message}");
    assert!(message.contains("Why the build stops."), "{message}");
    assert!(!message.contains("Line one of many."), "{message}");
    let _ = read(&next, &id, "build.log").ok().says("Line one of many.");

    // The last text to the session, and each text of the agent after it.
    for text in [
        "info: the blog is done",
        "The button ",
        "is next.",
        "The door comes after it.",
    ] {
        assert!(message.contains(text), "no `{text}` in {message}");
    }
    for text in ["An older", "The form is ready.", "I write the handoff."] {
        assert!(!message.contains(text), "`{text}` in {message}");
    }
    assert!(
        !message.contains("The earlier context is gone."),
        "{message}"
    );

    // The first 4 KiB of each side, above a line about the rest.
    world.install_agent(&AgentProfile::new("robin"));
    let asked = long("the first wish", "the last wish");
    let said = long("the first reply", "the last reply");
    let message = first_message_after(&world, "captain-long", &shop.dir, &asked, &said);
    for text in [&asked, &said] {
        let cut = format!("{}\n[cut: 904 bytes after this]\n", &text[..4096]);
        assert!(message.contains(&cut), "{message}");
    }
    another_text_stands_in_its_place(&world, &shop.dir, &other);

    // The profile does not say who wrote an entry.
    world.install_agent(&AgentProfile::new("robin").without("conversation.author"));
    let message = first_message_after(&world, "captain-short", &shop.dir, "A wish.", "A reply.");
    let missing = "The last exchange is missing, because the agent does not give it.";
    assert!(message.lines().any(|line| line == missing), "{message}");
    let doctor = world.user(&["doctor", "agents"]);
    let mut lines = doctor.stdout.lines().filter(|line| line.contains("robin"));
    assert!(
        lines.any(|line| line.contains("conversation.author") || line.contains("exchange")),
        "{doctor}"
    );
}

/// The user wrote nothing to two of these sessions, and one of the two has a
/// message of another session. The user wrote to the third one after the start of
/// its handoff.
#[track_caller]
fn another_text_stands_in_its_place(world: &World, dir: &Path, other: &Agent) {
    let folder = dir.display().to_string();
    for (name, is_told) in [("captain-told", true), ("captain-new", false)] {
        let words = [
            "open", "captain", &folder, "--new", "--name", name, "--brief", "-", "--tab",
        ];
        let _ = world.command(&words).stdin(BRIEF).run().ok();
        world.wait_for_session(name, "state", "idle");
        let session = world.agent(name);
        session.long_turns(true);
        if is_told {
            let _ = other.run(&["message", name, "info: an old word"]).ok();
            let _ = session.wait_for_message("an old word");
            session.end_turn();
            world.wait_for_session(name, "state", "idle");
            let _ = other.run(&["message", name, "info: the pond is dry"]).ok();
            let _ = session.wait_for_message("the pond is dry");
        } else {
            // The program itself starts this turn.
            let known = session.messages().len();
            let _ = world.user(&["refresh", name]).ok();
            wait_for("request for a refresh", || {
                (session.messages().len() > known).then_some(())
            });
        }
        session.says_to_the_user("The pond is my work.");
        let id = new(&session, "refresh");
        let _ = write_story(&session, &id, &story("refresh", &[])).ok();
        let _ = check(&session, &id).ok();
        let message = refresh(world, name, &session).first_message();
        assert_eq!(
            message.contains("The pond is my work."),
            is_told,
            "{message}"
        );
        if is_told {
            let mut lines = message.lines().skip_while(|line| {
                !(line.starts_with("[message m") && line.contains(" from captain-blog, captain"))
            });
            assert_eq!(lines.nth(1), Some("info: the pond is dry"), "{message}");
            assert!(!message.contains("an old word"), "{message}");
        }
    }

    let late = world.open("captain-late", "captain", dir);
    late.start_turn("Clean the pond.");
    let id = new(&late, "refresh");
    late.end_turn();
    late.start_turn("Feed the swans first.");
    late.says_to_the_user("The swans are fed.");
    let _ = write_story(&late, &id, &story("refresh", &[])).ok();
    let _ = check(&late, &id).ok();
    let message = refresh(world, "captain-late", &late).first_message();
    for text in ["Feed the swans first.", "The swans are fed."] {
        assert!(message.contains(text), "no `{text}` in {message}");
    }
    assert!(!message.contains("Clean the pond."), "{message}");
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

    // A text is never the name of a file.
    let notes = shop.dir.join("notes.txt");
    fs::write(&notes, "The word of the file.\n").unwrap();
    let text = notes.display().to_string();
    let _ = worker.run(&["handoff", "log", "--id", &id, &text]).ok();
    let now = log();
    let new = now.strip_prefix(&before).unwrap();
    assert!(new.contains(&text), "{new}");
    assert!(!new.contains("The word of the file."), "{new}");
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
    let state = |agent: &Agent, id: &str| entry(agent, id)["state"].clone();
    let ready = |world: &World| {
        let items = world.pending();
        let of_the_worker = |item: &&Value| {
            item["kind"] == "reboot"
                && item["session"] == "worker-shop"
                && item["box"] == "inbox"
                && item["title"] == "The screen shows the shop."
                && ids.iter().any(|id| item["id"] == id.as_str())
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
        let _ = worker.run(&words[..3]).ends_with(2);
        let _ = stranger.run(&words).refused();
        assert_eq!(state(&worker, id), "ready");
        let _ = who
            .map_or_else(|| world.user(&words), |agent| agent.run(&words))
            .ok();
        assert_eq!(state(&worker, id), "closed");
    }
    assert_eq!(ready(&world), 0);
    world.restart_the_host();
    never_within(Duration::from_secs(1), "a closed handoff", || {
        (ready(&world) > 0).then_some(())
    });
}
