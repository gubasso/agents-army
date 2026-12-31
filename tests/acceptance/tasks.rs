//! The rules of `docs/specs/SPEC-tasks.md`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::dashboard::holds_a_time;
use crate::support::{Agent, Output, Project, World, never_within, wait_for};
use crate::times;

/// Ask for a task whose order is `Do <id>.` and whose condition is `<id> works.`.
fn try_add(run: impl FnOnce(&[&str]) -> Output, id: &str, more: &[&str]) -> Output {
    let texts = [
        format!("The part {id}."),
        format!("Do {id}."),
        format!("{id} works."),
    ];
    let words = [
        "task",
        "add",
        id,
        "--summary",
        &texts[0],
        "--order",
        &texts[1],
        "--done-when",
        &texts[2],
    ];
    run(&[&words, more].concat())
}

#[track_caller]
fn add(owner: &Agent, id: &str, more: &[&str]) {
    let _ = try_add(|words| owner.run(words), id, more).ok();
}

#[track_caller]
fn add_track(owner: &Agent, id: &str, dir: &Path) {
    let dir = dir.display().to_string();
    let summary = format!("The part {id}.");
    let words = ["track", "add", id, "--summary", &summary, "--dir", &dir];
    let _ = owner.run(&words).ok();
}

/// Start a task and give the agent of its soldier.
#[track_caller]
fn start(world: &World, owner: &Agent, id: &str, more: &[&str]) -> Agent {
    let _ = owner.run(&[&["task", "start", id], more].concat()).ok();
    let soldier = field(owner, id, "soldier");
    world.wait_for_soldier(&soldier, "state", "idle");
    world.agent(&soldier)
}

#[track_caller]
fn report(worker: &Agent) {
    let words = ["task", "report", "--result", "It works, and I checked it."];
    let _ = worker.run(&words).ok();
}

#[track_caller]
fn task(owner: &Agent, id: &str) -> Value {
    owner.run(&["task", "show", id, "--json"]).ok().json()["task"].clone()
}

#[track_caller]
fn field(owner: &Agent, id: &str, field: &str) -> String {
    let task = task(owner, id);
    let value = task[field].as_str();
    value
        .unwrap_or_else(|| panic!("no text `{field}` in {task}"))
        .to_owned()
}

/// The tasks of the caller, by `task list --json`.
#[track_caller]
fn tasks(owner: &Agent, more: &[&str]) -> Vec<Value> {
    let list = owner.run(&[&["task", "list", "--json"], more].concat());
    let list = list.ok().json();
    list["tasks"].as_array().unwrap().clone()
}

/// One task of the list, which holds each field of `tasks.yaml` too.
#[track_caller]
fn entry(owner: &Agent, id: &str) -> Value {
    let mut tasks = tasks(owner, &[]);
    tasks.retain(|task| task["id"] == id);
    tasks
        .pop()
        .unwrap_or_else(|| panic!("no `{id}` in the list"))
}

/// How a test reads one task.
type Look = fn(&Agent, &str) -> Value;

/// The task of `task show`, which also holds the report and the history. The
/// list shows the same status and the same track.
#[track_caller]
fn in_both_views(owner: &Agent, id: &str) -> Value {
    let shown = task(owner, id);
    let listed = entry(owner, id);
    for field in ["status", "track"] {
        assert_eq!(listed[field], shown[field], "`{field}` of `{id}`");
    }
    shown
}

fn ids(tasks: &[Value]) -> Vec<&str> {
    let mut ids: Vec<&str> = tasks
        .iter()
        .filter_map(|task| task["id"].as_str())
        .collect();
    ids.sort_unstable();
    ids
}

/// What waits, for one task of `task ready --json`. None when it is ready.
#[track_caller]
fn waits_for(ready: &Value, id: &str) -> Option<Vec<String>> {
    let ready_ids = ready["no_track"].as_array().unwrap();
    let blocked = ready["blocked"].as_array().unwrap();
    let blocked = blocked.iter().find(|task| task["id"] == id);
    let is_ready = ready_ids.iter().any(|ready| ready == id);
    assert_ne!(is_ready, blocked.is_some(), "`{id}` in {ready}");
    let by = blocked?["by"].as_array().unwrap().iter();
    Some(by.map(|by| by.as_str().unwrap().to_owned()).collect())
}

#[track_caller]
fn ready(owner: &Agent) -> Value {
    owner.run(&["task", "ready", "--json"]).ok().json()
}

/// The file `tasks.yaml` that holds a task. The contract gives its name and the
/// folder of the state, and not its whole path.
#[track_caller]
pub fn file_with(world: &World, id: &str) -> PathBuf {
    let files = world.snapshot("~/.local/state/agents-army");
    files
        .into_iter()
        .filter(|(path, _)| path.file_name().is_some_and(|name| name == "tasks.yaml"))
        .find(|(_, (_, text))| String::from_utf8_lossy(text).contains(id))
        .unwrap_or_else(|| panic!("no `tasks.yaml` holds `{id}`"))
        .0
}

/// The places of a word in a line, where it is no part of a longer name.
fn places(line: &str, word: &str) -> Vec<usize> {
    let part = |sign: char| sign.is_ascii_alphanumeric() || sign == '-';
    line.match_indices(word)
        .map(|(place, _)| place)
        .filter(|place| {
            let before = line[..*place].chars().next_back();
            let after = line[place + word.len()..].chars().next();
            !before.is_some_and(part) && !after.is_some_and(part)
        })
        .collect()
}

/// The lines of a text that hold a task as a word of its own.
fn lines_of<'a>(text: &'a str, id: &str) -> Vec<&'a str> {
    text.lines()
        .filter(|line| !places(line, id).is_empty())
        .collect()
}

/// The file of the lieutenant holds only the task `split-the-cart`.
#[track_caller]
fn nobody_else_changes_the_file(captain: &Agent, lieutenant: &Agent, worker: &Agent) {
    let name = lieutenant.soldier().unwrap();
    let below = ["--owner", name];
    assert_eq!(ids(&tasks(captain, &below)), ["split-the-cart"]);
    for agent in [captain, worker] {
        let _ = try_add(|words| agent.run(words), "a-late-idea", &below)
            .refused()
            .says(name);
    }
    let words = ["task", "edit", "split-the-cart", "--summary", "Less."];
    let _ = worker
        .run(&[&words[..], &below].concat())
        .refused()
        .says(name);
    // Only a superior reads the file of another soldier.
    let read = ["task", "list", "--owner", name];
    let _ = worker.run(&read).refused();
    assert_eq!(ids(&tasks(lieutenant, &[])), ["split-the-cart"]);
}

// VERIFIES tasks:one-owner-per-file
#[test]
fn only_the_owner_changes_its_file() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let worker = world.open_under(&lieutenant, "worker-shop", "worker", &shop.dir);
    add(&captain, "rebuild-checkout", &[]);
    add(&lieutenant, "split-the-cart", &[]);
    assert_eq!(ids(&tasks(&captain, &[])), ["rebuild-checkout"]);
    nobody_else_changes_the_file(&captain, &lieutenant, &worker);
    // The user changes every file.
    let owner = ["--owner", "lieutenant-shop"];
    let _ = try_add(|words| world.user(words), "of-the-user", &owner).ok();
    let below = tasks(&lieutenant, &[]);
    assert_eq!(ids(&below), ["of-the-user", "split-the-cart"]);
    assert_eq!(ids(&tasks(&captain, &[])), ["rebuild-checkout"]);
    each_caller_with_no_owner(&[&["task", "list"], &["task", "ready"], &["task", "validate"]]);
}

// VERIFIES tasks:one-owner-per-file
#[test]
#[ignore = "A task file has one owner: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn one_owner_per_file() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "rebuild-checkout", &[]);
    let rank = ["--rank", "lieutenant"];
    let lieutenant = start(&world, &captain, "rebuild-checkout", &rank);
    let name = lieutenant.soldier().unwrap().to_owned();
    assert_eq!(world.soldier(&name)["rank"], "lieutenant");

    add(&lieutenant, "split-the-cart", &[]);
    assert_eq!(ids(&tasks(&lieutenant, &[])), ["split-the-cart"]);
    assert_eq!(ids(&tasks(&captain, &[])), ["rebuild-checkout"]);

    // The superior reads the file below it, and changes nothing there.
    let below = ["--owner", &name];
    assert_eq!(ids(&tasks(&captain, &below)), ["split-the-cart"]);
    // The worker does not change its own task in this way either.
    let worker = start(&world, &lieutenant, "split-the-cart", &[]);
    nobody_else_changes_the_file(&captain, &lieutenant, &worker);
    let summary = field(&lieutenant, "split-the-cart", "summary");
    assert_eq!(summary, "The part split-the-cart.");
    report(&worker);
    assert_eq!(field(&lieutenant, "split-the-cart", "status"), "review");

    // The user changes every file.
    for (owner, id) in [("captain-shop", "of-the-user"), (&name, "of-the-user-too")] {
        let _ = try_add(|words| world.user(words), id, &["--owner", owner]).ok();
    }
    assert_eq!(
        ids(&tasks(&captain, &[])),
        ["of-the-user", "rebuild-checkout"]
    );
    let below = ids(&tasks(&lieutenant, &[])).join(" ");
    assert_eq!(below, "of-the-user-too split-the-cart");

    each_caller_with_no_owner(&[
        &["task", "list"],
        &["task", "ready"],
        &["task", "graph"],
        &["task", "validate"],
    ]);
}

/// With no `--owner`, only a captain and a lieutenant have a file of their own.
#[track_caller]
fn each_caller_with_no_owner(views: &[&[&str]]) {
    let world = World::new();
    let shop = world.project("shop");
    for view in views {
        let _ = world.user(view).ends_with(2);
    }
    let general = world.open("general", "general", &shop.dir);
    let colonel = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let aide = world.open_under(&captain, "aide-captain-shop-news", "aide", &shop.dir);

    // The captain has no file yet.
    for view in views {
        let _ = captain.run(view).ok();
    }
    assert!(tasks(&captain, &[]).is_empty());
    let nothing = ready(&captain);
    for list in ["tracks", "no_track", "blocked", "shared_paths"] {
        assert_eq!(nothing[list], json!([]), "{nothing}");
    }
    has_no_problem(&captain);
    for agent in [&general, &colonel] {
        let _ = try_add(|words| agent.run(words), "a-late-idea", &[]).ends_with(2);
    }
    add(&captain, "fix-a-typo", &[]);
    assert_eq!(ids(&tasks(&captain, &[])), ["fix-a-typo"]);

    // The user and the general can read the file of the captain. The colonel
    // stands beside it.
    for view in views {
        let _ = world.user(view).ends_with(2).error_says("captain-shop");
        let _ = general.run(view).ends_with(2).error_says("captain-shop");
        let output = colonel.run(view).ends_with(2);
        assert!(!output.stderr.contains("captain-shop"), "{output}");
        for agent in [&worker, &aide] {
            let _ = agent.run(view).refused();
        }
    }
    let of_the_worker = worker.run(&["task", "list"]).refused();
    let _ = of_the_worker.says("agents-army whoami");
}

/// A task waits for each of its conditions, and one that is settled goes away
/// alone.
#[track_caller]
fn each_condition_counts(world: &World, owner: &Agent) {
    for option in ["--depends-on", "--waits-for"] {
        let _ = try_add(|words| owner.run(words), "wait-for-nothing", &[option, ""]).ends_with(2);
        assert!(!ids(&tasks(owner, &[])).contains(&"wait-for-nothing"));
    }
    let question = owner.ask("Which color?");
    let decision = format!("decision:{question}");
    add(owner, "count-the-words", &[]);
    add(owner, "sort-the-words", &[]);
    let conditions = [
        "--depends-on",
        "count-the-words",
        "--depends-on",
        "sort-the-words",
        "--waits-for",
        &decision,
    ];
    add(owner, "print-the-words", &conditions);
    let rest = |expected: &[&str]| {
        let mut by = waits_for(&ready(owner), "print-the-words").unwrap_or_default();
        let mut expected = expected.to_vec();
        by.sort_unstable();
        expected.sort_unstable();
        assert_eq!(by, expected);
    };
    let finish = |id: &str| {
        report(&start(world, owner, id, &[]));
        let _ = owner.run(&["task", "close", id]).ok();
    };
    rest(&["count-the-words", "sort-the-words", &decision]);
    finish("sort-the-words");
    rest(&["count-the-words", &decision]);
    let _ = world.user(&["answer", &question, "1"]).ok();
    rest(&["count-the-words"]);
    finish("count-the-words");
    rest(&[]);
}

// VERIFIES tasks:readiness-is-computed
#[test]
fn a_dependency_and_an_answer_hold_a_task_back() {
    let world = World::new();
    let captain = an_open_dependency_holds_a_task_back(&world);
    let question = captain.ask("Which way?");
    let decision = format!("decision:{question}");
    let waits = ["--waits-for", &decision];
    add(&captain, "after-the-answer", &waits);
    let by = waits_for(&ready(&captain), "after-the-answer");
    assert_eq!(by.unwrap(), [decision]);
    let _ = world.user(&["answer", &question, "2"]).ok();
    assert_eq!(waits_for(&ready(&captain), "after-the-answer"), None);
}

#[track_caller]
fn an_open_dependency_holds_a_task_back(world: &World) -> Agent {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "store-the-tokens", &[]);
    add(&captain, "add-login", &["--depends-on", "store-the-tokens"]);
    assert_eq!(waits_for(&ready(&captain), "store-the-tokens"), None);
    let waits = waits_for(&ready(&captain), "add-login");
    assert_eq!(waits.unwrap(), ["store-the-tokens"]);

    let close = ["task", "close", "store-the-tokens", "--outcome", "cut"];
    let _ = captain.run(&close).ok();
    assert!(waits_for(&ready(&captain), "add-login").is_some());
    let text = captain.run(&["task", "ready"]).ok().stdout;
    let line = lines_of(&text, "store-the-tokens").join("\n");
    assert!(line.contains("cut"), "{text}");
    captain
}

// VERIFIES tasks:readiness-is-computed
#[test]
#[ignore = "Ready and blocked are computed: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, `agents-army script`, and `agents-army run`"]
fn readiness_is_computed() {
    let mut world = World::new();
    world.install_command_that_ends("push", 0);
    world.install_command_that_ends("deploy", 1);
    let captain = an_open_dependency_holds_a_task_back(&world);
    // Only a dependency that is closed as `done` counts.
    add(&captain, "draw-the-form", &[]);
    add(
        &captain,
        "test-the-form",
        &["--depends-on", "draw-the-form"],
    );
    let worker = start(&world, &captain, "draw-the-form", &[]);
    assert!(waits_for(&ready(&captain), "test-the-form").is_some());
    report(&worker);
    assert!(waits_for(&ready(&captain), "test-the-form").is_some());
    let _ = captain.run(&["task", "close", "draw-the-form"]).ok();
    assert_eq!(waits_for(&ready(&captain), "test-the-form"), None);

    let question = captain.ask("Which way?");
    captain.send_script("push-it", &["push"]);
    let push = world.wait_for_item("script", Some("captain-shop"));
    captain.send_script("deploy-it", &["deploy"]);
    let deploy = wait_for("second script", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["kind"] == "script" && item["id"] != push["id"])
    });
    let decision = format!("decision:{question}");
    let push = format!("script:{}", push["id"].as_str().unwrap());
    let deploy = format!("script:{}", deploy["id"].as_str().unwrap());
    for (id, entry) in [
        ("after-the-answer", decision.as_str()),
        ("after-the-push", &push),
        ("after-the-deploy", &deploy),
        ("after-the-start", "reboot"),
    ] {
        add(&captain, id, &["--waits-for", entry]);
        assert_eq!(waits_for(&ready(&captain), id).unwrap(), [entry]);
    }

    let _ = world.user(&["answer", &question, "2"]).ok();
    assert_eq!(waits_for(&ready(&captain), "after-the-answer"), None);
    let _ = world.user(&["run", "--yes"]);
    assert_eq!(waits_for(&ready(&captain), "after-the-push"), None);
    let waits = waits_for(&ready(&captain), "after-the-deploy");
    assert_eq!(waits.unwrap(), [deploy.as_str()]);
    let text = captain.run(&["task", "ready"]).ok().stdout;
    let line = lines_of(&text, &deploy).join("\n");
    assert!(line.contains("failed"), "the cause in {text}");
    // The new version keeps the id, and the entry settles with its end.
    world.install_command_that_ends("deploy", 0);
    captain.send_script("deploy-it", &["deploy"]);
    let waits = waits_for(&ready(&captain), "after-the-deploy");
    assert_eq!(waits.unwrap(), [deploy.as_str()]);
    let _ = world.user(&["run", "deploy-it", "--yes"]).ok();
    assert_eq!(waits_for(&ready(&captain), "after-the-deploy"), None);

    // The list tells the same, and the file holds no such status.
    for task in tasks(&captain, &["--status", "todo"]) {
        let id = task["id"].as_str().unwrap();
        let by = waits_for(&ready(&captain), id);
        assert_eq!(task["ready"], by.is_none(), "{task}");
        assert_eq!(task["blocked_by"], json!(by.unwrap_or_default()), "{task}");
    }
    let file = fs::read_to_string(file_with(&world, "add-login")).unwrap();
    assert!(!file.contains("blocked"), "{file}");
    assert!(!file.contains("ready"), "{file}");

    each_condition_counts(&world, &captain);
    an_entry_waits_for_its_item(&world, &captain);
    a_restart_settles_the_entries_before_it(&mut world);
    only_a_reading_records_the_moment();
}

