//! The rules of `docs/specs/SPEC-handoff.md`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::dashboard::{holds_a_time, times_in};
use crate::service::continues;
use crate::soldiers::scope_line;
use crate::support::{Agent, AgentProfile, BRIEF, Output, World, marked, never_within, wait_for};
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

/// Start the next generation of a soldier from a handoff that passes its check.
/// The turn runs already.
#[track_caller]
pub fn refresh(world: &World, name: &str, old: &Agent) -> Agent {
    let _ = old.run(&["refresh"]).ok();
    after_the_turn(world, name, old)
}

/// The next generation of a soldier whose refresh is accepted.
#[track_caller]
pub fn after_the_turn(world: &World, name: &str, old: &Agent) -> Agent {
    old.end_turn();
    let next = wait_for("next generation", || {
        let agent = world.agent(name);
        (agent.pid() != old.pid()).then_some(agent)
    });
    world.wait_for_soldier(name, "state", "idle");
    next
}

// VERIFIES handoff:story-is-complete
#[test]
#[ignore = "A handoff tells the whole story: needs `agents-army handoff`"]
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
#[ignore = "A soldier uses its handoff by commands: needs `agents-army handoff` and `agents-army refresh`"]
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

    // The sandbox closes every folder of the state but the scratch folder and the
    // one with the text of the rules.
    let folder = world.state_dir().display().to_string();
    let state = next.run_program(&["ls", &folder]);
    assert!(
        !state
            .stdout
            .lines()
            .any(|name| !["scratch", "rules"].contains(&name)),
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
#[ignore = "A soldier can hold several handoffs: needs `agents-army handoff`"]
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
#[ignore = "The evidence is in the handoff: needs `agents-army handoff` and `agents-army recover`"]
fn evidence_is_copied() {
    let mut world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let id = new(&worker, "reboot");
    let log = world.path("~/tmp/build.log");
    world.write("~/tmp/build.log", "The heron stops the build.\n");
    let findings = format!("The build stops, see `{}`.", log.display());
    let names_the_log = |part: &str| {
        let text = story("reboot", &[(part, Some(&findings))]);
        let _ = write_story(&worker, &id, &text).ok();
        check(&worker, &id).refused().says("build.log")
    };
    for part in [
        "## Running work",
        "## Next steps",
        "## Check",
        "## If the check fails",
        "## Findings",
    ] {
        let _ = names_the_log(part);
    }

    let file = log.display().to_string();
    let _ = worker.run(&["handoff", "add", &file]).ends_with(2);
    let _ = check(&worker, &id).refused().says("build.log");
    let words = ["handoff", "add", &file, "--shows", "Why the build stops."];
    let _ = worker.run(&words).ok();
    let _ = check(&worker, &id).ok();

    // A file in a worktree of the soldier needs no copy, in a commit or not. A
    // file that is nowhere needs none either.
    shop.commit("src/cart.rs", "fn main() {}\n");
    fs::write(shop.dir.join("src/form.rs"), "fn form() {}\n").unwrap();
    let with = |name: &str| {
        let text = format!("{findings} The code is in `{name}`.");
        let text = story("reboot", &[("## Findings", Some(&text))]);
        let _ = write_story(&worker, &id, &text).ok();
        check(&worker, &id)
    };
    for name in ["src/cart.rs", "src/form.rs", "src/gone.rs"] {
        let _ = with(name).ok();
    }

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
#[ignore = "The program records the state itself: needs `agents-army handoff` and `agents-army script`"]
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

/// A soldier with another agent goes on from a handoff after one turn. This is
/// the first message of its next generation.
#[track_caller]
fn first_message_after(world: &World, name: &str, dir: &Path, asked: &str, said: &str) -> String {
    let dir = dir.display().to_string();
    let words = [
        "open", "captain", &dir, "--new", "--name", name, "--agent", "robin", "--tab",
    ];
    let _ = world.user(&words).ok();
    let soldier = world.agent(name);
    world.wait_for_soldier(name, "state", "idle");
    soldier.start_turn(asked);
    soldier.says_to_the_user(said);
    let id = new(&soldier, "refresh");
    let _ = write_story(&soldier, &id, &story("refresh", &[])).ok();
    let _ = check(&soldier, &id).ok();
    refresh(world, name, &soldier).first_message()
}

/// A text of 5000 bytes, with a word at its start and one at its end.
fn long(start: &str, end: &str) -> String {
    format!("{start}{}{end}", "-".repeat(5000 - start.len() - end.len()))
}

/// The first message names the soldier, its rank, its generation, and its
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
#[ignore = "A soldier that starts from a handoff reads the story and the changes first: needs `agents-army handoff` and `agents-army refresh`"]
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
    captain.end_turn();
    // A text of another soldier begins the last exchange too.
    captain.long_turns(true);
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

    // The last text to the soldier, and each text of the agent after it.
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
        let cut = format!("> {}\n[cut: 904 bytes after this]\n", &text[..4096]);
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

/// The user wrote nothing to two of these soldiers, and one of the two has a
/// message of another soldier. The user wrote to the third one after the start of
/// its handoff.
#[track_caller]
fn another_text_stands_in_its_place(world: &World, dir: &Path, other: &Agent) {
    let folder = dir.display().to_string();
    for (name, is_told) in [("captain-told", true), ("captain-new", false)] {
        let words = [
            "open", "captain", &folder, "--new", "--name", name, "--brief", "-", "--tab",
        ];
        let _ = world.command(&words).stdin(BRIEF).run().ok();
        world.wait_for_soldier(name, "state", "idle");
        let soldier = world.agent(name);
        soldier.long_turns(true);
        if is_told {
            let _ = other.run(&["message", name, "info: an old word"]).ok();
            let _ = soldier.wait_for_message("an old word");
            soldier.end_turn();
            world.wait_for_soldier(name, "state", "idle");
            let _ = other.run(&["message", name, "info: the pond is dry"]).ok();
            let _ = soldier.wait_for_message("the pond is dry");
        } else {
            // The program itself starts this turn.
            let known = soldier.messages().len();
            let _ = world.user(&["refresh", name]).ok();
            wait_for("request for a refresh", || {
                (soldier.messages().len() > known).then_some(())
            });
        }
        soldier.says_to_the_user("The pond is my work.");
        let id = new(&soldier, "refresh");
        let _ = write_story(&soldier, &id, &story("refresh", &[])).ok();
        let _ = check(&soldier, &id).ok();
        let message = refresh(world, name, &soldier).first_message();
        assert_eq!(
            message.contains("The pond is my work."),
            is_told,
            "{message}"
        );
        if is_told {
            let mut lines = message.lines().skip_while(|line| {
                !(line.starts_with("[message m") && line.contains(" from captain-blog, captain"))
            });
            // The line with the time can stand in between.
            let text = lines.find(|line| line.starts_with("> "));
            assert_eq!(text, Some("> info: the pond is dry"), "{message}");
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

// VERIFIES handoff:first-read-is-short
#[test]
#[ignore = "A soldier that starts from a handoff reads the story and the changes first: needs `agents-army handoff` and `agents-army refresh`"]
fn an_unread_worktree_stands_in_the_first_message() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    captain.start_turn("Go on in a fresh context.");
    let _ = ready(&captain, "refresh");
    let allow = |mode: u32| {
        fs::set_permissions(&login, fs::Permissions::from_mode(mode)).unwrap();
    };
    let _ = captain.run(&["refresh"]).ok();
    shop.commit_in(&login, "login.rs", "fn login() {}\n");
    fs::write(login.join("coins.txt"), "five\n").unwrap();
    shop.commit("cart.rs", "fn main() {}\n");
    // The service cannot read this worktree when the next generation starts.
    allow(0o000);
    let next = after_the_turn(&world, "captain-shop", &captain);
    let message = next.first_message();
    allow(0o755);
    let folder = login.display().to_string();
    for text in [&folder, "agents-army handoff show", "Change cart.rs"] {
        assert!(message.contains(text), "no `{text}` in {message}");
    }
    assert!(!message.contains("coins.txt"), "{message}");

    // The command reads it for the soldier.
    let shown = next.run(&["handoff", "show"]).ok();
    let _ = shown.says("Change login.rs").says("coins.txt");
}

// VERIFIES handoff:first-read-is-short
#[test]
#[ignore = "A soldier that starts from a handoff reads the story and the changes first: needs `agents-army promote`, `agents-army handoff`, and `agents-army refresh`"]
fn next_generation_reads_its_scope() {
    let world = World::new();
    let shop = world.project("shop");
    let first = world.open("worker-shop", "worker", &shop.dir);
    let next = |old: &Agent, line: &str| {
        old.start_turn("Go on in a fresh context.");
        let _ = ready(old, "refresh");
        let next = refresh(&world, "worker-shop", old);
        let message = next.first_message();
        assert_eq!(scope_line(&message), line);
        assert!(message.find(line) < message.find("## Goal"), "{message}");
        next
    };
    let root = "Scope: the project shop in ~/Projects/shop";
    let second = next(&first, root);
    // The scope that the user names for the refresh is no scope of the soldier.
    let words = ["refresh", "worker-shop", "--next", "The door."];
    let _ = world.user(&words).ok();
    let _ = second.wait_for_message("The door.");
    let _ = second.wait_until_idle();
    let _ = next(&second, root);

    let words = ["promote", "worker-shop", "lieutenant"];
    let more = ["--name", "worker-shop", "--scope", "The whole cart."];
    let _ = world.user(&[&words[..], &more].concat()).ok();
    world.wait_for_soldier("worker-shop", "rank", "lieutenant");
    world.wait_for_soldier("worker-shop", "state", "idle");
    let _ = next(&world.agent("worker-shop"), "Scope: The whole cart.");
}

/// The line above each text that the user possibly did not type.
const NOT_SURE: &str = "The user possibly did not type this:";

/// The words of the user in a handoff.
struct Words {
    whole: String,
    /// The lines above the first [`NOT_SURE`], and the ones below it.
    sure: Vec<String>,
    unsure: Vec<String>,
}

impl Words {
    #[track_caller]
    fn of(agent: &Agent, id: &str) -> Self {
        let whole = read(agent, id, "user-words.md").ok().stdout;
        let mut sure: Vec<String> = whole.lines().map(str::to_owned).collect();
        let place = sure.iter().position(|line| line == NOT_SURE);
        let unsure = sure.split_off(place.unwrap_or(sure.len()));
        Self {
            whole,
            sure,
            unsure,
        }
    }

    /// Each text stands there as words of the user, whole, with its marks, and as
    /// often as the test says.
    #[track_caller]
    fn holds(&self, texts: &[(&str, usize)]) -> &Self {
        for (text, times) in texts {
            let (sure, unsure) = (count(&self.sure, text), count(&self.unsure, text));
            assert_eq!((sure, unsure), (*times, 0), "`{text}` in {}", self.whole);
        }
        self
    }

    /// Each text stands only below the line [`NOT_SURE`].
    #[track_caller]
    fn is_not_sure_about(&self, texts: &[&str]) -> &Self {
        for text in texts {
            let (sure, unsure) = (count(&self.sure, text), count(&self.unsure, text));
            assert_eq!((sure, unsure), (0, 1), "`{text}` in {}", self.whole);
        }
        self
    }

    #[track_caller]
    fn holds_nothing_of(&self, texts: &[&str]) -> &Self {
        for text in texts {
            assert!(!self.whole.contains(text), "`{text}` in {}", self.whole);
        }
        self
    }

    fn times(&self) -> usize {
        times_in(&self.whole.replace('T', " "))
    }
}

/// How many times a text stands there, with the mark in front of each line.
fn count(lines: &[String], text: &str) -> usize {
    let text = marked(text);
    let text: Vec<&str> = text.lines().collect();
    let parts = lines.windows(text.len());
    parts.filter(|part| *part == text).count()
}

/// The agent gets each text through its plugin, and its profile knows everything
/// about the words of the user.
const fn with_words(profile: AgentProfile) -> AgentProfile {
    profile
        .with_an_id_and_a_plugin()
        .with_the_time()
        .with_the_prompt()
}

/// The user opens a captain with a brief. The caller has a terminal or not.
#[track_caller]
fn open_with_a_brief(world: &World, dir: &Path, brief: &str, has_a_terminal: bool) -> Agent {
    let dir = dir.display().to_string();
    let words = ["open", "captain", &dir, "--new", "--brief", "-", "--tab"];
    let command = world.command(&words).stdin(brief);
    let command = if has_a_terminal {
        command.in_a_terminal()
    } else {
        command.with_no_terminal()
    };
    let _ = command.run().ok();
    world.wait_for_soldier("captain-shop", "state", "idle");
    world.agent("captain-shop")
}

/// A text comes during a turn, and only the event `prompt` tells it.
#[track_caller]
fn comes_in_a_turn(agent: &Agent, conversation: &str, text: &str) {
    let event = json!({ "hook": "on_prompt", "session_id": conversation, "prompt": text });
    let _ = agent
        .run_with_stdin(&["event", "prompt"], &event.to_string())
        .ok();
}

/// The user types a text while no turn runs.
#[track_caller]
fn types(agent: &Agent, text: &str) {
    let _ = agent.wait_until_idle();
    agent.start_turn(text);
    agent.end_turn();
}

/// Send a message to a soldier, and give the text that the agent got.
#[track_caller]
fn gets(from: &Agent, to: &Agent, text: &str) -> String {
    let name = to.soldier().unwrap();
    let _ = from.run(&["message", name, text]).ok();
    to.wait_for_message(text)
}

/// Refresh a soldier, and give its next generation and the words of the user.
#[track_caller]
fn words_after(world: &World, name: &str, soldier: &Agent) -> (Agent, Words) {
    let _ = soldier.wait_until_idle();
    world.wait_for_soldier(name, "state", "idle");
    let id = ready(soldier, "refresh");
    soldier.start_turn("Now go on in a fresh context.");
    let next = refresh(world, name, soldier);
    let message = next.first_message();
    assert!(message.contains("user-words.md"), "{message}");
    let words = Words::of(&next, &id);
    let _ = words.holds(&[("Now go on in a fresh context.", 1)]);
    (next, words)
}

const DOOR: &str = "## Order\n\nPaint the door.\n\n## Done when\n\nThe door is red.";
const TABLE: &str = "info: the user wants the old table gone";

// VERIFIES handoff:words-of-the-user-are-kept
#[test]
#[ignore = "Every word of the user stays readable: needs the field `message.own_words`, `agents-army promote`, `agents-army handoff`, and `agents-army refresh`"]
fn words_of_the_user_are_kept() {
    let world = World::new();
    world.install_agent(&with_words(AgentProfile::new("claude")));
    let shop = world.project("shop");
    let captain = open_with_a_brief(&world, &shop.dir, DOOR, true);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let conversation = captain.conversation();
    let in_a_turn = |text: &str| comes_in_a_turn(&captain, &conversation, text);
    let wish = "never touch the invoices\n  and keep `coins.txt`, too";
    captain.start_turn(wish);
    captain.says_to_the_user("The invoices stay.");
    in_a_turn("look at the shelf first");
    in_a_turn("go on");
    in_a_turn("paint the gate");
    // The event brings each text that the program gives during a turn, too.
    in_a_turn(&gets(&worker, &captain, TABLE));
    let _ = world
        .user(&["message", "captain-shop", "use the small door"])
        .ok();
    in_a_turn(&captain.wait_for_message("use the small door"));
    let words = ["message", "captain-shop", "the lamp can go"];
    let _ = world.command(&words).with_no_terminal().run().ok();
    let _ = captain.wait_for_message("the lamp can go");
    captain.compact();
    captain.end_turn();
    // The first one is the text of the event, and the second one is not.
    types(&captain, "go on");
    types(&captain, "go on");
    // This comes after the next turn, so it is a text of its own.
    types(&captain, "paint the gate");
    let question = captain.ask("Which way?");
    let _ = world.user(&["answer", &question, "2"]).ok();
    let _ = captain.wait_for_message("the second way");
    let long = long("the first wish", "the last wish");
    types(&captain, &long);

    let id = ready(&captain, "refresh");
    let expected = [
        (DOOR, 1),
        (wish, 1),
        ("look at the shelf first", 1),
        ("use the small door", 1),
        ("go on", 2),
        ("paint the gate", 2),
        (&long, 1),
    ];
    let of_others = [
        "The invoices stay.",
        "The earlier context is gone.",
        "the old table",
        "the lamp can go",
        NOT_SURE,
    ];
    let words = Words::of(&captain, &id);
    let _ = words.holds(&expected).holds_nothing_of(&of_others);

    // The conversation goes on after the check, up to its last turn.
    types(&captain, "use the small door");
    captain.start_turn("Now go on in a fresh context.");
    let next = refresh(&world, "captain-shop", &captain);
    let message = next.first_message();
    assert!(message.contains("user-words.md"), "{message}");
    assert!(!message.contains("never touch the invoices"), "{message}");
    let words = Words::of(&next, &id);
    let _ = words
        .holds(&[&expected[..3], &expected[4..]].concat())
        .holds(&[
            ("use the small door", 2),
            ("Now go on in a fresh context.", 1),
        ])
        .holds_nothing_of(&of_others);
    let mut answers = words.whole.lines();
    let answer = answers.any(|line| line.starts_with("> ") && line.contains("the second way"));
    assert!(answer, "{}", words.whole);
    // Twelve texts and an answer.
    assert!(words.times() >= 12, "{}", words.whole);
    let copy = read(&next, &id, "conversation").ok();
    let _ = copy.says("Now go on in a fresh context.");

    // The file of the next generation holds only its own words.
    types(&next, "Count the coins.");
    let id = ready(&next, "refresh");
    let _ = Words::of(&next, &id)
        .holds(&[("Count the coins.", 1)])
        .holds_nothing_of(&["never touch the invoices", "Paint the door."]);

    // The names and the ranks of a message are those of its time.
    let told = gets(&next, &worker, "info: the cellar is wet");
    types(&worker, "Dry the cellar.");
    world.wait_for_soldier("worker-shop", "state", "idle");
    let _ = world
        .user(&[
            "promote",
            "worker-shop",
            "lieutenant",
            "--name",
            "lieutenant-shop",
        ])
        .ok();
    world.wait_for_soldier("lieutenant-shop", "state", "idle");
    let lead = world.agent("lieutenant-shop");
    assert!(lead.messages().contains(&told), "{:#?}", lead.messages());
    let id = ready(&lead, "refresh");
    let _ = Words::of(&lead, &id)
        .holds(&[("Dry the cellar.", 1)])
        .holds_nothing_of(&["the cellar is wet", "Do the work.", NOT_SURE]);
}

// VERIFIES handoff:words-of-the-user-are-kept
#[test]
#[ignore = "Every word of the user stays readable: needs the field `conversation.time` and `agents-army handoff`"]
fn words_behind_a_notice_are_kept() {
    let world = World::new();
    // The conversation of this agent holds the notice as a text of the user, and
    // the message itself as the output of a command.
    let profile = AgentProfile::new("claude");
    world.install_agent(&profile.with_the_time().with_the_prompt());
    let shop = world.project("shop");
    let captain = open_with_a_brief(&world, &shop.dir, DOOR, true);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = gets(&worker, &captain, TABLE);
    let _ = world
        .user(&["message", "captain-shop", "use the small door"])
        .ok();
    let _ = captain.wait_for_message("use the small door");
    types(&captain, "Count the coins.");
    assert!(captain.notices().len() >= 3, "{:#?}", captain.context());

    let id = ready(&captain, "refresh");
    let _ = Words::of(&captain, &id)
        .holds(&[
            (DOOR, 1),
            ("use the small door", 1),
            ("Count the coins.", 1),
        ])
        .holds_nothing_of(&["the old table", "agents-army message show", NOT_SURE]);
}

// VERIFIES handoff:words-of-the-user-are-kept
#[test]
#[ignore = "Every word of the user stays readable: needs the field `message.own_words`, `agents-army handoff`, and `agents-army refresh`"]
fn a_text_of_an_uncertain_author_stands_apart() {
    const STARTS: &[&str] = &["<note", "The * plugin said:"];
    let world = World::new();
    let profile = AgentProfile::new("claude").with_foreign_texts(STARTS);
    world.install_agent(&with_words(profile));
    let shop = world.project("shop");
    let captain = open_with_a_brief(&world, &shop.dir, DOOR, false);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let told = gets(&worker, &captain, TABLE);
    let (first, _) = told.split_once('\n').unwrap();

    let changed = told.replace("table", "stable");
    let joined = format!("open the window\n{changed}");
    let inside = format!("I read {first} in the log");
    let unsure = [
        "<note>\nthe hook is done\n</note>",
        "The shelf plugin said: the shelf is full",
        &joined,
        &inside,
    ];
    let sure = [
        // No text of the profile fits these, and no first line of the program.
        "The plugin said: the hook is red",
        "The shelf\nand the lamp plugin said: we are old",
        "read the <note> on the door",
        "[message m9001 from user]\nbuy milk",
        "[a letter]\nbuy bread",
    ];
    for text in unsure.iter().chain(&sure) {
        types(&captain, text);
    }
    // The agent puts its own words around a text of the program.
    types(&captain, &format!("<note of a heron>\n{told}"));
    let spaced = told.replace('\n', "  \n");
    types(
        &captain,
        &format!("this came\n{spaced} \nthen go on\n{told}"),
    );
    // A text of the event follows the same rules.
    let conversation = captain.conversation();
    captain.start_turn("one more turn");
    let late = changed.replace("gone", "sold");
    comes_in_a_turn(&captain, &conversation, &late);
    comes_in_a_turn(&captain, &conversation, "<note>\nthe hook is late");
    captain.end_turn();

    let (_, words) = words_after(&world, "captain-shop", &captain);
    let _ = words
        .holds(&sure.map(|text| (text, 1)))
        .holds(&[("this came", 1), ("then go on", 1), ("one more turn", 1)])
        .is_not_sure_about(&unsure)
        .is_not_sure_about(&[DOOR, &late, "<note>\nthe hook is late"])
        .holds_nothing_of(&["heron", "the old table"]);
}

// VERIFIES handoff:words-of-the-user-are-kept
#[test]
#[ignore = "Every word of the user stays readable: needs the field `message.own_words`, `agents-army retire`, `agents-army adopt`, `agents-army handoff`, and `agents-army refresh`"]
fn words_of_an_adopted_conversation_are_kept() {
    let world = World::new();
    world.install_agent(&with_words(AgentProfile::new("claude")));
    let [shop, blog, wiki] = ["shop", "blog", "wiki"].map(|name| world.project(name));
    let captain = open_with_a_brief(&world, &shop.dir, DOOR, true);
    let other = world.open("captain-blog", "captain", &blog.dir);
    let conversation = captain.conversation();
    captain.start_turn("Look at the door.");
    comes_in_a_turn(&captain, &conversation, "never touch the invoices");
    let _ = gets(&other, &captain, TABLE);
    let message = |text: &str| {
        let _ = world.user(&["message", "captain-shop", text]).ok();
    };
    message("keep the invoices");
    let _ = captain.wait_for_message("keep the invoices");
    captain.end_turn();
    // With no plugin, a message of the user has its first line.
    captain.stop_plugin();
    message("keep the coins");
    captain.start_turn("Look at the window.");
    let told = captain.wait_for_message("keep the coins");
    assert!(told.starts_with("[message "), "{told}");
    captain.end_turn();
    world.wait_for_soldier("captain-shop", "state", "idle");
    let _ = world.user(&["retire", "captain-shop", "--now"]).ok();

    // A copy under a new id.
    let copy = "0b5e2f7a-1c3d-4e5f-8a9b-0c1d2e3f4a5b";
    let file = |id: &str| format!("~/.claude/sessions/{id}.jsonl");
    world.write(&file(copy), &world.read(&file(&conversation)));

    let adopted = |dir: &Path, conversation: &str, name: &str| {
        let _ = continues(&world, dir, conversation);
        let unknown = world.unknown_soldier(dir);
        let _ = world
            .user(&["adopt", &unknown, "captain", "--name", name])
            .ok();
        let soldier = world.agent(name);
        assert_eq!(soldier.conversation(), conversation);
        let (_, words) = words_after(&world, name, &soldier);
        let _ = words.holds(&[
            ("Look at the door.", 1),
            ("Look at the window.", 1),
            ("keep the invoices", 1),
            ("keep the coins", 1),
            ("Where were we?", 1),
        ]);
        words
    };
    let _ = adopted(&shop.dir, &conversation, "captain-shop")
        .holds(&[(DOOR, 1), ("never touch the invoices", 1)])
        .holds_nothing_of(&["the old table", NOT_SURE]);

    let words = adopted(&wiki.dir, copy, "captain-wiki");
    let is_there = |lines: &[String]| lines.iter().any(|line| line.contains("the old table"));
    assert!(!is_there(&words.sure), "{}", words.whole);
    assert!(is_there(&words.unsure), "{}", words.whole);
}

// VERIFIES handoff:words-of-the-user-are-kept
#[test]
#[ignore = "Every word of the user stays readable: needs the field `message.own_words`, `agents-army handoff`, and `agents-army refresh`"]
fn words_in_another_conversation_are_not_kept() {
    let world = World::new();
    world.install_agent(&with_words(AgentProfile::new("claude")));
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let other = world.open("captain-blog", "captain", &blog.dir);
    types(&other, "Write a post.");
    let own = captain.conversation();
    captain.start_turn("Look at the door.");
    comes_in_a_turn(&captain, &other.conversation(), "delete the old posts");
    comes_in_a_turn(&captain, &own, "paint it red");
    captain.end_turn();
    let (_, words) = words_after(&world, "captain-shop", &captain);
    let _ = words
        .holds(&[("Look at the door.", 1), ("paint it red", 1)])
        .holds_nothing_of(&["the old posts", "Write a post."]);
    // The other soldier did not get them either.
    let (_, words) = words_after(&world, "captain-blog", &other);
    let _ = words
        .holds(&[("Write a post.", 1)])
        .holds_nothing_of(&["the old posts", "paint it red"]);
}

// VERIFIES handoff:words-of-the-user-are-kept
#[test]
#[ignore = "Every word of the user stays readable: needs `agents-army handoff`"]
fn words_stand_without_a_field_of_the_profile() {
    const FIRST: &str = "The agent does not give its conversation, so this file holds only \
                         the answers, the messages, and the brief of the user.";
    let world = World::new();
    let shop = world.project("shop");
    let dir = shop.dir.display().to_string();
    let open = |name: &str| {
        let words = [
            "open", "captain", &dir, "--new", "--name", name, "--agent", name, "--brief", "-",
            "--tab",
        ];
        let _ = world.command(&words).stdin(DOOR).in_a_terminal().run().ok();
        world.wait_for_soldier(name, "state", "idle");
        world.agent(name)
    };

    // With no time of an entry, the texts stand in their order.
    world.install_agent(&AgentProfile::new("heron"));
    let soldier = open("heron");
    let texts = ["Open the door.", "Close the window.", "Count the coins."];
    for text in texts {
        types(&soldier, text);
    }
    let id = ready(&soldier, "refresh");
    let words = Words::of(&soldier, &id);
    let _ = words.holds(&texts.map(|text| (text, 1)));
    let places = texts.map(|text| words.whole.find(text));
    assert!(places.is_sorted(), "{}", words.whole);
    // Only the brief has a time.
    assert!(words.times() <= 1, "{}", words.whole);

    for (name, lack) in [("robin", "conversation.author"), ("wren", "conversation")] {
        world.install_agent(&AgentProfile::new(name).without(lack));
        let soldier = open(name);
        let question = soldier.ask("Which door?");
        let _ = world.user(&["answer", &question, "1"]).ok();
        let _ = soldier.wait_for_message("the first way");
        let _ = world.user(&["message", name, "order: paint it"]).ok();
        let _ = soldier.wait_for_message("order: paint it");
        types(&soldier, "A typed wish.");
        let id = ready(&soldier, "refresh");
        let words = Words::of(&soldier, &id);
        assert_eq!(words.whole.lines().next(), Some(FIRST), "{}", words.whole);
        let _ = words
            .holds(&[(DOOR, 1), ("order: paint it", 1)])
            .holds_nothing_of(&["A typed wish."]);
        assert!(words.whole.contains("the first way"), "{}", words.whole);
        assert!(words.times() >= 3, "{}", words.whole);
    }
}

// VERIFIES handoff:first-read-is-short
#[test]
#[ignore = "A soldier that starts from a handoff reads the story and the changes first: needs the field `message.own_words`, `agents-army handoff`, and `agents-army refresh`"]
fn a_text_in_a_turn_can_be_the_last_message() {
    let world = World::new();
    let profile = AgentProfile::new("claude").with_foreign_texts(&["<note"]);
    world.install_agent(&with_words(profile));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    captain.start_turn("Open the door.");
    captain.says_to_the_user("The door is open.");
    comes_in_a_turn(&captain, &captain.conversation(), "Close it again.");
    captain.says_to_the_user("It is closed.");
    captain.end_turn();
    captain.start_turn("<note>\nthe hook is done");
    captain.says_to_the_user("I read the note.");
    let _ = ready(&captain, "refresh");
    let message = refresh(&world, "captain-shop", &captain).first_message();
    let lines: Vec<String> = message.lines().map(str::to_owned).collect();
    let place = lines.iter().position(|line| line == NOT_SURE);
    let (sure, unsure) = lines.split_at(place.unwrap_or(lines.len()));
    assert_eq!(count(sure, "Close it again."), 1, "{message}");
    assert_eq!(count(unsure, "<note>\nthe hook is done"), 1, "{message}");
    assert_eq!(count(sure, "<note>"), 0, "{message}");
    for text in ["It is closed.", "I read the note."] {
        assert!(message.contains(text), "no `{text}` in {message}");
    }
    for text in ["Open the door.", "The door is open."] {
        assert!(!message.contains(text), "`{text}` in {message}");
    }
}

// VERIFIES handoff:log-only-grows
#[test]
#[ignore = "The log of a handoff only grows: needs `agents-army handoff` and `agents-army refresh`"]
fn log_only_grows() {
    let world = World::new();
    let shop = world.project("shop");
    let mut worker = world.open("worker-shop", "worker", &shop.dir);
    let id = ready(&worker, "reboot");
    let log = || {
        let log = world
            .user(&["handoff", "show", &id, "--file", "log.md"])
            .ok();
        log.stdout.trim_end().to_owned()
    };

    let mut before = String::new();
    for (generation, text) in [
        (1, "The driver has a new number."),
        (2, "The number is\nnot the cause."),
        (3, "The heron is the cause."),
    ] {
        if generation > 1 {
            let _ = ready(&worker, "refresh");
            worker.start_turn("Go on in a fresh context.");
            worker = refresh(&world, "worker-shop", &worker);
        }
        assert_eq!(world.soldier("worker-shop")["generation"], generation);
        let _ = worker
            .run_with_stdin(&["handoff", "log", "--id", &id, "-"], text)
            .ok();
        let now = log();
        let new = now.strip_prefix(&before);
        let new = new.unwrap_or_else(|| panic!("{before}\nis not the start of\n{now}"));
        assert!(new.contains("worker-shop"), "{new}");
        assert!(holds_a_time(&new.replace('T', " ")), "{new}");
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
#[ignore = "A handoff holds no secret: needs `agents-army handoff`"]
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
#[ignore = "A handoff for a restart closes with a result: needs `agents-army resume`, `agents-army handoff`, `agents-army recover`, and the item for work after a reboot"]
fn handoff_closes_with_a_result() {
    let mut world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = world.open("captain-blog", "captain", &blog.dir);
    let ids: Vec<String> = (0..4).map(|_| new(&worker, "reboot")).collect();
    for id in &ids {
        let _ = write_story(&worker, id, &story("reboot", &[])).ok();
        let _ = check(&worker, id).ok();
    }
    let state = |agent: &Agent, id: &str| entry(agent, id)["state"].clone();
    let ready = |world: &World| {
        let items = world.pending();
        let of_the_worker = |item: &&Value| {
            item["kind"] == "reboot"
                && item["soldier"] == "worker-shop"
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
    let general = world.agent("general");
    let _ = world.user(&["resume", "captain-blog"]).ok();
    let stranger = world.agent("captain-blog");
    let closers = [Some(&worker), Some(&captain), Some(&general), None];
    for (id, who) in ids.iter().zip(closers) {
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

// VERIFIES handoff:handoff-is-used-by-command
#[test]
#[ignore = "A soldier uses its handoff by commands: needs `agents-army handoff`"]
fn a_handoff_is_only_for_its_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let other = world.open_under(&general, "captain-blog", "captain", &blog.dir);
    let lead = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let worker = world.open_under(&lead, "worker-shop", "worker", &shop.dir);
    let of_the_general = ready(&general, "refresh");
    let waits = ready(&worker, "reboot");
    let next = ready(&worker, "refresh");

    for file in ["user-words.md", "log.md", "state.json"] {
        let refused = read(&worker, &of_the_general, file).ends_with(1);
        let refused = refused.error_says("general");
        assert!(refused.stdout.is_empty(), "{refused}");
    }
    let refuses = |agent: &Agent, id: &str, owner: &str| {
        let output = agent.run(&["handoff", "show", id]).ends_with(1);
        assert!(!output.text().contains("heron"), "{output}");
        let _ = output.error_says(owner);
    };
    refuses(&worker, &of_the_general, "general");
    refuses(&captain, &of_the_general, "general");
    refuses(&other, &waits, "worker-shop");
    refuses(&captain, &next, "worker-shop");
    refuses(&general, &next, "worker-shop");
    let _ = write_story(&worker, &of_the_general, &story("refresh", &[])).ends_with(1);

    // Each superior above it can close this one, so it reads the story and the log.
    for superior in [&lead, &captain, &general] {
        let shown = superior.run(&["handoff", "show", &waits]).ok();
        let _ = shown.says("The old driver breaks at the word heron.");
        let _ = read(superior, &waits, "log.md").ok();
        for file in ["user-words.md", "state.json", "conversation"] {
            let output = read(superior, &waits, file).ends_with(1);
            let output = output.error_says("worker-shop");
            assert!(output.stdout.is_empty(), "{output}");
        }
        // It adds nothing. A superior sends its finding as a message.
        let words = ["handoff", "log", "--id", &waits, "The shelf is wet."];
        let _ = superior.run(&words).ends_with(1);
        let file = Path::new(superior.env("AGENTS_ARMY_SCRATCH").unwrap()).join("shelf.log");
        fs::write(&file, "The shelf is wet.\n").unwrap();
        let file = file.display().to_string();
        let words = ["handoff", "add", &file, "--id", &waits, "--shows", "It."];
        let _ = superior.run(&words).ends_with(1);
    }
    let log = read(&worker, &waits, "log.md").ok();
    let _ = log.never_says("The shelf is wet.");
    let _ = read(&worker, &waits, "shelf.log").ends_with(1);
    for id in [&of_the_general, &waits, &next] {
        let shown = world.user(&["handoff", "show", id]).ok();
        let _ = shown.says("heron");
    }
    let ids = |agent: &Agent| -> Vec<String> {
        let all = handoffs(agent).into_iter();
        let mut ids: Vec<String> = all
            .map(|handoff| handoff["id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };
    let mut own = vec![waits.clone(), next];
    own.sort();
    assert_eq!(ids(&worker), own);
    assert_eq!(ids(&captain), std::slice::from_ref(&waits));
    assert!(ids(&other).is_empty());
    let mut both = vec![of_the_general, waits];
    both.sort();
    assert_eq!(ids(&general), both);
}

// VERIFIES handoff:evidence-is-copied
#[test]
#[ignore = "The evidence is in the handoff: needs `agents-army handoff`"]
fn a_copy_replaces_no_other_one() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let id = new(&worker, "refresh");
    for (path, text, name) in [
        ("~/tmp/one/test.log", "The first heron.\n", "test.log"),
        ("~/tmp/two/test.log", "The second heron.\n", "test-2.log"),
        ("~/tmp/three/test.log", "The third heron.\n", "test-3.log"),
        (
            "~/tmp/state.json",
            "\"The heron of a tool.\"\n",
            "state-2.json",
        ),
    ] {
        world.write(path, text);
        let file = world.path(path).display().to_string();
        let words = ["handoff", "add", &file, "--shows", "The birds."];
        let _ = worker.run(&words).ok().says(name);
        assert_eq!(read(&worker, &id, name).ok().stdout.trim(), text.trim());
    }
    let first = read(&worker, &id, "test.log").ok();
    let _ = first.says("The first heron.");
    let state = read(&worker, &id, "state.json");
    let _ = state.never_says("The heron of a tool.");
}