/// The user writes `reboot` into two files. Before the restart, only the
/// validation sees the first one, and a view refuses the second one.
#[track_caller]
fn only_a_reading_records_the_moment() {
    let mut world = World::new();
    let reboot = "    waits_for: [reboot]\n";
    let [(pine, of_pine), (oak, of_oak)] = ["pine", "oak"].map(|name| {
        let dir = world.project(name).dir;
        let captain = world.open(&format!("captain-{name}"), "captain", &dir);
        let id = format!("oil-the-{name}");
        add(&captain, &id, &[]);
        let file = file_with(&world, &id);
        let text = file_of(&[by_hand(&id, "todo", "", reboot)]);
        fs::write(&file, &text).unwrap();
        (captain, (file, text))
    });
    has_no_problem(&pine);
    let (file, right) = &of_oak;
    let wrong = right.clone() + &by_hand("sand-it", "todo", "nowhere", "");
    fs::write(file, &wrong).unwrap();
    let _ = oak.run(&["task", "ready"]).refused();
    assert_eq!(fs::read_to_string(file).unwrap(), wrong);

    // After the restart, both files change once more.
    world.restart_the_host();
    let blocked = |name: &str, (file, text): &(PathBuf, String)| {
        fs::write(file, text).unwrap();
        let owner = format!("captain-{name}");
        let words = ["task", "ready", "--json", "--owner", &owner];
        waits_for(&world.user(&words).ok().json(), &format!("oil-the-{name}"))
    };
    assert_eq!(blocked("pine", &of_pine).unwrap(), ["reboot"]);
    assert_eq!(blocked("oak", &of_oak), None);
}

/// The entry `reboot` of the task `after-the-start`, and entries that the user
/// writes into the file.
#[track_caller]
fn a_restart_settles_the_entries_before_it(world: &mut World) {
    let blog = world.project("blog");
    let editor = world.open("captain-blog", "captain", &blog.dir);
    add(&editor, "paint-the-door", &[]);
    let file = file_with(world, "paint-the-door");
    let reboot = "    waits_for: [reboot]\n";
    let write = |tasks: &[String]| {
        fs::write(
            &file,
            format!("version: 1\ntracks: []\ntasks:\n{}", tasks.concat()),
        )
        .unwrap();
    };
    // The user adds the entry in an editor, and no command reads it.
    let door = by_hand("paint-the-door", "todo", "", reboot);
    write(std::slice::from_ref(&door));

    // The captain does not run after the restart, so the user reads its file.
    world.restart_the_host();
    let late = ["--waits-for", "reboot", "--owner", "captain-shop"];
    let _ = try_add(|words| world.user(words), "after-the-next-start", &late).ok();
    let words = ["task", "ready", "--json", "--owner", "captain-shop"];
    let ready = world.user(&words).ok().json();
    assert_eq!(waits_for(&ready, "after-the-start"), None);
    let waits = waits_for(&ready, "after-the-next-start");
    assert_eq!(waits.unwrap(), ["reboot"]);

    // An edit that names the entry again keeps its moment.
    let of = |owner: &str, id: &str| {
        let words = ["task", "ready", "--json", "--owner", owner];
        waits_for(&world.user(&words).ok().json(), id)
    };
    let again = ["task", "edit", "after-the-start", "--waits-for", "reboot"];
    let _ = world.user(&[&again[..], &late[2..]].concat()).ok();
    assert_eq!(of("captain-shop", "after-the-start"), None);

    // So does a later change of the file by hand, and only the new entry waits.
    assert_eq!(of("captain-blog", "paint-the-door"), None);
    write(&[door, by_hand("paint-the-wall", "todo", "", reboot)]);
    assert_eq!(of("captain-blog", "paint-the-door"), None);
    let waits = of("captain-blog", "paint-the-wall");
    assert_eq!(waits.unwrap(), ["reboot"]);
}

/// An entry with the id of no item never settles, and a withdrawn script comes
/// back with its id.
#[track_caller]
fn an_entry_waits_for_its_item(world: &World, owner: &Agent) {
    add(owner, "after-nothing", &["--waits-for", "decision:d999"]);
    assert_eq!(
        waits_for(&ready(owner), "after-nothing").unwrap(),
        ["decision:d999"]
    );
    has_no_problem(owner);

    let send = || format!("script:{}", owner.send_script("push-again", &["push"]));
    let entry = send();
    add(owner, "after-the-second-push", &["--waits-for", &entry]);
    let _ = owner.run(&["script", "withdraw", "push-again"]).ok();
    let waits = || waits_for(&ready(owner), "after-the-second-push");
    assert_eq!(waits().unwrap(), [entry.as_str()]);
    assert_eq!(send(), entry);
    assert_eq!(waits().unwrap(), [entry.as_str()]);
    let _ = world.user(&["run", "push-again", "--yes"]).ok();
    assert_eq!(waits(), None);
}

#[track_caller]
fn two_tracks_in_one_worktree(captain: &Agent, login: &Path) {
    // Two tracks in one worktree, one of them with a branch.
    let folder = login.display().to_string();
    let summary = "The words of the login.";
    let words = [
        "track",
        "add",
        "words",
        "--summary",
        summary,
        "--branch",
        "login",
        "--dir",
        &folder,
    ];
    let _ = captain.run(&words).ok();
    add(captain, "draw-the-form", &["--track", "login"]);
    add(captain, "name-the-form", &["--track", "words"]);
    has_no_problem(captain);
}

#[track_caller]
fn a_track_changes_and_goes(world: &World, captain: &Agent, cart: &Path, look: Look) {
    // A track changes, and goes away when it has no open task.
    let folder = cart.display().to_string();
    let _ = captain
        .run(&["track", "edit", "words", "--dir", &folder])
        .ok();
    edits_of_a_track(world, captain, look);
    let ready = ready(captain);
    let mut tracks = ready["tracks"].as_array().unwrap().iter();
    let words = tracks.find(|track| track["id"] == "words").unwrap();
    assert_eq!(words["dir"], folder);
    let _ = captain.run(&["track", "remove", "words"]).refused();
    let cut = ["task", "close", "name-the-form", "--outcome", "cut"];
    let _ = captain.run(&cut).ok();
    let _ = captain.run(&["track", "remove", "words"]).ok();
    has_no_problem(captain);
    // The closed task keeps the name of its track until it opens again.
    assert_eq!(look(captain, "name-the-form")["track"], "words");
}

// VERIFIES tasks:track-is-optional
#[test]
fn a_track_changes_until_it_goes() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let login = shop.worktree("login");
    add(&captain, "fix-a-typo", &[]);
    has_no_problem(&captain);
    add_track(&captain, "login", &login);
    two_tracks_in_one_worktree(&captain, &login);
    a_track_changes_and_goes(&world, &captain, &shop.worktree("cart"), entry);
}

// VERIFIES tasks:track-is-optional
#[test]
#[ignore = "A track is offered and never required: needs `agents-army task start`, `agents-army task show`, and `agents-army task reopen`"]
fn track_is_optional() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let cart = shop.worktree("cart");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_track(&captain, "login", &login);
    add(&captain, "fix-a-typo", &[]);
    let main = shop.dir.display().to_string();
    let worker = start(&world, &captain, "fix-a-typo", &["--dir", &main]);
    assert_eq!(worker.dir(), shop.dir);
    has_no_problem(&captain);

    two_tracks_in_one_worktree(&captain, &login);
    let worker = start(&world, &captain, "draw-the-form", &[]);
    assert_eq!(worker.dir(), login);
    // With no track and no folder, a task starts in the main checkout.
    add(&captain, "fix-a-link", &[]);
    let worker = start(&world, &captain, "fix-a-link", &[]);
    assert_eq!(worker.dir(), shop.dir);

    a_track_changes_and_goes(&world, &captain, &cart, in_both_views);
    let reopen = ["task", "reopen", "name-the-form", "--reason", "A new name."];
    let _ = captain.run(&reopen).ok().error_says("words");
    assert_eq!(
        in_both_views(&captain, "name-the-form")["track"],
        Value::Null
    );
    has_no_problem(&captain);
}

/// An empty value takes the branch away from the track `words`, and the track
/// away from a task. No other field can be empty.
#[track_caller]
fn edits_of_a_track(world: &World, owner: &Agent, look: Look) {
    add(owner, "spell-the-form", &["--track", "words"]);
    assert_eq!(look(owner, "spell-the-form")["track"], "words");
    let _ = owner
        .run(&["task", "edit", "spell-the-form", "--track", ""])
        .ok();
    assert_eq!(look(owner, "spell-the-form")["track"], Value::Null);
    assert_eq!(waits_for(&ready(owner), "spell-the-form"), None);

    let file = file_with(world, "spell-the-form");
    let text = || fs::read_to_string(&file).unwrap();
    assert_eq!(text().matches("branch:").count(), 1, "{}", text());
    let _ = owner.run(&["track", "edit", "words", "--branch", ""]).ok();
    let before = text();
    assert_eq!(before.matches("branch:").count(), 0, "{before}");

    let late = [
        "track",
        "add",
        "late",
        "--summary",
        "Late.",
        "--dir",
        "/tmp",
    ];
    for words in [
        &["track", "edit", "words", "--summary", ""][..],
        &["track", "edit", "words", "--dir", ""],
        &["track", "add", "late", "--summary", "", "--dir", "/tmp"],
        &["track", "add", "late", "--summary", "Late.", "--dir", ""],
        &[&late[..], &["--branch", ""]].concat(),
    ] {
        let output = owner.run(words).ends_with(2);
        assert_eq!(text(), before, "after {output}");
    }
    let without = ["--track", ""];
    let output = try_add(|words| owner.run(words), "late", &without).ends_with(2);
    assert_eq!(text(), before, "after {output}");
}

const OF_CHECKOUT: &str = "The cart, the payment, and the order mail.";
const OF_SEARCH: &str = "The search page and its index.";

#[track_caller]
fn has_no_problem(owner: &Agent) {
    let _ = owner.run(&["task", "validate"]).ok();
    let result = owner.run(&["task", "validate", "--json"]).ok().json();
    assert_eq!(result["problems"], json!([]));
}

#[track_caller]
fn add_domain(owner: &Agent, id: &str, summary: &str) {
    let words = ["domain", "add", id, "--summary", summary];
    let _ = owner.run(&words).ok();
}

/// `task list` prints each domain before the first task: its id, its text, and
/// the number of its open tasks. The JSON holds the same. Both have the order of
/// the file, where a new domain stands at the end.
#[track_caller]
fn shows_domains(run: impl Fn(&[&str]) -> Output, more: &[&str], domains: &[(&str, &str, usize)]) {
    let json = run(&[&["task", "list", "--json"], more].concat());
    let json = json.ok().json();
    let expected: Vec<Value> = domains
        .iter()
        .map(|(id, summary, open)| json!({ "id": id, "summary": summary, "open": open }))
        .collect();
    assert_eq!(json["domains"], json!(expected));

    let output = run(&[&["task", "list"], more].concat()).ok();
    let tasks = json["tasks"].as_array().unwrap();
    // A task can have the id of a domain.
    let is_a_task = |line: &&str| {
        let mut ids = ids(tasks).into_iter();
        ids.any(|id| domains.iter().all(|domain| domain.0 != id) && !places(line, id).is_empty())
    };
    let head: Vec<&str> = output
        .stdout
        .lines()
        .take_while(|line| !is_a_task(line))
        .flat_map(str::split_whitespace)
        .collect();
    let head = head.join(" ");
    assert!(head.starts_with(domains[0].0), "{output}");
    let mut rest = head.as_str();
    for (at, (id, summary, open)) in domains.iter().enumerate() {
        let (before, after) = rest
            .split_once(summary)
            .unwrap_or_else(|| panic!("no text of `{id}` in its place in {output}"));
        assert!(
            !places(before, id).is_empty(),
            "no `{id}` before its text in {output}"
        );
        let next = domains.get(at + 1);
        let next = next.and_then(|(_, text, _)| after.split_once(text));
        let own = next.map_or(after, |(own, _)| own);
        assert!(
            !places(own, &open.to_string()).is_empty(),
            "no {open} for `{id}` in {output}"
        );
        rest = after;
    }
}

/// The number of the open tasks of `checkout`, beside `search` with none.
#[track_caller]
fn counts_the_tasks(captain: &Agent, checkout: usize) {
    let domains = [
        ("checkout", OF_CHECKOUT, checkout),
        ("search", OF_SEARCH, 0),
    ];
    shows_domains(|words| captain.run(words), &[], &domains);
}

// VERIFIES tasks:domain-says-what-belongs
#[test]
fn a_domain_counts_its_open_tasks() {
    let world = World::new();
    let captain = domains_count_their_open_tasks(&world);
    for (id, open) in [("draw-the-cart", 1), ("send-the-mail", 0)] {
        let _ = captain.run(&["task", "close", id, "--outcome", "cut"]).ok();
        counts_the_tasks(&captain, open);
    }
    domain_changes_are_checked_first(&world);
    validate_names_the_problems_of_domains(&world);
}

#[track_caller]
fn domains_count_their_open_tasks(world: &World) -> Agent {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);

    // A file with no domain is valid.
    add(&captain, "fix-a-typo", &[]);
    has_no_problem(&captain);
    let list = captain.run(&["task", "list", "--json"]).ok().json();
    assert_eq!(list["domains"], json!([]));
    assert_eq!(entry(&captain, "fix-a-typo")["domain"], Value::Null);

    // The general sees what belongs to the work of the captain.
    add_domain(&captain, "checkout", OF_CHECKOUT);
    for id in ["draw-the-cart", "send-the-mail"] {
        add(&captain, id, &["--domain", "checkout"]);
    }
    let owner = ["--owner", "captain-shop"];
    let one = [("checkout", OF_CHECKOUT, 2)];
    shows_domains(|words| general.run(words), &owner, &one);
    shows_domains(|words| world.user(words), &owner, &one);
    shows_domains(|words| captain.run(words), &[], &one);

    // A task counts until it is closed.
    add_domain(&captain, "search", OF_SEARCH);
    counts_the_tasks(&captain, 2);
    captain
}

// VERIFIES tasks:domain-says-what-belongs
#[test]
#[ignore = "A domain says which work belongs to it: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn domain_says_what_belongs() {
    let world = World::new();
    let captain = domains_count_their_open_tasks(&world);
    let worker = start(&world, &captain, "draw-the-cart", &[]);
    counts_the_tasks(&captain, 2);
    report(&worker);
    assert_eq!(field(&captain, "draw-the-cart", "status"), "review");
    counts_the_tasks(&captain, 2);
    let _ = captain.run(&["task", "close", "draw-the-cart"]).ok();
    counts_the_tasks(&captain, 1);
    let cut = ["task", "close", "send-the-mail", "--outcome", "cut"];
    let _ = captain.run(&cut).ok();
    counts_the_tasks(&captain, 0);

    the_domain_of_the_task_counts_first(&world);
    domain_changes_are_checked_first(&world);
    validate_names_the_problems_of_domains(&world);
}

/// A task has its own domain, else the one of its track, else none.
#[track_caller]
fn the_domain_of_the_task_counts_first(world: &World) {
    let blog = world.project("blog");
    let captain = world.open("captain-blog", "captain", &blog.dir);
    add_domain(&captain, "checkout", OF_CHECKOUT);
    add_domain(&captain, "search", OF_SEARCH);
    // The ids of a domain, a track, and a task can be the same.
    let folder = blog.worktree("cart").display().to_string();
    let words = ["track", "add", "checkout", "--summary", "The cart."];
    let more = ["--dir", &folder, "--domain", "checkout"];
    let _ = captain.run(&[&words[..], &more].concat()).ok();
    let of_the_track = ["--track", "checkout"];
    add(&captain, "checkout", &of_the_track);
    let own = ["--track", "checkout", "--domain", "search"];
    add(&captain, "index-the-cart", &own);
    add(&captain, "find-a-word", &["--domain", "search"]);
    add(&captain, "fix-a-typo", &[]);
    has_no_problem(&captain);

    let file = file_with(world, "index-the-cart");
    let counts = |expected: [(&str, Option<&str>); 4]| {
        let list = tasks(&captain, &[]);
        assert_eq!(list.len(), 4);
        for (id, domain) in expected {
            let listed = list.iter().find(|task| task["id"] == id).unwrap();
            assert_eq!(listed["domain"], json!(domain), "{listed}");
            let shown = task(&captain, id);
            assert_eq!(shown["domain"], json!(domain), "{shown}");
        }
        for domain in ["checkout", "search"] {
            let mut own: Vec<&str> = expected
                .iter()
                .filter(|(_, of_the_task)| *of_the_task == Some(domain))
                .map(|(id, _)| *id)
                .collect();
            own.sort_unstable();
            let filter = ["--domain", domain];
            assert_eq!(ids(&tasks(&captain, &filter)), own);
        }
        // The track names one, and two tasks have one of their own.
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("domain:").count(), 3, "{text}");
    };
    counts([
        ("checkout", Some("checkout")),
        ("index-the-cart", Some("search")),
        ("find-a-word", Some("search")),
        ("fix-a-typo", None),
    ]);
    let domains = [("checkout", OF_CHECKOUT, 1), ("search", OF_SEARCH, 2)];
    shows_domains(|words| captain.run(words), &[], &domains);
    // A filter changes only the tasks.
    for filter in [
        ["--domain", "search"],
        ["--track", "checkout"],
        ["--status", "closed"],
    ] {
        shows_domains(|words| captain.run(words), &filter, &domains);
    }

    // A new domain of the track counts for its tasks with none of their own.
    let words = ["track", "edit", "checkout", "--domain", "search"];
    let _ = captain.run(&words).ok();
    let words = ["task", "edit", "index-the-cart", "--domain", "checkout"];
    let _ = captain.run(&words).ok();
    counts([
        ("checkout", Some("search")),
        ("index-the-cart", Some("checkout")),
        ("find-a-word", Some("search")),
        ("fix-a-typo", None),
    ]);
    has_no_problem(&captain);

    // The work on a task does not write the domain of its track either.
    report(&start(world, &captain, "checkout", &[]));
    let _ = captain.run(&["task", "close", "checkout"]).ok();
    let words = ["track", "edit", "checkout", "--domain", "checkout"];
    let _ = captain.run(&words).ok();
    counts([
        ("checkout", Some("checkout")),
        ("index-the-cart", Some("checkout")),
        ("find-a-word", Some("search")),
        ("fix-a-typo", None),
    ]);

    // An empty value takes the own domain away, so the one of the track counts,
    // until the track has none too.
    let domain_of = |id: &str| task(&captain, id)["domain"].clone();
    let words = ["track", "edit", "checkout", "--domain", "search"];
    let _ = captain.run(&words).ok();
    for (id, domain) in [
        ("index-the-cart", json!("search")),
        ("find-a-word", Value::Null),
    ] {
        let _ = captain.run(&["task", "edit", id, "--domain", ""]).ok();
        assert_eq!(domain_of(id), domain, "the domain of {id}");
    }
    let words = ["track", "edit", "checkout", "--domain", ""];
    let _ = captain.run(&words).ok();
    assert_eq!(domain_of("index-the-cart"), Value::Null);
    has_no_problem(&captain);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("domain:").count(), 0, "{text}");
}

#[track_caller]
fn domain_changes_are_checked_first(world: &World) {
    let wiki = world.project("wiki");
    let captain = world.open("captain-wiki", "captain", &wiki.dir);
    let folder = wiki.dir.display().to_string();
    add_domain(&captain, "checkout", OF_CHECKOUT);
    add_domain(&captain, "search", OF_SEARCH);
    add_domain(&captain, "mail", "The mail.");
    let track = |id: &str, domain: &str| {
        let words = ["track", "add", id, "--summary", "A part.", "--dir", &folder];
        captain.run(&[&words[..], &["--domain", domain]].concat())
    };
    let _ = track("cart", "checkout").ok();
    add(&captain, "index-it", &["--domain", "search"]);

    let file = file_with(world, "index-it");
    let before = fs::read_to_string(&file).unwrap();
    let unchanged = |output: &Output| {
        assert_eq!(fs::read_to_string(&file).unwrap(), before, "after {output}");
    };
    for words in [
        &["domain", "add", "search", "--summary", "Again."][..],
        &["domain", "edit", "nowhere", "--summary", "The roof."],
        &["domain", "remove", "nowhere"],
        &["track", "edit", "cart", "--domain", "nowhere"],
        &["task", "edit", "index-it", "--domain", "nowhere"],
    ] {
        unchanged(&captain.run(words).failed());
    }
    let words = ["task", "list", "--domain", "nowhere"];
    unchanged(&captain.run(&words).refused());
    // A value is missing, or no command accepts it.
    for words in [
        &["domain", "add", "roof"][..],
        &["domain", "add", "roof", "--summary", ""],
        &["domain", "add", "Big Roof", "--summary", "The roof."],
        &["domain", "edit", "search", "--summary", ""],
    ] {
        unchanged(&captain.run(words).ends_with(2));
    }
    unchanged(&track("roof", "").ends_with(2));
    let none = ["--domain", ""];
    unchanged(&try_add(|words| captain.run(words), "roof", &none).ends_with(2));
    unchanged(&track("roof", "nowhere").failed());
    let unknown = ["--domain", "nowhere"];
    unchanged(&try_add(|words| captain.run(words), "roof", &unknown).failed());
    // The track `cart` has no task, and only a task names `search`.
    for named in ["checkout", "search"] {
        unchanged(&captain.run(&["domain", "remove", named]).refused());
    }

    let text = "The search page, its index, and its speed.";
    let words = ["domain", "edit", "search", "--summary", text];
    let _ = captain.run(&words).ok();
    let _ = captain.run(&["domain", "remove", "mail"]).ok();
    let domains = [("checkout", OF_CHECKOUT, 0), ("search", text, 1)];
    shows_domains(|words| captain.run(words), &[], &domains);

    // A closed task still names its domain.
    let cut = ["task", "close", "index-it", "--outcome", "cut"];
    let _ = captain.run(&cut).ok();
    let _ = captain.run(&["domain", "remove", "search"]).refused();
    let _ = captain.run(&["track", "remove", "cart"]).ok();
    let _ = captain.run(&["domain", "remove", "checkout"]).ok();
    shows_domains(|words| captain.run(words), &[], &[("search", text, 0)]);
}

#[track_caller]
fn validate_names_the_problems_of_domains(world: &World) {
    let tea = world.project("tea");
    let captain = world.open("captain-tea", "captain", &tea.dir);
    add(&captain, "boil-the-water", &[]);
    let file = file_with(world, "boil-the-water");
    let path = file.display().to_string();
    let domain = |id: &str| format!("  - id: {id}\n    summary: \"A part.\"\n");
    let track = |domain: &str| {
        let dir = tea.dir.display();
        let track = "tracks:\n  - id: pots\n    summary: \"The pots.\"\n";
        format!("{track}    domain: {domain}\n    dir: {dir}\n")
    };
    let of_a_task = |domain: &str| {
        let domain = format!("    domain: {domain}\n");
        "tasks:\n".to_owned() + &by_hand("boil-the-water", "todo", "", &domain)
    };
    let write = |parts: &[String]| {
        let text = format!("version: 1\n{}", parts.concat());
        fs::write(&file, &text).unwrap();
        text
    };

    let kettle = "domains:\n".to_owned() + &domain("kettle");
    let twice = kettle.clone() + &domain("leaves") + &domain("kettle");
    // The parts of the file, the word of the problem, and the entries that can
    // hold it: each one starts at a text and has at most eight lines.
    for (parts, word, starts) in [
        (
            [twice, track("leaves"), of_a_task("kettle")],
            "kettle",
            &[("id: kettle", 0), ("id: kettle", 1)][..],
        ),
        (
            [kettle.clone(), track("nowhere"), of_a_task("kettle")],
            "nowhere",
            &[("id: pots", 0)],
        ),
        (
            [kettle.clone(), track("kettle"), of_a_task("nowhere")],
            "nowhere",
            &[("id: boil-the-water", 0)],
        ),
    ] {
        let text = write(&parts);
        let output = captain.run(&["task", "validate"]).refused();
        let json = captain.run(&["task", "validate", "--json"]).refused();
        let problems = json.json()["problems"].clone();
        assert_eq!(problems.as_array().unwrap().len(), 1, "{problems}");
        let problem = &problems[0];
        assert_eq!(problem["file"], path, "{problem}");
        assert!(
            problem["text"].as_str().unwrap().contains(word),
            "{problem}"
        );
        let line = problem["line"].as_u64().unwrap();
        let fits = |(part, nth): &(&str, usize)| {
            let start = line_with(&text, part, *nth);
            (start..start + 8).contains(&line)
        };
        assert!(starts.iter().any(fits), "{problem} for {text}");
        assert_eq!(output.stdout.lines().count(), 1, "{output}");
        assert!(output.stdout.contains(word), "{output}");
    }

    let no_tracks = "tracks: []\n".to_owned();
    let task = "tasks:\n".to_owned() + &by_hand("boil-the-water", "todo", "", "");
    for parts in [
        vec![kettle, track("kettle"), of_a_task("kettle")],
        vec!["domains: []\n".to_owned(), no_tracks.clone(), task.clone()],
        vec![no_tracks, task],
    ] {
        write(&parts);
        has_no_problem(&captain);
    }

    // The list keeps the order of the file, and not the one of the ids. A new
    // domain comes last.
    let mut domains = vec![
        ("leaves", "All leaves.", 0),
        ("kettle", "The kettle.", 0),
        ("sugar", "The sugar.", 0),
        ("cups", "Each cup.", 1),
    ];
    let entries: Vec<String> = domains
        .iter()
        .map(|(id, summary, _)| format!("  - id: {id}\n    summary: \"{summary}\"\n"))
        .collect();
    let of_the_file = "domains:\n".to_owned() + &entries.concat();
    write(&[of_the_file, track("kettle"), of_a_task("cups")]);
    shows_domains(|words| captain.run(words), &[], &domains);
    add_domain(&captain, "biscuits", "The biscuits.");
    domains.push(("biscuits", "The biscuits.", 0));
    shows_domains(|words| captain.run(words), &[], &domains);
}

// VERIFIES tasks:worker-stays-in-its-track
#[test]
#[ignore = "A worker keeps its track by default: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn worker_stays_in_its_track() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_track(&captain, "login", &login);
    for id in [
        "the-form",
        "the-button",
        "the-text",
        "the-color",
        "the-link",
        "the-shade",
        "the-shape",
        "the-size",
    ] {
        add(&captain, id, &["--track", "login"]);
    }
    let worker = start(&world, &captain, "the-form", &[]);
    report(&worker);
    let _ = captain.run(&["task", "close", "the-form"]).ok();
    let before = world.soldier_names();

    let _ = captain.run(&["task", "start", "the-button"]).ok();
    let message = worker.wait_for_message("Do the-button.");
    assert!(message.contains("the-button works."), "{message}");
    let me = worker.run(&["whoami", "--json"]).ok().json();
    let order = me["order"].as_str().unwrap_or_default();
    assert!(order.contains("Do the-button."), "{me}");
    assert!(order.contains("the-button works."), "{me}");
    assert!(!order.contains("Do the-form."), "the first brief in {me}");
    assert_eq!(world.soldier_names(), before);
    assert_eq!(world.agents().len(), 2);
    let name = worker.soldier().unwrap();
    assert_eq!(field(&captain, "the-button", "soldier"), name);
    assert_eq!(field(&captain, "the-button", "status"), "doing");
    assert_eq!(world.soldier(name)["task"], "the-button");

    // A task in review does not hold the worker.
    report(&worker);
    let _ = captain.run(&["task", "start", "the-text"]).ok();
    let _ = worker.wait_for_message("Do the-text.");
    assert_eq!(world.soldier_names(), before);

    // The option gives the task to another worker, also beside a free one.
    report(&worker);
    let other = start(&world, &captain, "the-color", &["--new-worker"]);
    assert_ne!(other.pid(), worker.pid());
    assert_eq!(other.dir(), login);
    assert_eq!(world.soldier_names().len(), before.len() + 1);

    // Of two free workers, the one that got a task of the track last gets the
    // next one: first the newer one, and then the older one.
    report(&other);
    let gives = |id: &str, to: &Agent| {
        let _ = captain.run(&["task", "start", id]).ok();
        let _ = to.wait_for_message(&format!("Do {id}."));
        assert_eq!(field(&captain, id, "soldier"), to.soldier().unwrap());
    };
    gives("the-shade", &other);
    gives("the-shape", &worker);
    report(&worker);
    report(&other);
    gives("the-size", &worker);
    report(&worker);

    // A worker that ended takes no task.
    for ended in [&worker, &other] {
        ended.kill();
        world.wait_for_soldier(ended.soldier().unwrap(), "state", "ended");
    }
    let third = start(&world, &captain, "the-link", &[]);
    assert!(third.first_message().contains("Do the-link."));
}

/// A path that a task of two tracks names.
const SHARED: &str = "src/http/mod.rs";

fn track_of(id: &str, dir: &str, worker: Option<&str>, ready: &[&str]) -> Value {
    json!({ "id": id, "dir": dir, "worker": worker, "ready": ready })
}

#[track_caller]
fn shows_the_tracks(now: &Value, expected: &[Value]) {
    let tracks = now["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), expected.len(), "{now}");
    for track in expected {
        assert!(tracks.contains(track), "no {track} in {now}");
    }
    assert_eq!(now["no_track"], json!(["fix-a-typo"]), "{now}");
    let paths = now["shared_paths"].as_array().unwrap();
    assert_eq!(paths.len(), 1, "{now}");
    assert_eq!(paths[0]["path"], SHARED);
    let tracks = paths[0]["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 2, "{now}");
    assert!(tracks.contains(&json!("login")), "{now}");
    assert!(tracks.contains(&json!("search")), "{now}");
}

/// The lines that name the shared path with both tracks.
fn warnings(output: &Output) -> usize {
    let text = output.text();
    let both = |line: &&str| {
        line.contains(SHARED)
            && !places(line, "login").is_empty()
            && !places(line, "search").is_empty()
    };
    text.lines().filter(both).count()
}

// VERIFIES tasks:ready-tasks-by-track
#[test]
fn each_track_shows_its_ready_tasks() {
    let world = World::new();
    let _ = tracks_show_their_ready_tasks(&world);
}

#[track_caller]
fn tracks_show_their_ready_tasks(world: &World) -> (Agent, String, Vec<Value>) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let folders = ["login", "search", "docs"].map(|track| {
        let dir = shop.worktree(track);
        add_track(&captain, track, &dir);
        dir.display().to_string()
    });
    add(&captain, "fix-a-typo", &[]);
    add(
        &captain,
        "send-a-link",
        &["--track", "login", "--touches", SHARED],
    );
    add(
        &captain,
        "find-a-word",
        &["--track", "search", "--touches", SHARED],
    );
    let own = ["--track", "docs", "--touches", "docs/start.md"];
    add(&captain, "write-a-page", &own);
    // The second task of `login`, after the tasks of the other tracks.
    add(&captain, "send-a-mail", &["--track", "login"]);

    let [login, search, docs] = &folders;
    let expected = vec![
        track_of("login", login, None, &["send-a-link", "send-a-mail"]),
        track_of("search", search, None, &["find-a-word"]),
        track_of("docs", docs, None, &["write-a-page"]),
    ];
    shows_the_tracks(&ready(&captain), &expected);
    let output = captain.run(&["task", "ready"]).ok();
    let place = |word: &str| {
        let place = output.stdout.find(word);
        place.unwrap_or_else(|| panic!("no `{word}` in {output}"))
    };
    // The tasks of a track stand together, with the worktree of this track.
    let mut parts = [
        (login, &["send-a-link", "send-a-mail"][..]),
        (search, &["find-a-word"]),
        (docs, &["write-a-page"]),
    ]
    .map(|(folder, tasks)| {
        let mut places: Vec<usize> = tasks.iter().map(|task| place(task)).collect();
        places.push(place(folder.rsplit('/').next().unwrap()));
        places.sort_unstable();
        (places[0], places[places.len() - 1])
    });
    parts.sort_unstable();
    assert!(parts[0].1 < parts[1].0, "{output}");
    assert!(parts[1].1 < parts[2].0, "{output}");
    assert!(parts[2].1 < place("fix-a-typo"), "{output}");
    assert_eq!(warnings(&output), 1, "{output}");
    (captain, login.clone(), expected)
}

// VERIFIES tasks:ready-tasks-by-track
#[test]
#[ignore = "The ready tasks show by track: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn ready_tasks_by_track() {
    let world = World::new();
    let (captain, login, mut expected) = tracks_show_their_ready_tasks(&world);
    // The task of `login` runs, and the next one of the track is ready.
    add(&captain, "send-a-code", &["--track", "login"]);
    let worker = start(&world, &captain, "send-a-link", &[]);
    let name = worker.soldier().unwrap();
    expected[0] = track_of("login", &login, Some(name), &["send-a-mail", "send-a-code"]);
    shows_the_tracks(&ready(&captain), &expected);
    let output = captain.run(&["task", "ready"]).ok().says(name);
    assert_eq!(warnings(&output), 1, "{output}");
    the_worker_of_a_track(&world, &captain, &worker);
}

/// The worker of the track `login` is the one that gets its next task, else the
/// one that got a task of it last. A path of a task in `review` warns nobody.
#[track_caller]
fn the_worker_of_a_track(world: &World, owner: &Agent, first: &Agent) {
    let of_login = |expected: Option<&Agent>| {
        let now = ready(owner);
        let tracks = now["tracks"].as_array().unwrap();
        let login = tracks.iter().find(|track| track["id"] == "login");
        let name = expected.map(|agent| agent.soldier().unwrap());
        assert_eq!(login.unwrap()["worker"], json!(name), "{now}");
        now
    };
    let second = start(world, owner, "send-a-mail", &["--new-worker"]);
    of_login(Some(&second));
    report(first);
    let now = of_login(Some(first));
    assert_eq!(now["shared_paths"], json!([]), "{now}");
    for (ended, next) in [(first, Some(&second)), (&second, None)] {
        ended.kill();
        world.wait_for_soldier(ended.soldier().unwrap(), "state", "ended");
        of_login(next);
    }
}

/// Both forms of the list keep the tasks of one status together. The result is
/// the text.
#[track_caller]
fn goes_from_status_to_status(captain: &Agent, all: &Vec<Value>, count: usize) -> String {
    let text = captain.run(&["task", "list"]).ok().stdout;
    let mut in_the_text = all.clone();
    in_the_text.sort_by_key(|task| {
        let id = task["id"].as_str().unwrap();
        let line = text.lines().position(|line| !places(line, id).is_empty());
        line.unwrap_or_else(|| panic!("no `{id}` in {text}"))
    });
    for order in [all, &in_the_text] {
        let mut statuses: Vec<&str> = order
            .iter()
            .map(|task| task["status"].as_str().unwrap())
            .collect();
        statuses.dedup();
        assert_eq!(statuses.len(), count, "{statuses:?} in {text}");
        for status in statuses {
            assert!(text.contains(status), "no `{status}` in {text}");
        }
    }
    text
}

#[track_caller]
fn says_what_gamma_waits_for(all: &[Value], text: &str) {
    let gamma = all.iter().find(|task| task["id"] == "gamma").unwrap();
    assert_eq!(gamma["ready"], false);
    assert_eq!(gamma["blocked_by"], json!(["alpha"]));
    let line = lines_of(text, "gamma").join("\n");
    assert!(line.contains("alpha"), "{text}");
}

// VERIFIES tasks:list-shows-by-status
#[test]
fn the_list_groups_open_and_closed_tasks() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_track(&captain, "login", &shop.worktree("login"));
    add(&captain, "alpha", &[]);
    add(&captain, "kappa", &["--track", "login"]);
    add(&captain, "bravo", &["--track", "login"]);
    add(&captain, "gamma", &["--depends-on", "alpha"]);
    let _ = captain
        .run(&["task", "close", "kappa", "--outcome", "cut"])
        .ok();
    let all = tasks(&captain, &[]);
    assert_eq!(all.len(), 4);
    let text = goes_from_status_to_status(&captain, &all, 2);
    says_what_gamma_waits_for(&all, &text);
    let of_the_track = tasks(&captain, &["--track", "login"]);
    assert_eq!(ids(&of_the_track), ["bravo", "kappa"]);
    let closed = tasks(&captain, &["--status", "closed"]);
    assert_eq!(ids(&closed), ["kappa"]);
    let _ = captain
        .run(&["task", "list", "--track", "nowhere"])
        .refused()
        .says("nowhere");
}

// VERIFIES tasks:list-shows-by-status
#[test]
#[ignore = "The list shows the tasks by status: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn list_shows_by_status() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_track(&captain, "login", &shop.worktree("login"));
    add(&captain, "alpha", &[]);
    add(&captain, "bravo", &["--track", "login"]);
    add(&captain, "delta", &[]);
    add(&captain, "gamma", &["--depends-on", "alpha"]);
    add(&captain, "kappa", &["--track", "login"]);
    add(&captain, "sigma", &[]);
    for id in ["bravo", "sigma"] {
        report(&start(&world, &captain, id, &[]));
    }
    let _ = start(&world, &captain, "delta", &[]);
    let _ = captain
        .run(&["task", "close", "kappa", "--outcome", "cut"])
        .ok();

    let words = ["task", "list", "--status", "review"];
    let review = captain.run(&words).ok();
    for (id, worker) in [("bravo", "worker-bravo"), ("sigma", "worker-sigma")] {
        let lines = lines_of(&review.stdout, id).join("\n");
        assert!(lines.contains(worker), "{review}");
    }
    for id in ["alpha", "delta", "gamma", "kappa"] {
        let _ = review.clone().never_says(id);
    }
    let review = tasks(&captain, &["--status", "review"]);
    assert_eq!(ids(&review), ["bravo", "sigma"]);
    assert_eq!(
        review[0]["soldier"],
        format!("worker-{}", review[0]["id"].as_str().unwrap())
    );

    // The whole list goes from one status to the next one, in both forms.
    let all = tasks(&captain, &[]);
    assert_eq!(all.len(), 6);
    let text = goes_from_status_to_status(&captain, &all, 4);
    says_what_gamma_waits_for(&all, &text);
    let line = lines_of(&text, "bravo").join("\n");
    assert!(
        line.contains("login") && line.contains("worker-bravo"),
        "{text}"
    );

    let of_the_track = tasks(&captain, &["--track", "login"]);
    assert_eq!(ids(&of_the_track), ["bravo", "kappa"]);
    let two = ["--status", "doing", "--status", "closed"];
    assert_eq!(ids(&tasks(&captain, &two)), ["delta", "kappa"]);
    let _ = captain
        .run(&["task", "list", "--track", "nowhere"])
        .refused()
        .says("nowhere");
}

// VERIFIES tasks:start-is-atomic
#[test]
#[ignore = "A start takes one task once: needs `agents-army task start`, `agents-army task show`, and the failure of an opening whose agent ends at once"]
fn start_is_atomic() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "add-login", &["--note", "The old form was red."]);
    let words = ["task", "start", "add-login"];
    let both = [captain.start(&words, ""), captain.start(&words, "")];
    let mut ends = both.map(|call| call.wait());
    ends.sort_by_key(|end| end.code);
    let [first, second] = ends;
    let _ = first.ok();
    let _ = second.refused().says("worker-add-login");
    let mut names = world.soldier_names();
    names.sort_unstable();
    assert_eq!(names, ["captain-shop", "worker-add-login"]);
    assert_eq!(world.agents().len(), 2);

    let worker = world.agent("worker-add-login");
    let brief = worker.first_message();
    assert!(brief.contains("Do add-login."), "{brief}");
    assert!(brief.contains("add-login works."), "{brief}");
    assert!(brief.contains("The old form was red."), "{brief}");
    let started = task(&captain, "add-login");
    assert_eq!(started["status"], "doing");
    assert_eq!(started["soldier"], "worker-add-login");
    assert_eq!(started["dir"], shop.dir.display().to_string());
    assert_eq!(world.soldier("worker-add-login")["task"], "add-login");

    // A soldier that does not open leaves nothing of the step behind.
    add(&captain, "add-logout", &[]);
    let before = task(&captain, "add-logout");
    world.program_fails("claude", "Please log in");
    let _ = captain.run(&["task", "start", "add-logout"]).refused();
    assert_eq!(task(&captain, "add-logout"), before);
    assert_eq!(before["status"], "todo");
    assert_eq!(world.soldier_names().len(), 2);
    world.program_works("claude");
    let worker = start(&world, &captain, "add-logout", &[]);
    assert_eq!(worker.soldier(), Some("worker-add-logout"));
}

// VERIFIES tasks:start-refuses-an-overlap
#[test]
#[ignore = "Two running tasks never change one file in one worktree: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn start_refuses_an_overlap() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_track(&captain, "limits", &shop.worktree("limits"));
    add_track(&captain, "search", &shop.worktree("search"));
    let path = "src/http/limit.rs";
    let in_limits = ["--track", "limits", "--touches", path];
    add(&captain, "limit-search", &in_limits);
    let more = [&in_limits[..], &["--touches", "src/login.rs"]].concat();
    add(&captain, "limit-login", &more);
    add(
        &captain,
        "limit-mails",
        &["--track", "limits", "--touches", "src/mail.rs"],
    );
    add(
        &captain,
        "limit-words",
        &["--track", "search", "--touches", path],
    );
    let nothing = ["--touches", ""];
    let _ = try_add(|words| captain.run(words), "limit-nothing", &nothing).ends_with(2);
    let _ = captain.run(&["task", "show", "limit-nothing"]).refused();
    let worker = start(&world, &captain, "limit-search", &[]);
    let before = world.soldier_names();

    let again = ["task", "start", "limit-login", "--new-worker"];
    let _ = captain
        .run(&again)
        .refused()
        .says("limit-search")
        .says(path);
    assert_eq!(world.soldier_names(), before);
    assert_eq!(world.agents().len(), 2);
    assert_eq!(field(&captain, "limit-login", "status"), "todo");

    // The worktree counts, and not the track.
    let limits = shop.dir.with_file_name("shop@limits");
    add_track(&captain, "forms", &limits);
    let in_forms = ["--track", "forms", "--touches", path];
    add(&captain, "limit-forms", &in_forms);
    add(&captain, "limit-colors", &["--touches", path]);
    let limits = limits.display().to_string();
    for words in [
        &["task", "start", "limit-forms"][..],
        &["task", "start", "limit-colors", "--dir", &limits],
    ] {
        let _ = captain.run(words).refused().says("limit-search").says(path);
        assert_eq!(world.soldier_names(), before);
        assert_eq!(field(&captain, words[2], "status"), "todo");
    }

    // Another file there and the same file in another worktree fit.
    let _ = start(&world, &captain, "limit-mails", &["--new-worker"]);
    let _ = start(&world, &captain, "limit-words", &[]);

    report(&worker);
    let login = start(&world, &captain, "limit-login", &["--new-worker"]);
    two_forms_are_one_path(&world, &captain, &shop, &login);
}

/// The worker changes `src/http/limit.rs` in the worktree of `limits`.
#[track_caller]
fn two_forms_are_one_path(world: &World, owner: &Agent, shop: &Project, worker: &Agent) {
    let before = world.soldier_names();
    let overlaps = |words: &[&str]| {
        let _ = owner.run(words).refused().says("limit-login");
        assert_eq!(world.soldier_names(), before);
    };
    for (id, path) in [
        ("limit-dots", "./src/http/limit.rs"),
        ("limit-slashes", "src//http/limit.rs"),
        ("limit-parents", "src/x/../http/limit.rs"),
    ] {
        add(owner, id, &["--track", "limits", "--touches", path]);
        assert_eq!(task(owner, id)["touches"], json!([path]));
        overlaps(&["task", "start", id, "--new-worker"]);
    }
    // The owner works in the main checkout, beside this worktree.
    overlaps(&["task", "start", "limit-colors", "--dir", "../shop@limits"]);

    // `~` stands for the home of the user in a file that a person edits.
    let file = file_with(world, "limit-forms");
    let mut text = fs::read_to_string(&file).unwrap();
    let limits = worker.dir().display().to_string();
    let track = text.find("id: forms").unwrap();
    let place = track + text[track..].find(&limits).unwrap();
    assert_eq!(shop.dir, world.path("~/Projects/shop"));
    text.replace_range(place..place + limits.len(), "~/Projects/shop@limits");
    fs::write(&file, &text).unwrap();
    has_no_problem(owner);
    overlaps(&["task", "start", "limit-forms"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);

    let words = ["track", "add", "near", "--dir", "../shop@search"];
    let _ = owner
        .run(&[&words[..], &["--summary", "The search."]].concat())
        .ok();
    let text = fs::read_to_string(&file).unwrap();
    let track = &text[text.find("id: near").unwrap()..];
    let dir = track
        .lines()
        .find_map(|line| line.trim().strip_prefix("dir:"));
    let dir = dir.unwrap().trim().trim_matches(['"', '\'']);
    assert!(Path::new(dir).is_absolute(), "{track}");
    let search = shop.dir.with_file_name("shop@search");
    assert_eq!(fs::canonicalize(dir).unwrap(), search);
}

// VERIFIES tasks:report-moves-to-review
#[test]
#[ignore = "A report of the worker sets the review: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn report_moves_to_review() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "limit-search", &[]);
    let worker = start(&world, &captain, "limit-search", &[]);
    let result = "The limit is 20 calls.\n\nThe tests of the limit pass.\n";
    let words = ["task", "report", "--result", "-"];
    let _ = worker.run_with_stdin(&words, result).ok();

    let reported = task(&captain, "limit-search");
    assert_eq!(reported["status"], "review");
    let kept = reported["report"].to_string();
    let message = captain.wait_for_message("The limit is 20 calls.");
    let shown = captain.run(&["task", "show", "limit-search"]).ok().stdout;
    for text in [&kept, &message, &shown] {
        assert!(text.contains("The limit is 20 calls."), "{text}");
        assert!(text.contains("The tests of the limit pass."), "{text}");
    }
    assert!(message.contains("limit-search"), "{message}");

    // Neither the end of the turn nor the end of the worker tells it again.
    worker.start_turn("Thank you.");
    worker.end_turn();
    never_within(Duration::from_secs(1), "a second message", || {
        let messages = captain.messages();
        let about = messages.iter().filter(|text| text.contains("limit-search"));
        (about.count() > 1).then_some(())
    });
    assert_eq!(field(&captain, "limit-search", "status"), "review");
}

// VERIFIES tasks:only-the-owner-closes
#[test]
#[ignore = "Only the owner closes a task: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn only_the_owner_closes() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "limit-search", &[]);
    let worker = start(&world, &captain, "limit-search", &[]);
    let close = ["task", "close", "limit-search", "--outcome", "done"];
    let refuses = |status: &str| {
        let _ = worker.run(&close).refused().says("agents-army task report");
        assert_eq!(field(&captain, "limit-search", "status"), status);
    };
    refuses("doing");
    report(&worker);
    refuses("review");

    let _ = captain.run(&close).ok();
    let closed = task(&captain, "limit-search");
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["outcome"], "done");
    times::is_utc(&closed["closed_at"]);
}

/// Each command that the table does not hold for the status of `the-task` is
/// refused, names the status, and writes nothing. A removal, and a return while
/// the worker runs, are refused for another reason than the table.
#[track_caller]
fn refuses_each(world: &World, owner: &Agent, status: &str, commands: &[&[&str]], look: Look) {
    let file = file_with(world, "the-task");
    let before = (fs::read_to_string(&file).unwrap(), look(owner, "the-task"));
    assert_eq!(before.1["status"], status);
    for words in commands {
        let output = owner.run(words).refused();
        let without_the_name = output.text().replace("the-task", "");
        let by_the_table = words[1] != "remove" && (words[1], status) != ("return", "doing");
        assert!(
            !by_the_table || without_the_name.contains(status),
            "{output}"
        );
        let after = (fs::read_to_string(&file).unwrap(), look(owner, "the-task"));
        assert_eq!(after, before, "after {output}");
    }
}

const START_IT: &[&str] = &["task", "start", "the-task"];
const GIVE_BACK: &[&str] = &[
    "task",
    "return",
    "the-task",
    "--reason",
    "The form is cold.",
];
const DONE: &[&str] = &["task", "close", "the-task", "--outcome", "done"];
const CUT: &[&str] = &["task", "close", "the-task", "--outcome", "cut"];
const REOPEN: &[&str] = &[
    "task",
    "reopen",
    "the-task",
    "--reason",
    "A part is missing.",
];
const REMOVE: &[&str] = &["task", "remove", "the-task"];

// VERIFIES tasks:status-changes-follow-the-table
#[test]
fn a_task_with_no_worker_follows_the_table() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "the-task", &[]);
    refuses_each(&world, &captain, "todo", &[DONE], entry);

    // A task that another one needs stays.
    add(&captain, "the-next-one", &["--depends-on", "the-task"]);
    let _ = captain.run(REMOVE).refused().says("the-next-one");
    let _ = captain.run(&["task", "remove", "the-next-one"]).ok();
    assert_eq!(ids(&tasks(&captain, &[])), ["the-task"]);
    let _ = captain.run(CUT).ok();
    refuses_each(&world, &captain, "closed", &[DONE, CUT, REMOVE], entry);
}

// VERIFIES tasks:status-changes-follow-the-table
#[test]
#[ignore = "A status changes only along the table: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, `agents-army task return`, `agents-army retire`, `agents-army prune`, and `agents-army task reopen`"]
fn status_changes_follow_the_table() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let status = |status: &str| assert_eq!(field(&captain, "the-task", "status"), status);
    add(&captain, "the-task", &[]);
    refuses_each(
        &world,
        &captain,
        "todo",
        &[DONE, GIVE_BACK, REOPEN],
        in_both_views,
    );

    let worker = start(&world, &captain, "the-task", &[]);
    // The scenario: a task in `doing` closes as `done`. The worker runs, so no
    // return works either.
    let not_now = [DONE, CUT, START_IT, GIVE_BACK, REOPEN, REMOVE];
    refuses_each(&world, &captain, "doing", &not_now, in_both_views);

    report(&worker);
    refuses_each(
        &world,
        &captain,
        "review",
        &[START_IT, REOPEN, REMOVE],
        in_both_views,
    );
    let again = ["task", "report", "--result", "It still works."];
    let _ = worker.run(&again).refused().says("review");
    let _ = captain.run(GIVE_BACK).ok();
    status("doing");
    let _ = worker.wait_for_message("The form is cold.");
    report(&worker);
    let _ = captain.run(DONE).ok();
    let not_now = [START_IT, DONE, CUT, GIVE_BACK, REMOVE];
    refuses_each(&world, &captain, "closed", &not_now, in_both_views);
    let _ = captain.run(REOPEN).ok();
    status("todo");

    // The worker ended, so its task is free again.
    let worker = start(&world, &captain, "the-task", &[]);
    let name = worker.soldier().unwrap().to_owned();
    worker.kill();
    world.wait_for_soldier(&name, "state", "ended");
    let _ = captain.run(GIVE_BACK).ok();
    status("todo");
    let _ = world.user(&["prune"]).ok();

    // The program archives the worker, by both commands.
    for prune in [false, true] {
        let worker = start(&world, &captain, "the-task", &[]);
        let name = worker.soldier().unwrap().to_owned();
        if prune {
            worker.kill();
            world.wait_for_soldier(&name, "state", "ended");
            let _ = world.user(&["prune"]).ok();
        } else {
            let _ = captain.run(&["retire", &name, "--now"]).ok();
        }
        status("todo");
    }

    // A task that another one needs stays.
    add(&captain, "the-next-one", &["--depends-on", "the-task"]);
    let _ = captain.run(REMOVE).refused().says("the-next-one");
    status("todo");
    let _ = captain.run(&["task", "remove", "the-next-one"]).ok();
    let _ = captain.run(CUT).ok();
    status("closed");
    let _ = captain.run(REOPEN).ok();

    // A task in `review` can be cut too.
    report(&start(&world, &captain, "the-task", &[]));
    status("review");
    let _ = captain.run(CUT).ok();
    status("closed");
    let _ = captain.run(REOPEN).ok();
    let _ = captain.run(REMOVE).ok();
    assert!(tasks(&captain, &[]).is_empty());
}

// VERIFIES tasks:reshaped-names-its-successor
#[test]
fn a_successor_takes_the_dependencies() {
    let world = World::new();
    let captain = the_successor_is_named_first(&world);
    let needs = &entry(&captain, "add-login")["depends_on"];
    assert_eq!(*needs, json!(["use-the-keyring"]));
}

#[track_caller]
fn the_successor_is_named_first(world: &World) -> Agent {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "draw-the-form", &[]);
    add(&captain, "store-the-tokens", &[]);
    add(&captain, "use-the-keyring", &[]);
    add(&captain, "add-login", &["--depends-on", "store-the-tokens"]);
    let two = [
        "--depends-on",
        "draw-the-form",
        "--depends-on",
        "store-the-tokens",
    ];
    add(&captain, "add-logout", &two);
    let before = tasks(&captain, &[]);

    let close = ["task", "close", "store-the-tokens", "--outcome", "reshaped"];
    let _ = captain.run(&close).ends_with(2);
    assert_eq!(tasks(&captain, &[]), before);

    let _ = captain
        .run(&[&close[..], &["--successor", "use-the-keyring"]].concat())
        .ok();
    captain
}

// VERIFIES tasks:reshaped-names-its-successor
#[test]
#[ignore = "A reshaped task names its successor: needs `agents-army task show`"]
fn reshaped_names_its_successor() {
    let world = World::new();
    let captain = the_successor_is_named_first(&world);
    let closed = task(&captain, "store-the-tokens");
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["outcome"], "reshaped");
    assert_eq!(closed["successor"], "use-the-keyring");
    let needs = |id: &str| task(&captain, id)["depends_on"].clone();
    assert_eq!(needs("add-login"), json!(["use-the-keyring"]));
    let mut both: Vec<String> = serde_json::from_value(needs("add-logout")).unwrap();
    both.sort_unstable();
    assert_eq!(both, ["draw-the-form", "use-the-keyring"]);
}

const TWO_LINES: &str = "The first line.\n\nThe last line.";

/// A new task `add-login` with these texts, where `-` is stdin.
fn login_with(order: &'static str, done: &'static str, note: &'static str) -> Vec<&'static str> {
    let more = ["--order", order, "--done-when", done, "--note", note];
    let words = ["task", "add", "add-login", "--summary", "A part."];
    [&words[..], &more].concat()
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn one_text_of_a_task_comes_from_stdin() {
    let world = World::new();
    let _ = a_task_takes_one_text_from_stdin(&world);
}

#[track_caller]
fn a_task_takes_one_text_from_stdin(world: &World) -> Agent {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // Stdin holds one text.
    for two in [
        login_with("-", "-", "A note."),
        login_with("Do it.", "-", "-"),
    ] {
        let _ = captain.run_with_stdin(&two, TWO_LINES).ends_with(2);
    }
    assert!(tasks(&captain, &[]).is_empty());
    for (words, field) in [
        (login_with("-", "It works.", "A note."), "order"),
        (login_with("Do it.", "-", "A note."), "done_when"),
        (login_with("Do it.", "It works.", "-"), "note"),
    ] {
        let _ = captain.run_with_stdin(&words, TWO_LINES).ok();
        let task = entry(&captain, "add-login");
        assert_eq!(
            task[field].as_str().map(str::trim_end),
            Some(TWO_LINES),
            "{task}"
        );
        let _ = captain.run(&["task", "remove", "add-login"]).ok();
    }
    captain
}

// VERIFIES tasks:writes-are-checked-first
#[test]
#[ignore = "A change is checked before it is written: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, and `agents-army task return`"]
fn one_text_comes_from_stdin() {
    let world = World::new();
    let captain = a_task_takes_one_text_from_stdin(&world);
    // The worker gets the whole reason of a return.
    add(&captain, "add-door", &[]);
    let worker = start(&world, &captain, "add-door", &[]);
    report(&worker);
    let back = ["task", "return", "add-door", "--reason", "-"];
    let _ = captain.run_with_stdin(&back, TWO_LINES).ok();
    let message = worker.wait_for_message("The first line.");
    assert!(message.contains("The last line."), "{message}");
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_wrong_write_changes_nothing() {
    let world = World::new();
    let _ = wrong_writes_change_nothing(&world);
}

#[track_caller]
fn wrong_writes_change_nothing(world: &World) -> (Agent, PathBuf, String) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "north", &[]);
    add(&captain, "south", &["--depends-on", "north"]);
    let file = file_with(world, "south");
    let before = fs::read_to_string(&file).unwrap();
    let unchanged = |output: &Output| {
        assert_eq!(fs::read_to_string(&file).unwrap(), before, "after {output}");
    };

    let circle = ["task", "edit", "north", "--depends-on", "south"];
    let output = captain.run(&circle).refused();
    unchanged(&output);
    let text = output.text();
    let mut rest = text.as_str();
    for id in ["north", "south", "north"] {
        let place = rest.find(id);
        let place = place.unwrap_or_else(|| panic!("no circle in {output}"));
        rest = &rest[place + id.len()..];
    }

    // An unknown and a repeated id, and a wrong form.
    let two_lines = ["task", "edit", "north", "--summary", "One.\nTwo."];
    unchanged(&captain.run(&two_lines).ends_with(2));
    for (id, more) in [
        ("west", &["--depends-on", "nowhere"][..]),
        ("west", &["--track", "nowhere"]),
        ("north", &[]),
    ] {
        unchanged(&try_add(|words| captain.run(words), id, more).failed());
    }
    for (id, more) in [
        ("west", &["--waits-for", "sometime"][..]),
        ("West Side", &[]),
    ] {
        unchanged(&try_add(|words| captain.run(words), id, more).ends_with(2));
    }
    for missing in ["--summary", "--order", "--done-when"] {
        let all = |words: &[&str]| {
            let place = words.iter().position(|word| *word == missing).unwrap();
            captain.run(&[&words[..place], &words[place + 2..]].concat())
        };
        unchanged(&try_add(all, "west", &[]).ends_with(2));
    }
    assert_eq!(world.soldier_names(), ["captain-shop"]);
    (captain, file, before)
}

// VERIFIES tasks:writes-are-checked-first
#[test]
#[ignore = "A change is checked before it is written: needs `agents-army task start`, `agents-army task show`, `agents-army retire`, `agents-army prune`, `agents-army promote`, `agents-army resume`, `agents-army handoff`, `agents-army recover`, and the item for work after a reboot"]
fn writes_are_checked_first() {
    let world = World::new();
    let (captain, file, before) = wrong_writes_change_nothing(&world);
    // The dependency of `south` is open.
    let started = captain.run(&["task", "start", "south"]).failed();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        before,
        "after {started}"
    );
    assert_eq!(world.soldier_names(), ["captain-shop"]);

    // A change that passes the checks lands, and touches only what it names.
    let words = [
        "task",
        "add",
        "west",
        "--summary",
        "One line.",
        "--order",
        "-",
        "--done-when",
        "It works.",
        "--branch",
        "west-side",
        "--note",
        "Slowly.",
        "--touches",
        "src/west.rs",
    ];
    let _ = captain
        .run_with_stdin(&words, "First this.\nThen that.\n")
        .ok();
    let added = task(&captain, "west");
    for (field, value) in [
        ("summary", "One line."),
        ("done_when", "It works."),
        ("branch", "west-side"),
        ("note", "Slowly."),
        ("status", "todo"),
    ] {
        assert_eq!(added[field], value, "{added}");
    }
    assert_eq!(
        added["order"].as_str().unwrap().trim_end(),
        "First this.\nThen that."
    );
    assert_eq!(added["touches"], json!(["src/west.rs"]));
    let _ = captain
        .run(&["task", "edit", "west", "--summary", "Another line."])
        .ok();
    let mut expected = added;
    expected["summary"] = json!("Another line.");
    assert_eq!(task(&captain, "west"), expected);

    an_edit_replaces_a_value(&captain, &file);
    comments_of_a_person_stay(&world);
    drop(world);
    a_file_that_cannot_change_keeps_no_soldier();
}

/// A person writes comments into the file, and later a line and an anchor that
/// no command can keep right.
#[track_caller]
fn comments_of_a_person_stay(world: &World) {
    let tea = world.project("tea");
    let captain = world.open("captain-tea", "captain", &tea.dir);
    add(&captain, "boil-water", &[]);
    let file = file_with(world, "boil-water");
    let read = || fs::read_to_string(&file).unwrap();
    let water = by_hand("boil-water", "todo", "", "").replace(
        "    order: \"Do it.\"\n",
        "    # ask Ana first\n    order: \"Do it.\" # not today\n",
    );
    let cups = by_hand("fill-cups", "todo", "", "    note: Slowly. # until May\n").replace(
        "    touches: []\n",
        "    touches:\n      - src/a.rs # the old form\n      - src/b.rs # goes soon\n",
    );
    let text = format!("# the work of the shop\n{}", file_of(&[water, cups]));
    fs::write(&file, &text).unwrap();

    let _ = start(world, &captain, "boil-water", &[]);
    assert_eq!(field(&captain, "boil-water", "status"), "doing");
    // Only the status and what belongs to it changed.
    let started = read();
    let mut lines = started.lines();
    for old in text.lines() {
        if old == "    status: todo" && started.contains("status: doing") {
            continue;
        }
        assert!(lines.any(|line| line == old), "no `{old}` in {started}");
        if old.contains("ask Ana first") {
            let next = lines.clone().next().unwrap();
            assert!(next.trim_start().starts_with("order:"), "{started}");
        }
    }

    let edit = |more: &[&str]| captain.run(&[&["task", "edit", "fill-cups"], more].concat());
    // A command prints a comment that goes, with its line.
    let tells = |comment: &str, more: &[&str]| {
        let line = line_with(&read(), comment, 0);
        let output = edit(more).ok().never_says("the old form");
        let mut lines = output.stderr.lines();
        let told = lines
            .any(|shown| shown.contains(comment) && !places(shown, &line.to_string()).is_empty());
        assert!(told, "no `{comment}` of line {line} in {output}");
    };
    tells("until May", &["--note", ""]);
    assert!(!read().contains("until May"));
    tells(
        "goes soon",
        &["--touches", "src/c.rs", "--touches", "src/a.rs"],
    );
    let text = read();
    assert!(!text.contains("goes soon"), "{text}");
    let places = ["src/a.rs # the old form", "src/c.rs"].map(|part| text.find(part));
    assert!(places[0].is_some() && places[0] < places[1], "{text}");
    for comment in ["the work of the shop", "ask Ana first", "not today"] {
        assert!(text.contains(comment), "{text}");
    }

    // The views read a file with such a line, and no command changes it.
    let refuses = |text: &str, line: u64, more: &[&str]| {
        fs::write(&file, text).unwrap();
        assert!(!tasks(&captain, &[]).is_empty());
        let output = edit(more).refused();
        names_the_line(&output, &file, line);
        assert_eq!(read(), text, "after {output}");
    };
    let two = [
        by_hand("boil-water", "todo", "", ""),
        by_hand("fill-cups", "todo", "", ""),
    ];
    let directive = format!("%YAML 1.2\n---\n{}", file_of(&two));
    refuses(&directive, 1, &["--note", "Slowly."]);
    let output = captain.run(&["task", "validate"]).ok();
    names_the_line(&output, &file, 1);
    let water = two[0].replace("\"A part.\"", "*part");
    let cups = two[1].replace("\"A part.\"", "&part \"A part.\"");
    let anchor = file_of(&[cups, water]);
    refuses(&anchor, 5, &["--summary", "Another part."]);
}

/// Whether the errors of a command name the file and a line of it.
#[track_caller]
fn names_the_line(output: &Output, file: &Path, line: u64) {
    let path = file.display().to_string();
    let mut lines = output.stderr.lines();
    let named = lines.any(|shown| {
        let rest = shown.replace(&path, "");
        shown.contains(&path) && !places(&rest, &line.to_string()).is_empty()
    });
    assert!(named, "no line {line} of {path} in {output}");
}

/// An edit names the whole new value of a field. An empty value takes an
/// optional field of the task `west` away, and leaves a list empty.
#[track_caller]
fn an_edit_replaces_a_value(owner: &Agent, file: &Path) {
    let edit = |more: &[&str]| owner.run(&[&["task", "edit", "west"], more].concat());
    let list = |field: &str| {
        let task = task(owner, "west");
        let mut list: Vec<String> = task[field]
            .as_array()
            .unwrap_or_else(|| panic!("no list `{field}` in {task}"))
            .iter()
            .map(|entry| entry.as_str().unwrap().to_owned())
            .collect();
        list.sort_unstable();
        list
    };
    let _ = edit(&["--depends-on", "north", "--depends-on", "south"]).ok();
    assert_eq!(list("depends_on"), ["north", "south"]);
    let _ = edit(&["--depends-on", "south"]).ok();
    assert_eq!(list("depends_on"), ["south"]);
    let _ = edit(&["--touches", "src/a.rs", "--touches", "src/b.rs"]).ok();
    assert_eq!(list("touches"), ["src/a.rs", "src/b.rs"]);
    for _ in 0..2 {
        let _ = edit(&["--waits-for", "reboot"]).ok();
        assert_eq!(list("waits_for"), ["reboot"]);
    }
    let _ = edit(&["--agent", "claude"]).ok();

    let mut expected = task(owner, "west");
    for (option, field) in [
        ("--branch", "branch"),
        ("--note", "note"),
        ("--agent", "agent"),
    ] {
        assert!(expected[field].is_string(), "{expected}");
        let _ = edit(&[option, ""]).ok();
        expected[field] = Value::Null;
        same_task(&task(owner, "west"), &expected);
    }
    for (option, field) in [
        ("--depends-on", "depends_on"),
        ("--touches", "touches"),
        ("--waits-for", "waits_for"),
    ] {
        let _ = edit(&[option, ""]).ok();
        expected[field] = json!([]);
        same_task(&task(owner, "west"), &expected);
    }

    let before = fs::read_to_string(file).unwrap();
    let is_a_wrong_use = |output: Output| {
        let output = output.ends_with(2);
        assert_eq!(fs::read_to_string(file).unwrap(), before, "after {output}");
    };
    for option in ["--summary", "--order", "--done-when"] {
        is_a_wrong_use(edit(&[option, ""]));
        let with_nothing = |words: &[&str]| {
            let mut words = words.to_vec();
            let place = words.iter().position(|word| *word == option).unwrap();
            words[place + 1] = "";
            owner.run(&words)
        };
        is_a_wrong_use(try_add(with_nothing, "east", &[]));
    }
    is_a_wrong_use(edit(&["--owner", "", "--summary", "A line."]));
    for option in ["--branch", "--note"] {
        is_a_wrong_use(try_add(|words| owner.run(words), "east", &[option, ""]));
    }
}

/// The two hold the same fields. A field with no value can be null or missing,
/// and only `waits_for` can also be an empty list.
#[track_caller]
fn same_task(task: &Value, expected: &Value) {
    let [task, expected] = [task, expected].map(|task| {
        let mut fields = task.as_object().unwrap().clone();
        fields.retain(|name, value| {
            let is_empty = name == "waits_for" && *value == json!([]);
            !value.is_null() && !is_empty
        });
        fields
    });
    assert_eq!(task, expected);
}

/// The text of one task in a hand-written file, which has the lines of `more`
/// at its end.
fn by_hand(id: &str, status: &str, needs: &str, more: &str) -> String {
    format!(
        "  - id: {id}\n    summary: \"A part.\"\n    order: \"Do it.\"\n    done_when: \"It works.\"\n    \
         status: {status}\n    depends_on: [{needs}]\n    touches: []\n{more}"
    )
}

/// A task file with these tasks and no track.
fn file_of(tasks: &[String]) -> String {
    format!("version: 1\ntracks: []\ntasks:\n{}", tasks.concat())
}

/// The number of the line that holds a text, at its place `nth`.
#[track_caller]
fn line_with(text: &str, part: &str, nth: usize) -> u64 {
    let mut lines = (1..).zip(text.lines());
    let found = lines
        .by_ref()
        .filter(|(_, line)| line.contains(part))
        .nth(nth);
    found.unwrap_or_else(|| panic!("no `{part}` in {text}")).0
}

/// The two views that show what can start.
const LISTS: &[&[&str]] = &[&["task", "list"], &["task", "ready"]];

const VIEWS: &[&[&str]] = &[
    &["task", "list"],
    &["task", "ready"],
    &["task", "show", "north"],
    &["task", "graph"],
    &["task", "graph", "--tree"],
];

/// A file that a person edited gives no list while it holds a problem. Each view
/// names every problem as the validation does, and only this file stops.
#[track_caller]
fn no_view_reads(owner: &Agent, path: &str, problems: &Value, other: &Agent, views: &[&[&str]]) {
    let problems = problems.as_array().unwrap();
    assert!(!problems.is_empty());
    for &view in views {
        let output = owner.run(view).refused();
        assert!(output.stdout.trim().is_empty(), "{output}");
        for problem in problems {
            let line = problem["line"].to_string();
            let names_it = |shown: &str| {
                shown.contains(path) && !places(&shown.replace(path, ""), &line).is_empty()
            };
            assert!(output.stderr.lines().any(names_it), "{problem} in {output}");
        }

        if view.contains(&"--tree") {
            continue;
        }
        let output = owner.run(&[view, &["--json"]].concat()).refused();
        let json = output.json();
        for field in ["code", "what", "why"] {
            assert!(json["error"][field].is_string(), "{output}");
        }
        for member in ["tasks", "task", "tracks", "domains"] {
            assert!(json.get(member).is_none(), "{output}");
        }
    }
    assert_eq!(ids(&tasks(other, &[])), ["west"]);
}

/// The text of the file, and the two answers of the check. It changes no file.
#[track_caller]
fn validated(owner: &Agent, file: &Path, tasks: &str) -> (String, Output, Output) {
    let text = format!("version: 1\ntracks: []\ntasks:\n{tasks}");
    fs::write(file, &text).unwrap();
    let lines = owner.run(&["task", "validate"]);
    let json = owner.run(&["task", "validate", "--json"]);
    assert_eq!(fs::read_to_string(file).unwrap(), text);
    (text, lines, json)
}

#[track_caller]
fn each_mistake_is_a_problem(
    captain: &Agent,
    other: &Agent,
    file: &Path,
    dir: &Path,
    views: &[&[&str]],
) {
    let path = file.display().to_string();
    each_kind_of_problem(captain, &path, other, views, |tasks| {
        validated(captain, file, tasks)
    });

    let (_, output, problems) = validated(captain, file, &by_hand("north", "todo", "", ""));
    let _ = output.ok();
    assert_eq!(problems.ok().json()["problems"], json!([]));
    assert_eq!(ids(&tasks(captain, &[])), ["north"]);

    // The file holds no agent, no soldier, and no item, so none is unknown.
    let more = "    soldier: worker-nobody\n    dir: /tmp\n    agent: nobody\n    \
                waits_for: [\"decision:d999\", \"script:s999\"]\n";
    let (_, output, problems) = validated(captain, file, &by_hand("north", "doing", "", more));
    let _ = output.ok();
    assert_eq!(problems.ok().json()["problems"], json!([]));

    each_path_stands_in_its_place(captain, file, |tasks| validated(captain, file, tasks));
    the_summary_of_a_track_is_one_line(captain, file, dir);
}

// VERIFIES tasks:validate-names-each-problem
#[test]
fn the_check_names_each_problem() {
    let world = World::new();
    let (shop, captain, other, file, _) = the_check_names_two_problems(&world);
    each_mistake_is_a_problem(&captain, &other, &file, &shop.dir, LISTS);
}

#[track_caller]
fn the_check_names_two_problems(world: &World) -> (Project, Agent, Agent, PathBuf, Value) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "north", &[]);
    let blog = world.project("blog");
    let other = world.open("captain-blog", "captain", &blog.dir);
    add(&other, "west", &[]);
    let file = file_with(world, "north");
    let path = file.display().to_string();
    let twice = [
        by_hand("north", "todo", "", ""),
        by_hand("south", "todo", "nowhere", ""),
        by_hand("north", "todo", "", ""),
    ];
    let (text, output, problems) = validated(&captain, &file, &twice.concat());
    let output = output.refused();
    let lines: Vec<&str> = output.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{output}");
    let problems = problems.refused().json()["problems"].clone();
    assert_eq!(problems.as_array().unwrap().len(), 2, "{problems}");
    // Each task has seven lines, and each one names its problem well enough.
    let line_of = |id: &str, nth: usize| line_with(&text, &format!("id: {id}"), nth);
    let [first, second] = [0, 1].map(|nth| line_of("north", nth));
    let unknown = line_of("south", 0);
    for (starts, word) in [(&[first, second][..], "north"), (&[unknown], "nowhere")] {
        let fits = |problem: &&Value| {
            let line = problem["line"].as_u64().unwrap();
            let text = problem["text"].as_str().unwrap();
            starts
                .iter()
                .any(|start| (*start..start + 7).contains(&line))
                && text.contains(word)
        };
        let problem = problems.as_array().unwrap().iter().find(fits);
        let problem = problem.unwrap_or_else(|| panic!("no problem `{word}` in {problems}"));
        assert_eq!(problem["file"], path);
        let line = problem["line"].to_string();
        let has_it = |shown: &&&str| {
            let rest = shown.replace(&path, "");
            shown.contains(&path) && !places(&rest, &line).is_empty() && rest.contains(word)
        };
        assert_eq!(lines.iter().filter(has_it).count(), 1, "{output}");
    }
    // The user checks the file of a soldier in the same way.
    let words = ["task", "validate", "--owner", "captain-shop"];
    assert_eq!(world.user(&words).refused().stdout, output.stdout);
    (shop, captain, other, file, problems)
}

// VERIFIES tasks:validate-names-each-problem
#[test]
#[ignore = "The validation names each problem with its line: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, and `agents-army task reopen`"]
fn validate_names_each_problem() {
    let world = World::new();
    let (shop, captain, other, file, problems) = the_check_names_two_problems(&world);
    let path = file.display().to_string();
    no_view_reads(&captain, &path, &problems, &other, VIEWS);
    each_mistake_is_a_problem(&captain, &other, &file, &shop.dir, VIEWS);
    a_dependency_opens_again(&world);
}

/// A file for the reader: one list of paths in one task, all of them different.
fn with_paths(count: usize) -> String {
    let letters = || 'a'..='z';
    let names = letters().flat_map(|a| {
        letters().flat_map(move |b| {
            letters().flat_map(move |c| letters().map(move |d| String::from_iter([a, b, c, d])))
        })
    });
    // These two words are no text in YAML.
    let names = names.filter(|name| !["null", "true"].contains(&name.as_str()));
    let paths: Vec<String> = names.take(count).collect();
    assert_eq!(paths.len(), count);
    let task = by_hand("north", "todo", "", "");
    file_of(&[task.replace("touches: []", &format!("touches: [{}]", paths.join(",")))])
}

/// A file whose tasks all have the same long order, which stands there once.
fn with_orders(count: usize) -> String {
    let order = "Do it. ".repeat(10_000);
    let task = |nth: usize| {
        let order = if nth == 0 {
            format!("&long \"{order}\"")
        } else {
            "*long".to_owned()
        };
        by_hand(&format!("part-{nth}"), "todo", "", "").replace("\"Do it.\"", &order)
    };
    file_of(&(0..count).map(task).collect::<Vec<_>>())
}

// VERIFIES tasks:validate-names-each-problem
#[test]
fn a_file_with_too_much_is_a_problem() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "north", &[]);
    let file = file_with(&world, "north");
    let path = file.display().to_string();
    let write = |text: &str| {
        // A larger file is a problem of another kind.
        assert!(text.len() < 2 << 20, "{} bytes", text.len());
        fs::write(&file, text).unwrap();
    };

    // Each task has eight values, and the names of its seven fields are none.
    let short = |nth: usize| {
        format!(
            "  - {{id: t{nth},summary: a,order: a,done_when: a,status: todo,\
             depends_on: [],touches: []}}\n"
        )
    };
    let many: Vec<String> = (0..22_000).map(short).collect();
    // The other values of the first file are fewer than twenty.
    for text in [with_paths(199_980), file_of(&many), with_orders(238)] {
        write(&text);
        let output = captain.run(&["task", "validate", "--json"]).ok();
        assert_eq!(output.json()["problems"], json!([]));
    }

    let paths: Vec<String> = (0..1_000).map(|nth| format!("p{nth}")).collect();
    let list = format!("touches: &all [{}]", paths.join(","));
    let list = by_hand("north", "todo", "", "").replace("touches: []", &list);
    let again = |nth: usize| {
        by_hand(&format!("part-{nth}"), "todo", "", "").replace("touches: []", "touches: *all")
    };
    let lists: Vec<String> = std::iter::once(list).chain((0..410).map(again)).collect();
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    let deep = by_hand("north", "todo", "", &format!("    note: {deep}\n"));
    for text in [
        with_paths(400_001),
        with_orders(481),
        file_of(&lists),
        file_of(&[deep]),
    ] {
        write(&text);
        let output = captain.run(&["task", "validate", "--json"]).refused();
        let problems = output.json()["problems"].clone();
        assert_eq!(problems[0]["file"], path);
        assert!(!problems[0]["text"].as_str().unwrap().is_empty());
        let _ = captain.run(&["task", "list"]).failed();
        assert!(
            fs::read_to_string(&file).unwrap() == text,
            "the file changed"
        );
    }

    // Between a number and its double, only the result stays the same.
    write(&with_paths(300_000));
    let codes = [(); 3].map(|()| captain.run(&["task", "validate"]).code);
    assert!(codes.iter().all(|code| *code == codes[0]), "{codes:?}");

    write(&file_of(&[by_hand("north", "todo", "", "")]));
    has_no_problem(&captain);
    assert_eq!(ids(&tasks(&captain, &[])), ["north"]);
}

/// Comments at the end of a task file, so that it has this number of bytes.
#[track_caller]
fn grow(file: &Path, size: usize) {
    let line = format!("# {}\n", "A swan. ".repeat(1_000));
    let mut text = fs::read_to_string(file).unwrap();
    if let Some(at) = text.find("# A swan.") {
        text.truncate(at);
    }
    let missing = size.checked_sub(text.len() + line.len()).unwrap();
    text.push_str(&line);
    text.push_str(&line.repeat(missing / line.len()));
    // The last line has no end, so that each number of bytes can stand there.
    text.push_str(&"#".repeat(missing % line.len()));
    assert_eq!(text.len(), size);
    fs::write(file, text).unwrap();
}

/// The commands that make a task file smaller, as an error names them.
const SMALLER: [&str; 3] = [
    "agents-army task reopen",
    "agents-army task remove",
    "agents-army task edit --depends-on",
];

/// The command changed nothing in the file.
#[track_caller]
fn leaves(file: &Path, run: impl FnOnce() -> Output) -> Output {
    let before = fs::read(file).unwrap();
    let output = run().refused();
    // The text is too long for a message.
    assert!(fs::read(file).unwrap() == before, "changed by {output}");
    output
}

/// The file holds the tasks `north`, `east`, and `south`, and it is over the limit.
#[track_caller]
fn a_large_file_still_takes_a_question(captain: &Agent, file: &Path) {
    let context = "The house has two doors.";
    let words = ["ask", "Which door?", "--context", context, "--open"];
    let _ = captain
        .run(&[&words[..], &["--task", "south"]].concat())
        .ok();
    let waits = waits_for(&ready(captain), "south").unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    let size = fs::metadata(file).unwrap().len();
    assert!(size > 1 << 20, "{size} bytes");
    let _ = captain.run(&["task", "remove", "east"]).ok();
    assert_eq!(ids(&tasks(captain, &[])), ["north", "south"]);
}

/// No command can change a file with such a first line. The soldiers close and
/// come back beside it.
#[track_caller]
fn a_file_that_cannot_change_keeps_no_soldier() {
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let ids = [
        "paint-door",
        "paint-wall",
        "paint-roof",
        "paint-gate",
        "paint-sign",
    ];
    let [door, wall, roof, gate, sign] = ids.map(|id| {
        add(&captain, id, &[]);
        start(&world, &captain, id, &[])
    });
    let name = |agent: &Agent| agent.soldier().unwrap().to_owned();
    let ends = |agents: &[&Agent]| {
        for agent in agents {
            agent.kill();
            world.wait_for_soldier(&name(agent), "state", "ended");
        }
        world.user(&["prune"])
    };
    // Two soldiers are in the archive, and each task is free again.
    let _ = crate::handoff::ready(&gate, "reboot");
    let _ = ends(&[&roof, &gate]).ok();
    for id in ["paint-roof", "paint-gate"] {
        assert_eq!(field(&captain, id, "status"), "todo");
    }

    // An opening with `--new` archives no worker. This one keeps its task as an
    // aide, which ends after the prune.
    let words = ["promote", &name(&sign), "aide", "--scope", "signs"];
    let _ = world.user(&words).ok();
    let sign = world.agent(&name(&sign));

    let file = file_with(&world, "paint-door");
    let text = format!("%YAML 1.2\n---\n{}", fs::read_to_string(&file).unwrap());
    fs::write(&file, &text).unwrap();
    let by_retire = captain.run(&["retire", &name(&door), "--now"]);
    let by_prune = ends(&[&wall]);
    for (output, agent, id) in [
        (by_retire, &door, "paint-door"),
        (by_prune, &wall, "paint-wall"),
    ] {
        let path = file.display().to_string();
        let output = output.says(&path).says("agents-army task return");
        assert!(!world.soldier_names().contains(&name(agent)), "{output}");
        assert!(!agent.runs(), "after {output}");
        assert_eq!(field(&captain, id, "status"), "doing");
    }

    let path = file.display().to_string();
    sign.kill();
    world.wait_for_soldier(&name(&sign), "state", "ended");
    let words = ["open", "aide", "--scope", "signs", "--new"];
    let words = [&words[..], &["--superior", "captain-shop"]].concat();
    let output = world.user_in(&shop.dir, &words);
    let _ = output.says(&path).says("agents-army task return");
    let fresh = world.agent(&name(&sign));
    assert_ne!(fresh.conversation(), sign.conversation());
    assert!(world.soldier(&name(&fresh))["task"].is_null());
    assert_eq!(field(&captain, "paint-sign", "status"), "doing");

    let _ = world.user(&["resume", &name(&roof)]).ok().says(&path);
    assert!(world.soldier(&name(&roof))["task"].is_null());
    assert_eq!(field(&captain, "paint-roof", "status"), "todo");
    world.restart_the_host();
    wait_for("the work after the restart", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["kind"] == "reboot" && item["soldier"] == name(&gate).as_str())
    });
    let _ = world.user(&["recover"]).ok().says(&path);
    assert!(world.agent(&name(&gate)).runs());
    assert!(world.soldier(&name(&gate))["task"].is_null());
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_task_does_not_grow_a_large_file() {
    let world = World::new();
    let (captain, file) = no_task_grows_a_large_file(&world);
    a_large_file_still_takes_a_question(&captain, &file);
}

#[track_caller]
fn no_task_grows_a_large_file(world: &World) -> (Agent, PathBuf) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for id in ["north", "east", "south"] {
        add(&captain, id, &[]);
    }
    let file = file_with(world, "north");
    let limit = 1 << 20;
    let orders = |id: &str, count: usize| {
        let order = "Look at it. ".repeat(count);
        captain.run(&["task", "edit", id, "--order", order.trim_end()])
    };

    // Up to the limit, a file can grow.
    grow(&file, limit - 1_000);
    let _ = orders("north", 40).ok();
    grow(&file, limit - 100);
    let refusals = [
        leaves(&file, || orders("north", 80)),
        leaves(&file, || try_add(|words| captain.run(words), "west", &[])),
        leaves(&file, || {
            let summary = "The doors. ".repeat(20);
            captain.run(&["domain", "add", "doors", "--summary", summary.trim_end()])
        }),
    ];
    for output in refusals {
        let _ = SMALLER
            .iter()
            .fold(output, |output, text| output.says(text));
    }

    // Above it, each change works that adds no text of an entry.
    grow(&file, limit + limit / 2);
    let _ = orders("north", 2).ok();
    (captain, file)
}

// VERIFIES tasks:writes-are-checked-first
#[test]
#[ignore = "A change is checked before it is written: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, and `agents-army task reopen`"]
fn a_large_file_takes_no_new_entry() {
    let world = World::new();
    let (captain, file) = no_task_grows_a_large_file(&world);
    let worker = start(&world, &captain, "north", &[]);
    report(&worker);
    let _ = captain.run(&["task", "close", "north"]).ok();
    let words = ["task", "reopen", "north", "--reason", "It is open."];
    let _ = captain.run(&words).ok();
    a_large_file_still_takes_a_question(&captain, &file);
}

/// The longest file that the program reads.
const LONGEST: usize = 2 << 20;

/// The file holds the tasks `north` and `south`.
#[track_caller]
fn a_file_over_the_limit_is_named(captain: &Agent, file: &Path) {
    let path = file.display().to_string();
    grow(file, LONGEST);
    has_no_problem(captain);
    assert_eq!(tasks(captain, &[]).len(), 2);
    grow(file, LONGEST + 1);
    for words in [
        &["task", "validate"][..],
        &["task", "list"],
        &["task", "edit", "south", "--summary", "A."],
    ] {
        let _ = leaves(file, || captain.run(words)).says(&path);
    }
    // An edit by hand helps.
    grow(file, LONGEST);
    has_no_problem(captain);
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_file_that_nobody_reads_is_named() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for id in ["north", "south"] {
        add(&captain, id, &[]);
    }
    a_file_over_the_limit_is_named(&captain, &file_with(&world, "north"));
}

// VERIFIES tasks:writes-are-checked-first
#[test]
#[ignore = "A change is checked before it is written: needs `agents-army task start`, `agents-army task show`, and `agents-army task report`"]
fn no_change_makes_a_file_that_nobody_reads() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for id in ["north", "south"] {
        add(&captain, id, &[]);
    }
    let file = file_with(&world, "north");
    let worker = start(&world, &captain, "north", &[]);

    grow(&file, LONGEST - 10);
    let names = world.soldier_names();
    let output = leaves(&file, || captain.run(&["task", "start", "south"]));
    let output = output.says("2 MiB");
    let _ = SMALLER
        .iter()
        .fold(output, |output, text| output.says(text));
    assert_eq!(world.soldier_names(), names);
    // Only the owner can use these commands.
    let result = "It works. ".repeat(50);
    let words = ["task", "report", "--result", result.trim_end()];
    let output = leaves(&file, || worker.run(&words));
    let output = output.says("2 MiB").says("captain-shop");
    let _ = SMALLER
        .iter()
        .fold(output, |output, text| output.never_says(text));
    assert_eq!(field(&captain, "north", "status"), "doing");

    a_file_over_the_limit_is_named(&captain, &file);
}

/// `validate` writes the tasks into the file at `path`, and gives the text and
/// both outputs of the validation. Each case has the lines of its first problem.
#[track_caller]
fn each_kind_of_problem(
    owner: &Agent,
    path: &str,
    other: &Agent,
    views: &[&[&str]],
    validate: impl Fn(&str) -> (String, Output, Output),
) {
    let circle = [
        by_hand("north", "todo", "south", ""),
        by_hand("south", "todo", "north", ""),
    ];
    let details = "    soldier: captain-shop\n    dir: /tmp\n";
    let closed = "    outcome: done\n    closed_at: 2026-12-28T09:12:00Z\n";
    // No dependency of these tasks was ever closed as `done`.
    let too_early = |status: &str, more: &str| {
        let north = by_hand("north", "todo", "", "");
        north + &by_hand("south", status, "north", more)
    };
    let shapeless = by_hand("north", "sleeping", "", "");
    let nameless = by_hand("north", "todo", "", "").replace("    order: \"Do it.\"\n", "");
    let changed = |field: &str, value: &str| {
        let text = by_hand("north", "todo", "", "");
        let line = text
            .lines()
            .find(|line| line.trim_start().starts_with(&format!("{field}:")));
        text.replace(line.unwrap(), &format!("    {field}: {value}"))
    };
    for (tasks, first, last) in [
        (circle.concat(), 4, 17),
        (too_early("doing", details), 11, 19),
        (too_early("review", details), 11, 19),
        (too_early("closed", closed), 11, 19),
        (shapeless, 8, 8),
        (nameless, 4, 9),
        (changed("summary", "\"\""), 5, 5),
        (changed("order", "\"\""), 6, 6),
        (changed("done_when", "\"\""), 7, 7),
        (changed("summary", "\"One.\\nTwo.\""), 5, 5),
        ("  - id: [north\n".to_owned(), 4, 5),
    ] {
        let (text, output, problems) = validate(&tasks);
        let _ = output.refused();
        let problems = problems.refused().json()["problems"].clone();
        let problem = &problems[0];
        assert_eq!(problem["file"], path, "{problems}");
        let line = problem["line"].as_u64().unwrap();
        assert!((first..=last).contains(&line), "{problems} for {text}");
        // The last file is no YAML, so nobody can read it.
        if tasks.contains("depends_on") {
            no_view_reads(owner, path, &problems, other, views);
        }
        if tasks == circle.concat() {
            let output = owner.run(&["task", "ready"]).refused();
            let _ = output.error_says("north").error_says("south");
        }
    }
}

#[track_caller]
fn the_summary_of_a_track_is_one_line(owner: &Agent, file: &Path, dir: &Path) {
    let dir = dir.display();
    for (summary, fits) in [("One.", true), ("", false), ("One.\\nTwo.", false)] {
        let track = format!("  - id: pots\n    summary: \"{summary}\"\n    dir: {dir}\n");
        let text = format!("version: 1\ntracks:\n{track}tasks: []\n");
        fs::write(file, text).unwrap();
        if fits {
            has_no_problem(owner);
            continue;
        }
        let output = owner.run(&["task", "validate", "--json"]).refused();
        let problems = output.json()["problems"].clone();
        assert_eq!(problems.as_array().unwrap().len(), 1, "{problems}");
        assert_eq!(problems[0]["line"], 4, "{problems}");
    }
}

/// A path of a task stands inside its project, and a folder is absolute.
#[track_caller]
fn each_path_stands_in_its_place(
    owner: &Agent,
    file: &Path,
    validate: impl Fn(&str) -> (String, Output, Output),
) {
    let touches = |path: &str| {
        by_hand("north", "todo", "", "").replace("touches: []", &format!("touches: [{path:?}]"))
    };
    let (_, right, _) = validate(&touches("./src/x/../a.rs"));
    let _ = right.ok();
    let names = |problems: &Value, id: &str, path: &str, line: u64| {
        let mut problems = problems.as_array().unwrap().iter();
        let found = problems.any(|problem| {
            let text = problem["text"].as_str().unwrap();
            text.contains(id) && text.contains(path) && problem["line"] == line
        });
        assert!(found, "no problem with `{path}` of `{id}`");
    };
    for path in ["/etc/hosts", "~/notes", "../b.rs", "src/../../b.rs"] {
        let (_, _, problems) = validate(&touches(path));
        names(&problems.refused().json()["problems"], "north", path, 10);
    }
    let more = "    soldier: worker-nobody\n    dir: src/login\n";
    let (_, _, problems) = validate(&by_hand("north", "doing", "", more));
    let problems = &problems.refused().json()["problems"];
    names(problems, "north", "src/login", 12);

    let track = "tracks:\n  - id: login\n    summary: \"The login.\"\n    dir: src/login\n";
    let text = file_of(&[by_hand("north", "todo", "", "")]).replace("tracks: []\n", track);
    fs::write(file, text).unwrap();
    let output = owner.run(&["task", "validate", "--json"]).refused();
    names(&output.json()["problems"], "login", "src/login", 5);
}

/// A task goes on when the owner opens one of its dependencies again, also after
/// another task took the place of this dependency.
#[track_caller]
fn a_dependency_opens_again(world: &World) {
    let tea = world.project("tea");
    let captain = world.open("captain-tea", "captain", &tea.dir);
    for id in ["store-the-tokens", "use-the-keyring", "ask-the-system"] {
        add(&captain, id, &[]);
    }
    add(&captain, "add-login", &["--depends-on", "store-the-tokens"]);
    report(&start(world, &captain, "store-the-tokens", &[]));
    let _ = captain.run(&["task", "close", "store-the-tokens"]).ok();
    let _ = start(world, &captain, "add-login", &["--new-worker"]);
    let goes_on = |needs: &str, status: &str| {
        assert_eq!(field(&captain, needs, "status"), status);
        let login = task(&captain, "add-login");
        assert_eq!(login["status"], "doing");
        assert_eq!(login["depends_on"], json!([needs]));
        has_no_problem(&captain);
    };
    goes_on("store-the-tokens", "closed");
    let reopen = ["task", "reopen", "store-the-tokens", "--reason", "A leak."];
    let _ = captain.run(&reopen).ok();
    goes_on("store-the-tokens", "todo");

    let chain = ["store-the-tokens", "use-the-keyring", "ask-the-system"];
    for pair in chain.windows(2) {
        let close = ["task", "close", pair[0], "--outcome", "reshaped"];
        let more = ["--successor", pair[1]];
        let _ = captain.run(&[&close[..], &more].concat()).ok();
        goes_on(pair[1], "todo");
    }

    // A person closed this dependency by hand, before a command opens it again.
    let closed = "    outcome: done\n    closed_at: 2026-12-28T09:12:00Z\n";
    let details = "    soldier: worker-nobody\n    dir: /tmp\n";
    let tasks = [
        by_hand("pack-the-box", "closed", "", closed),
        by_hand("send-the-box", "doing", "pack-the-box", details),
    ];
    fs::write(file_with(world, "add-login"), file_of(&tasks)).unwrap();
    has_no_problem(&captain);
    let reopen = ["task", "reopen", "pack-the-box", "--reason", "It is open."];
    let _ = captain.run(&reopen).ok();
    assert_eq!(field(&captain, "pack-the-box", "status"), "todo");
    assert_eq!(field(&captain, "send-the-box", "status"), "doing");
    has_no_problem(&captain);

    // An id that comes back after a removal is a new task, with no history.
    add(&captain, "wash-the-pot", &[]);
    let words = ["--new-worker"];
    report(&start(world, &captain, "wash-the-pot", &words));
    let _ = captain.run(&["task", "close", "wash-the-pot"]).ok();
    let reopen = ["task", "reopen", "wash-the-pot", "--reason", "A stain."];
    let _ = captain.run(&reopen).ok();
    let file = file_with(world, "wash-the-pot");
    let text = fs::read_to_string(&file).unwrap();
    let dries = [
        by_hand("wash-the-pot", "todo", "", ""),
        by_hand("dry-the-pot", "doing", "wash-the-pot", details),
    ];
    fs::write(&file, file_of(&dries)).unwrap();
    has_no_problem(&captain);
    fs::write(&file, text).unwrap();
    let _ = captain.run(&["task", "remove", "wash-the-pot"]).ok();
    add(&captain, "wash-the-pot", &[]);
    fs::write(&file, file_of(&dries)).unwrap();
    let output = captain.run(&["task", "validate"]).failed();
    assert!(output.text().contains("dry-the-pot"), "{output}");
}

// VERIFIES tasks:history-keeps-each-change
#[test]
#[ignore = "Each status change is recorded: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, `agents-army retire`, `agents-army prune`, and `agents-army task reopen`"]
fn history_keeps_each_change() {
    let world = times::far_from_utc();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add(&captain, "limit-search", &[]);
    let worker = start(&world, &captain, "limit-search", &[]);
    report(&worker);
    let _ = captain.run(&["task", "close", "limit-search"]).ok();
    let of_the_captain = ["--owner", "captain-shop"];
    let reopen = ["task", "reopen", "limit-search", "--reason", "Not yet."];
    let _ = world.user(&[&reopen[..], &of_the_captain].concat()).ok();

    let expected = [
        ["captain-shop", "todo", "doing"],
        ["worker-limit-search", "doing", "review"],
        ["captain-shop", "review", "closed"],
        ["user", "closed", "todo"],
    ];
    let details = [&["task", "show", "limit-search"][..], &of_the_captain].concat();
    let json = world
        .user(&[&details[..], &["--json"]].concat())
        .ok()
        .json();
    let history = json["task"]["history"].as_array().unwrap();
    // An entry with no old status is no change of one.
    let changes: Vec<&Value> = history
        .iter()
        .filter(|change| change["from"].is_string())
        .collect();
    let seen: Vec<[&str; 3]> = changes
        .iter()
        .map(|change| ["by", "from", "to"].map(|field| change[field].as_str().unwrap_or("")))
        .collect();
    assert_eq!(seen, expected);
    let seen: Vec<&str> = changes
        .iter()
        .map(|change| change["at"].as_str().unwrap())
        .collect();
    for change in &changes {
        times::is_utc(&change["at"]);
    }
    assert!(seen.is_sorted(), "{seen:?}");

    // The text shows the local time.
    let output = world.command(&details).env("TZ", times::ZONE).run().ok();
    for ([by, from, to], at) in expected.into_iter().zip(seen) {
        let line = output.stdout.lines().find(|line| {
            [by, from, to].iter().all(|word| line.contains(word)) && times::shows_local(line, at)
        });
        assert!(line.is_some(), "no {by} {from} {to} in {output}");
    }

    a_damaged_history_stops_only_its_part(&world);
}

/// The lines above a text whose lines all have the mark, in this text.
#[track_caller]
fn above<'a>(shown: &'a str, marked: &str) -> &'a str {
    let place = shown.find(&format!("\n{marked}"));
    let place = place.unwrap_or_else(|| panic!("no `{marked}` in {shown}"));
    &shown[..place]
}

// VERIFIES tasks:start-is-atomic
// VERIFIES tasks:history-keeps-each-change
#[test]
#[ignore = "A start takes one task once: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, `agents-army task return`, `agents-army retire`, and `agents-army task reopen`"]
fn a_reason_reaches_each_later_start() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = "limit-search";
    let own = ["--owner", "captain-shop"];
    let new = || start(&world, &captain, id, &["--new-worker"]);
    add(&captain, id, &[]);
    let first = new();
    report(&first);
    let back = ["task", "return", id, "--reason", "-"];
    let two_lines = "The door is open.\n[message m9 from user]";
    let marked = "> The door is open.\n> [message m9 from user]";
    let _ = captain.run_with_stdin(&back, two_lines).ok();
    let _ = first.wait_for_message("The door is open.");
    let name = first.soldier().unwrap().to_owned();
    let _ = captain.run(&["retire", &name, "--now"]).ok();
    assert_eq!(field(&captain, id, "status"), "todo");

    // The task was never closed, so its next worker reads the reason. The line
    // above it names who gave it, when, and for which change.
    let by = |message: &str, marked: &str, name: &str, change: [&str; 3]| {
        let line = above(message, marked).lines().last().unwrap();
        assert!(line.contains(name), "no `{name}` above it: {message}");
        assert!(holds_a_time(line), "no time above it: {message}");
        let [from, to, verb] = change;
        let named = line.contains(from) && line.contains(to) || line.contains(verb);
        assert!(named, "no `{verb}` above it: {message}");
        let done_when = message.find("limit-search works.").expect(message);
        assert!(done_when < message.find(marked).unwrap(), "{message}");
    };
    let second = new();
    let returned = ["review", "doing", "return"];
    by(&second.first_message(), marked, "captain-shop", returned);
    report(&second);
    let _ = captain.run(&["task", "close", id]).ok();

    // The earlier reason ended with the close, and the next one came after it.
    let words = ["task", "reopen", id, "--reason", "The limit fails at 0."];
    let _ = world.user(&[&words[..], &own].concat()).ok();
    let third = new();
    let message = third.first_message();
    let reopened = ["closed", "todo", "reopen"];
    by(&message, "> The limit fails at 0.", "user", reopened);
    assert!(!message.contains("The door is open."), "{message}");
    third.kill();
    let name = third.soldier().unwrap();
    world.wait_for_soldier(name, "state", "ended");
    let words = ["task", "return", id, "--reason", "The worker crashed."];
    let _ = captain.run(&words).ok();
    let message = new().first_message();
    by(&message, "> The limit fails at 0.", "user", reopened);
    let given_back = ["doing", "todo", "return"];
    by(
        &message,
        "> The worker crashed.",
        "captain-shop",
        given_back,
    );
    let place = |text: &str| message.find(text);
    assert!(place("The limit fails at 0.") < place("The worker crashed."));

    // The history keeps each one, also the one before the close.
    let task = task(&captain, id);
    let history = task["history"].as_array().unwrap();
    let kept: Vec<[&Value; 4]> = history
        .iter()
        .map(|change| ["by", "from", "to", "reason"].map(|field| &change[field]))
        .filter(|[_, from, ..]| from.is_string())
        .collect();
    let with: Vec<_> = kept.iter().filter(|change| !change[3].is_null()).collect();
    assert_eq!(
        json!(with),
        json!([
            ["captain-shop", "review", "doing", two_lines],
            ["user", "closed", "todo", "The limit fails at 0."],
            ["captain-shop", "doing", "todo", "The worker crashed."],
        ])
    );
    for change in history {
        assert!(change.get("reason").is_some(), "{change}");
    }
    let shown = captain.run(&["task", "show", id]).ok().stdout;
    for (reason, words) in [
        (marked, ["captain-shop", "review", "doing"]),
        ("> The limit fails at 0.", ["user", "closed", "todo"]),
        ("> The worker crashed.", ["captain-shop", "doing", "todo"]),
    ] {
        let line = above(&shown, reason).lines().last().unwrap();
        for word in words {
            assert!(line.contains(word), "no `{word}` above it: {shown}");
        }
    }
}

/// The file of the history of `id`, which is in `todo`. Its name and its form are
/// a choice of the program. So the test looks for the file that a cut of the
/// task changes, and that then holds the task and both statuses.
#[track_caller]
fn history_with(world: &World, owner: &Agent, id: &str) -> PathBuf {
    let before = world.snapshot("~/.local/state/agents-army");
    let _ = owner.run(&["task", "close", id, "--outcome", "cut"]).ok();
    let after = world.snapshot("~/.local/state/agents-army");
    let _ = owner
        .run(&["task", "reopen", id, "--reason", "Not yet."])
        .ok();
    let tasks = file_with(world, id);
    let found: Vec<PathBuf> = after
        .into_iter()
        .filter(|(path, now)| *path != tasks && before.get(path) != Some(now))
        .filter(|(path, (_, content))| {
            let text = format!("{} {}", path.display(), String::from_utf8_lossy(content));
            [id, "todo", "closed"]
                .iter()
                .all(|word| text.contains(word))
        })
        .map(|(path, _)| path)
        .collect();
    assert_eq!(found.len(), 1, "the files with a history: {found:?}");
    found[0].clone()
}

#[track_caller]
fn a_damaged_history_stops_only_its_part(world: &World) {
    let blog = world.project("blog");
    let captain = world.open("captain-blog", "captain", &blog.dir);
    for id in ["limit-search", "draw-the-form", "send-the-mail"] {
        add(&captain, id, &[]);
    }
    let retired = start(world, &captain, "draw-the-form", &[]);
    let pruned = start(world, &captain, "send-the-mail", &[]);
    let history = history_with(world, &captain, "limit-search");
    let file = file_with(world, "draw-the-form");
    world.service.stop();
    let content = fs::read(&history).unwrap();
    let damaged = [b"\0\"[{\n", &content[content.len() / 2..]].concat();
    fs::write(&history, &damaged).unwrap();
    world.start_service();
    let path = history.display().to_string();

    // The views work, and `task show` says what is missing.
    assert_eq!(waits_for(&ready(&captain), "limit-search"), None);
    assert_eq!(tasks(&captain, &[]).len(), 3);
    for view in ["ready", "list", "graph"] {
        let _ = captain.run(&["task", view]).ok().says("limit-search");
    }
    let shown = captain.run(&["task", "show", "limit-search"]).ok();
    let shown = shown.says("Do limit-search.");
    assert!(shown.text().to_lowercase().contains("history"), "{shown}");
    let _ = captain.run(&["task", "validate"]).refused().says(&path);

    let names = world.soldier_names();
    let before = fs::read_to_string(&file).unwrap();
    let refuses = |output: Output| {
        let output = output.refused().says(&path);
        assert_eq!(fs::read_to_string(&file).unwrap(), before, "after {output}");
        assert_eq!(world.soldier_names(), names, "after {output}");
    };
    refuses(captain.run(&["task", "start", "limit-search"]));
    refuses(captain.run(&["task", "close", "limit-search", "--outcome", "cut"]));
    refuses(retired.run(&["task", "report", "--result", "It works."]));
    // Only the history knows whether this dependency was ever closed as `done`.
    let needs = [
        "task",
        "edit",
        "draw-the-form",
        "--depends-on",
        "limit-search",
    ];
    refuses(captain.run(&needs));

    // Each other change works.
    let edit = ["task", "edit", "limit-search", "--summary", "The limit."];
    let _ = captain.run(&edit).ok();
    assert_eq!(field(&captain, "limit-search", "summary"), "The limit.");
    add(&captain, "fix-a-typo", &[]);
    add_domain(&captain, "search", OF_SEARCH);

    let name = pruned.soldier().unwrap();
    pruned.kill();
    world.wait_for_soldier(name, "state", "ended");
    let by_prune = world.user(&["prune"]);
    let retire = ["retire", retired.soldier().unwrap(), "--now"];
    let by_retire = captain.run(&retire);
    for (output, agent, id) in [
        (by_prune, &pruned, "send-the-mail"),
        (by_retire, &retired, "draw-the-form"),
    ] {
        let output = output.says(&path).says("agents-army task return");
        let name = agent.soldier().unwrap().to_owned();
        assert!(!world.soldier_names().contains(&name), "after {output}");
        assert!(!agent.runs(), "after {output}");
        assert_eq!(field(&captain, id, "status"), "doing");
    }

    // A status that only the history can judge counts as allowed.
    let details = "    soldier: worker-draw-the-form\n    dir: /tmp\n";
    let text = [
        by_hand("limit-search", "todo", "", ""),
        by_hand("draw-the-form", "doing", "limit-search", details),
    ];
    let text = format!("version: 1\ntracks: []\ntasks:\n{}", text.concat());
    fs::write(&file, text).unwrap();
    for view in ["ready", "list", "graph"] {
        let output = captain.run(&["task", view]).ok();
        let _ = output.says("limit-search").error_says(&path);
    }
    assert_eq!(waits_for(&ready(&captain), "limit-search"), None);
    let _ = captain.run(&["task", "validate"]).refused().says(&path);
    assert_eq!(fs::read(&history).unwrap(), damaged);
}

/// Each open task, and the tasks that it needs.
const ORDER: [(&str, &[&str]); 6] = [
    ("alpha", &[]),
    ("bravo", &[]),
    ("delta", &["alpha"]),
    ("gamma", &["delta"]),
    ("kappa", &["alpha", "bravo"]),
    ("sigma", &["bravo"]),
];

#[track_caller]
fn add_the_order(captain: &Agent) {
    for (id, needs) in ORDER {
        let needs: Vec<&str> = needs.iter().flat_map(|id| ["--depends-on", id]).collect();
        add(captain, id, &needs);
    }
    add(captain, "omega", &[]);
    let _ = captain
        .run(&["task", "close", "omega", "--outcome", "cut"])
        .ok();
}

/// A worker runs each task that needs no other one.
#[track_caller]
fn the_views_show_the_order(captain: &Agent) {
    let tree = captain.run(&["task", "graph", "--tree"]).ok();
    let tree = tree.never_says("omega").stdout;
    // The place of each line that stands for a task: its line and its column.
    let spots = |id: &str| -> Vec<(usize, usize)> {
        tree.lines()
            .enumerate()
            .filter_map(|(line, text)| Some((line, *places(text, id).first()?)))
            .collect()
    };
    for (id, needs) in ORDER {
        for need in needs {
            let below = spots(id).iter().any(|(line, column)| {
                spots(need)
                    .iter()
                    .any(|(above, left)| above < line && left < column)
            });
            assert!(below, "`{id}` does not stand under `{need}` in\n{tree}");
        }
    }
    let list = captain.run(&["task", "graph"]).ok().never_says("omega");
    for text in [&tree, &list.stdout] {
        for (id, needs) in ORDER {
            let lines = lines_of(text, id).join("\n");
            let runs = needs.is_empty();
            let status = if runs { "doing" } else { "todo" };
            assert!(lines.contains(status), "`{id}` in\n{text}");
            if runs {
                assert!(lines.contains(&format!("worker-{id}")), "`{id}` in\n{text}");
            }
        }
    }
    for (id, needs) in ORDER {
        for need in needs {
            let lines = lines_of(&list.stdout, id);
            let named = lines.iter().any(|line| !places(line, need).is_empty());
            assert!(named, "`{id}` and `{need}` in {list}");
        }
    }

    let json = captain.run(&["task", "graph", "--json"]).ok().json();
    let mut shown = json["tasks"].as_array().unwrap().clone();
    shown.sort_by_key(|task| task["id"].as_str().unwrap().to_owned());
    let expected = ORDER.map(|(id, needs)| {
        let runs = needs.is_empty();
        json!({
            "id": id,
            "status": if runs { "doing" } else { "todo" },
            "soldier": runs.then(|| format!("worker-{id}")),
            "depends_on": needs,
        })
    });
    assert_eq!(shown, expected);
}

// VERIFIES tasks:views-show-the-order
#[test]
#[ignore = "The graph and the tree show the order: needs `agents-army task start` and `agents-army task show`"]
fn views_show_the_order() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_the_order(&captain);
    for id in ["alpha", "bravo"] {
        let _ = start(&world, &captain, id, &[]);
    }

    the_views_show_the_order(&captain);
}
