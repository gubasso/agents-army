//! The command `task` of the real binary, with task files that a person wrote.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use support::{Agent, Output, World};

/// The folder of the state with the files of a session.
#[track_caller]
fn folder_of(world: &World, session: &str) -> PathBuf {
    let folders = fs::read_dir(world.state_dir().join("sessions")).unwrap();
    let mut folders = folders.map(|one| one.unwrap().path());
    let is_its = |folder: &PathBuf| {
        let record = fs::read(folder.join("session.json")).unwrap();
        serde_json::from_slice::<Value>(&record).unwrap()["name"] == session
    };
    folders.find(is_its).unwrap()
}

/// Write the task file of a session as a person does.
#[track_caller]
fn write(world: &World, session: &str, text: &str) -> PathBuf {
    let file = folder_of(world, session).join("tasks.yaml");
    fs::write(&file, text).unwrap();
    file
}

/// A task in seven lines, with more lines after them.
fn task(id: &str, status: &str, more: &str) -> String {
    format!(
        "  - id: {id}\n    summary: \"The part {id}.\"\n    order: \"Do it.\"\n    \
         done_when: \"It works.\"\n    status: {status}\n{}{}{more}",
        if more.contains("depends_on") {
            ""
        } else {
            "    depends_on: []\n"
        },
        if more.contains("touches") {
            ""
        } else {
            "    touches: []\n"
        },
    )
}

const HEAD: &str = "version: 1\ntracks: []\ntasks:\n";

const RUNS: &str = "    session: worker-shop\n    dir: /tmp\n";

const CUT: &str = "    outcome: cut\n    closed_at: 2026-12-28T09:12:00Z\n";

fn ids(list: &Value) -> Vec<&str> {
    let tasks = list["tasks"].as_array().unwrap().iter();
    tasks.map(|task| task["id"].as_str().unwrap()).collect()
}

/// The cells of the lines that start with a word.
fn rows<'a>(output: &'a Output, first: &str) -> Vec<Vec<&'a str>> {
    let lines = output.stdout.lines().map(|line| line.split('\t').collect());
    lines.filter(|row: &Vec<&str>| row[0] == first).collect()
}

/// A project with two domains, two tracks, and a task in each status.
fn work() -> String {
    let mut text = "version: 1\n\
         domains:\n\
         \x20 - id: search\n    summary: \"The index and the words.\"\n\
         \x20 - id: checkout\n    summary: |\n      The cart.\n      The order mail.\n\
         tracks:\n\
         \x20 - id: login\n    domain: checkout\n    summary: \"The login.\"\n    dir: ~/shop@login\n\
         \x20 - id: docs\n    summary: \"The pages.\"\n    dir: /work/docs\n\
         tasks:\n"
        .to_owned();
    let shared = "    touches: [src/a.rs]\n";
    text += &task("cut-it", "closed", &format!("    track: gone\n{CUT}"));
    text += &task("draw-it", "todo", &format!("    track: login\n{shared}"));
    text += &task("name-it", "review", &format!("    domain: search\n{RUNS}"));
    text += &task("write-it", "todo", &format!("    track: docs\n{shared}"));
    text += &task("test-it", "doing", &format!("    track: login\n{RUNS}"));
    text += &task("send-it", "todo", "    depends_on: [cut-it, draw-it]\n");
    text += &task("fix-a-typo", "todo", "");
    text
}

// VERIFIES tasks:list-shows-by-status
// VERIFIES tasks:domain-says-what-belongs
#[test]
fn the_list_has_the_domains_first_and_then_the_tasks_by_status() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let file = write(&world, "captain-shop", &work());

    let json = captain.run(&["task", "list", "--json"]).ok().json();
    let domains = json!([
        { "id": "search", "summary": "The index and the words.", "open": 1 },
        { "id": "checkout", "summary": "The cart.\nThe order mail.\n", "open": 2 },
    ]);
    assert_eq!(json["domains"], domains);
    let by_status = [
        "draw-it",
        "write-it",
        "send-it",
        "fix-a-typo",
        "test-it",
        "name-it",
        "cut-it",
    ];
    assert_eq!(ids(&json), by_status);
    let one = json["tasks"].as_array().unwrap();
    let expected = json!({
        "id": "draw-it", "track": "login", "domain": "checkout", "branch": null, "agent": null,
        "summary": "The part draw-it.", "order": "Do it.", "done_when": "It works.",
        "status": "todo", "depends_on": [], "touches": ["src/a.rs"], "waits_for": [],
        "session": null, "dir": null, "note": null, "outcome": null, "closed_at": null,
        "successor": null, "ready": true, "blocked_by": [],
    });
    assert_eq!(one[0], expected);
    assert_eq!(one[2]["blocked_by"], json!(["cut-it", "draw-it"]));
    assert_eq!(one[2]["ready"], false);
    assert_eq!(one[4]["ready"], false);

    let text = captain.run(&["task", "list"]).ok();
    let lines: Vec<&str> = text.stdout.lines().collect();
    assert_eq!(lines[0], "search\tThe index and the words.\t1");
    assert_eq!(lines[1], "checkout\tThe cart. The order mail.\t2");
    assert_eq!(lines.len(), 9, "{text}");
    let blocked = "todo\tsend-it\t-\t-\tcut-it (cut), draw-it\tThe part send-it.";
    assert_eq!(lines[4], blocked);
    assert_eq!(
        rows(&text, "doing")[0][1..5],
        ["test-it", "login", "worker-shop", "-"]
    );

    // A filter changes the tasks, and never the domains.
    for (filter, expected) in [
        (
            &["--status", "review", "--status", "doing"][..],
            &["test-it", "name-it"][..],
        ),
        (&["--track", "login"], &["draw-it", "test-it"]),
        (&["--domain", "search"], &["name-it"]),
        (&["--domain", "checkout", "--status", "todo"], &["draw-it"]),
    ] {
        let words = [&["task", "list", "--json"][..], filter].concat();
        let list = captain.run(&words).ok().json();
        assert_eq!(ids(&list), expected, "{filter:?}");
        assert_eq!(list["domains"], domains);
    }
    for option in ["--track", "--domain"] {
        let _ = captain
            .run(&["task", "list", option, "logn"])
            .refused()
            .error_says("logn");
        for wrong in ["", "Not An Id"] {
            let _ = captain.run(&["task", "list", option, wrong]).ends_with(2);
        }
    }
    for wrong in [
        &["--status", "late"][..],
        &["--status", ""],
        &["--owner", ""],
    ] {
        let _ = captain
            .run(&[&["task", "list"][..], wrong].concat())
            .ends_with(2);
    }
    assert_eq!(fs::read_to_string(file).unwrap(), work());
}

// VERIFIES tasks:ready-tasks-by-track
// VERIFIES tasks:worker-stays-in-its-track
#[test]
fn the_ready_tasks_stand_by_track() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = write(&world, "captain-shop", &work());
    let login = world.path("~/shop@login").display().to_string();
    let ready = |worker: Value| {
        json!({
            "schema_version": 1,
            "tracks": [
                { "id": "login", "dir": login, "worker": worker, "ready": ["draw-it"] },
                { "id": "docs", "dir": "/work/docs", "worker": null, "ready": ["write-it"] },
            ],
            "no_track": ["fix-a-typo"],
            "blocked": [{ "id": "send-it", "by": ["cut-it", "draw-it"] }],
            "shared_paths": [{ "path": "src/a.rs", "tracks": ["login", "docs"] }],
        })
    };
    let shown = || captain.run(&["task", "ready", "--json"]).ok().json();
    // No session has the name of the worker, and then one runs.
    assert_eq!(shown(), ready(Value::Null));
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    assert_eq!(shown(), ready(json!("worker-shop")));

    let text = captain.run(&["task", "ready"]).ok();
    let lines: Vec<&str> = text.stdout.lines().collect();
    let expected = [
        &format!("ready\tlogin\t{login}\tworker-shop\tdraw-it\tThe part draw-it."),
        "ready\tdocs\t/work/docs\t-\twrite-it\tThe part write-it.",
        "ready\t-\t-\t-\tfix-a-typo\tThe part fix-a-typo.",
        "blocked\tsend-it\tcut-it (cut), draw-it",
    ];
    assert_eq!(lines, expected);
    let warnings = text
        .stderr
        .lines()
        .filter(|line| line.starts_with("warning: "));
    assert_eq!(warnings.count(), 1, "{text}");
    let _ = text.error_says("login, docs").error_says("src/a.rs");

    worker.end();
    world.wait_for_session("worker-shop", "state", "ended");
    assert_eq!(shown(), ready(Value::Null));
}

// VERIFIES tasks:ready-tasks-by-track
#[test]
fn the_home_in_a_folder_of_a_track_is_the_one_of_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let home = world.path("~").display().to_string();
    let dirs = [
        ("~", home.clone()),
        ("~/", home.clone()),
        ("~//shop", format!("{home}/shop")),
        ("/~/shop", "/~/shop".to_owned()),
    ];
    let mut text = "version: 1\ntracks:\n".to_owned();
    let mut tasks = "tasks:\n".to_owned();
    for (number, (dir, _)) in dirs.iter().enumerate() {
        let track = format!("  - {{id: t{number}, summary: x, dir: \"{dir}\"}}\n");
        text += &track;
        tasks += &task(
            &format!("a{number}"),
            "todo",
            &format!("    track: t{number}\n"),
        );
    }
    let _ = write(&world, "captain-shop", &(text + &tasks));
    let shown = captain.run(&["task", "ready", "--json"]).ok().json();
    let shown = shown["tracks"].as_array().unwrap().iter();
    let shown: Vec<&str> = shown.map(|one| one["dir"].as_str().unwrap()).collect();
    assert_eq!(shown, dirs.map(|(_, full)| full));
}

// VERIFIES tasks:validate-names-each-problem
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_file_with_deep_brackets_does_not_end_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let deep = "[".repeat(100_000);
    let file = write(&world, "captain-shop", &format!("{HEAD}  - {deep}\n"));
    let pid = world.service.pid();
    let place = format!("{}:4: ", file.display());
    let shown = captain.run(&["task", "validate"]).ends_with(1);
    let _ = shown
        .says(&place)
        .says("16 levels")
        .says("Take brackets out");
    let refused = captain.run(&["task", "list"]).ends_with(1);
    let _ = refused.error_says(&place).error_says("next: ");
    let _ = world.user(&["doctor", "service"]).ends_with(1);
    assert!(pid.is_some() && world.service.pid() == pid);
}

// VERIFIES tasks:validate-names-each-problem
#[test]
fn a_task_file_above_the_limit_names_the_limit() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let note = format!("# {}\n", "x".repeat(1024 * 1024));
    let file = write(&world, "captain-shop", &format!("{note}{HEAD}"));
    let place = format!("{}:1: ", file.display());
    let shown = captain.run(&["task", "validate"]).ends_with(1);
    let _ = shown.says(&place).says("1048576 bytes");
    let _ = captain.run(&["task", "list"]).ends_with(1);
    let doctor = world.user(&["doctor", "service"]).ends_with(1);
    let _ = doctor.says(&file.display().to_string());
}

// VERIFIES tasks:readiness-is-computed
// VERIFIES questions:waiting-task-is-blocked
#[test]
fn an_answered_question_settles_its_entry() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let question = captain.ask("Which way?");
    let entry = format!("decision:{question}");
    let waits = format!("    waits_for: [\"{entry}\", \"decision:d99\"]\n");
    let only = format!("    waits_for: [\"{entry}\"]\n");
    let text = [
        HEAD,
        &task("north", "todo", &waits),
        &task("south", "todo", &only),
        &task("west", "doing", &format!("{RUNS}{only}")),
    ];
    let _ = write(&world, "captain-shop", &text.concat());
    let list = || captain.run(&["task", "list", "--json"]).ok().json()["tasks"].clone();
    let before = list();
    assert_eq!(before[0]["blocked_by"], json!([entry, "decision:d99"]));
    assert_eq!(before[1]["blocked_by"], json!([entry]));
    assert_eq!(before[2]["blocked_by"], json!([entry]));
    let text = captain.run(&["task", "ready"]).ok();
    let cause = format!("{entry}, decision:d99 (no question has this id)");
    assert_eq!(rows(&text, "blocked")[0], ["blocked", "north", &cause]);

    let _ = world.user(&["answer", &question, "2"]).ok();
    let after = list();
    assert_eq!(after[0]["blocked_by"], json!(["decision:d99"]));
    assert_eq!(after[1]["ready"], true);
    assert_eq!(after[2]["blocked_by"], json!([]));
    assert_eq!(after[2]["ready"], false);

    world.service.stop();
    let record = world.state_dir().join("questions/1.json");
    fs::write(record, "[{").unwrap();
    world.start_service();
    let text = captain.run(&["task", "ready"]).ok();
    let shown = &rows(&text, "blocked")[1][2];
    let cause = format!("{entry} (the record of the question is damaged)");
    assert_eq!(shown, &cause);
}

// VERIFIES tasks:validate-names-each-problem
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_file_with_a_problem_names_each_line_and_shows_no_task() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let other = world.open("captain-blog", "captain", &world.project("blog").dir);
    let _ = write(
        &world,
        "captain-blog",
        &[HEAD, &task("fine", "todo", "")].concat(),
    );
    let _ = captain.run(&["task", "validate"]).ok();
    let text = [
        HEAD,
        &task("north", "todo", ""),
        &task("south", "todo", "    depends_on: [nowhere]\n"),
        &task("north", "todo", ""),
    ]
    .concat();
    let file = write(&world, "captain-shop", &text);
    let path = file.display().to_string();
    let before = world.snapshot("~/.local/state/agents-army/sessions");

    let shown = captain.run(&["task", "validate"]).ends_with(1);
    let lines: Vec<&str> = shown.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{shown}");
    assert!(lines[0].starts_with(&format!("{path}:17: ")), "{shown}");
    assert!(lines[0].contains("nowhere"), "{shown}");
    assert!(lines[1].starts_with(&format!("{path}:18: ")), "{shown}");
    let json = captain
        .run(&["task", "validate", "--json"])
        .ends_with(1)
        .json();
    let problems = json["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 2, "{json}");
    assert_eq!(problems[0]["file"], path);
    assert_eq!(problems[0]["line"], 17);
    let of_the_user = world.user(&["task", "validate", "--owner", "captain-shop"]);
    assert_eq!(of_the_user.ends_with(1).stdout, shown.stdout);

    for view in ["list", "ready"] {
        let refused = captain.run(&["task", view]).ends_with(1);
        assert_eq!(refused.stdout, "");
        let _ = refused.error_says(&shown.stdout).error_says("next: ");
        let refused = captain.run(&["task", view, "--json"]).ends_with(1);
        let _ = refused.clone().error_says(&shown.stdout);
        assert_eq!(refused.json()["error"]["code"], "tasks/problem");
        assert_eq!(refused.json()["tasks"], Value::Null);
        let _ = other.run(&["task", view]).ok().says("fine");
    }
    assert_eq!(
        world.snapshot("~/.local/state/agents-army/sessions"),
        before
    );

    // A file that nobody can read stops only itself too.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    for view in ["validate", "list", "ready"] {
        let _ = captain.run(&["task", view]).ends_with(1).says(&path);
        let _ = other.run(&["task", view]).ok();
    }
}

// VERIFIES tasks:one-owner-per-file
#[test]
fn each_caller_reads_only_the_files_below_it() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let nobody = |run: &dyn Fn(&[&str]) -> Output| {
        for view in ["list", "ready", "validate"] {
            let _ = run(&["task", view])
                .ends_with(2)
                .error_says("no task file exists");
        }
    };
    nobody(&|words| world.user(words));
    nobody(&|words| general.run(words));

    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let below = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let worker = world.open_under(&below, "worker-shop", "worker", &shop.dir);
    let aide = world.open_under(&captain, "aide-captain-shop-x", "aide", &shop.dir);

    // An owner with no file has an empty one, and the look creates none.
    let empty = json!({ "schema_version": 1, "tasks": [], "domains": [] });
    assert_eq!(captain.run(&["task", "list", "--json"]).ok().json(), empty);
    let ready = captain.run(&["task", "ready", "--json"]).ok().json();
    let expected = json!({
        "schema_version": 1, "tracks": [], "no_track": [], "blocked": [], "shared_paths": []
    });
    assert_eq!(ready, expected);
    for view in ["list", "ready", "validate"] {
        assert_eq!(captain.run(&["task", view]).ok().stdout, "");
    }
    assert!(
        !folder_of(&world, "captain-shop")
            .join("tasks.yaml")
            .exists()
    );
    nobody(&|words| world.user(words));

    let _ = write(
        &world,
        "lieutenant-shop",
        &[HEAD, &task("fine", "todo", "")].concat(),
    );
    let of = |owner: &'static str| ["task", "list", "--owner", owner];
    let shows = |agent: &Agent, owner| {
        let _ = agent.run(&of(owner)).ok().says("fine");
    };
    for agent in [&general, &captain, &below] {
        shows(agent, "lieutenant-shop");
    }
    let _ = world.user(&of("lieutenant-shop")).ok().says("fine");
    let _ = below.run(&["task", "list"]).ok().says("fine");
    for view in ["list", "ready", "validate"] {
        let _ = world
            .user(&["task", view])
            .ends_with(2)
            .error_says("`lieutenant-shop`");
        let _ = general
            .run(&["task", view])
            .ends_with(2)
            .error_says("`lieutenant-shop`");
        for (agent, rank) in [(&worker, "a worker"), (&aide, "an aide")] {
            let refused = agent.run(&["task", view]).ends_with(1).error_says(rank);
            let _ = refused.never_says("--owner");
        }
        let _ = worker.run(&["task", view]).error_says("agents-army whoami");
    }
    for (agent, owner) in [
        (&worker, "lieutenant-shop"),
        (&aide, "lieutenant-shop"),
        (&below, "captain-shop"),
    ] {
        let _ = agent.run(&of(owner)).ends_with(1).error_says(owner);
    }
    let _ = world
        .user(&of("worker-shop"))
        .ends_with(1)
        .error_says("a worker");
    let _ = world
        .user(&of("lieutenant"))
        .ends_with(1)
        .error_says("lieutenant");
}

// VERIFIES tasks:one-owner-per-file
#[test]
fn an_error_names_only_the_files_that_the_caller_can_read() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let colonel = world.open_under(&general, "colonel-shop", "colonel", &shop.dir);
    let _ = world.open_under(&colonel, "captain-shop", "captain", &shop.dir);
    let blog = world.project("blog");
    let _ = world.open_under(&general, "captain-blog", "captain", &blog.dir);
    for owner in ["captain-shop", "captain-blog"] {
        let _ = write(&world, owner, &[HEAD, &task("fine", "todo", "")].concat());
    }
    let refused = colonel.run(&["task", "list"]).ends_with(2);
    let _ = refused
        .error_says("`captain-shop`")
        .never_says("captain-blog");
    let refused = general.run(&["task", "list"]).ends_with(2);
    let _ = refused
        .error_says("`captain-shop`")
        .error_says("`captain-blog`");
}

// VERIFIES tasks:history-keeps-each-change
#[test]
fn the_history_decides_only_its_own_case() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let runs = format!("    depends_on: [first]\n{RUNS}");
    let early = [
        HEAD,
        &task("first", "todo", ""),
        &task("after", "doing", &runs),
    ]
    .concat();
    let file = write(&world, "captain-shop", &early);
    let history = file.with_file_name("task-history.json");
    let path = history.display().to_string();
    let _ = captain
        .run(&["task", "validate"])
        .ends_with(1)
        .says(":15: ");

    // The owner opened the task again, after it was done or cut.
    let was = |outcome: &str| {
        let close = json!({
            "at": "2026-12-28T09:12:00Z", "by": "captain-shop", "from": "review", "to": "closed",
            "outcome": outcome,
        });
        let reopen = json!({
            "at": "2026-12-28T09:13:00Z", "by": "captain-shop", "from": "closed", "to": "todo",
        });
        fs::write(&history, json!({ "first": [close, reopen] }).to_string()).unwrap();
        captain.run(&["task", "validate"])
    };
    let _ = was("cut").ends_with(1).says(":15: ");
    let _ = was("done").ok();
    let _ = captain.run(&["task", "list"]).ok().says("after");

    fs::write(&history, "{\n\"first\": [{").unwrap();
    for view in ["list", "ready"] {
        let shown = captain.run(&["task", view]).ok().says("first");
        let _ = shown.error_says("warning: ").error_says(&path);
    }
    let shown = captain.run(&["task", "validate"]).ends_with(1);
    assert_eq!(shown.stdout.lines().count(), 1, "{shown}");
    let _ = shown.says(&format!("{path}:2: "));
    // Without that case, no view needs the history.
    let _ = write(
        &world,
        "captain-shop",
        &[HEAD, &task("first", "todo", "")].concat(),
    );
    for view in ["list", "ready"] {
        let shown = captain.run(&["task", view]).ok().says("first");
        assert_eq!(shown.stderr, "");
    }
    let _ = captain.run(&["task", "validate"]).ends_with(1).says(&path);
    // The own problem of the task file still counts.
    let twice = [HEAD, &task("first", "todo", ""), &task("first", "todo", "")].concat();
    let _ = write(&world, "captain-shop", &twice);
    let _ = captain
        .run(&["task", "ready"])
        .ends_with(1)
        .error_says(":11: ");
    let shown = captain.run(&["task", "validate"]).ends_with(1);
    assert_eq!(shown.stdout.lines().count(), 2, "{shown}");
    assert_eq!(fs::read_to_string(&history).unwrap(), "{\n\"first\": [{");
}

// VERIFIES tasks:readiness-is-computed
#[test]
fn an_entry_of_a_person_counts_from_the_last_change_before_the_first_look() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = task("north", "todo", "    waits_for: [reboot]\n");
    let file = write(&world, "captain-shop", &[HEAD, &north].concat());
    let changed_at = |seconds: u64| {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(time)
            .unwrap();
    };
    let moments = file.with_file_name("task-restarts.json");
    let kept = || -> Value { serde_json::from_slice(&fs::read(&moments).unwrap()).unwrap() };
    changed_at(1_000_000_000);
    // The check changes nothing.
    let _ = captain.run(&["task", "validate"]).ok();
    assert!(!moments.exists());
    let _ = captain.run(&["task", "list"]).ok();
    assert_eq!(kept()["north"]["at"], "2001-09-09T01:46:40Z");
    fs::remove_file(&moments).unwrap();
    let ready = || captain.run(&["task", "ready", "--json"]).ok().json();
    assert_eq!(
        ready()["blocked"],
        json!([{ "id": "north", "by": ["reboot"] }])
    );
    let first = kept();
    assert_eq!(first["north"]["at"], "2001-09-09T01:46:40Z");
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
    assert_eq!(first["north"]["boot"], boot.trim());

    // A later change moves only the moment of a new entry.
    let south = task("south", "todo", "    waits_for: [reboot]\n");
    fs::write(&file, [HEAD, &north, &south].concat()).unwrap();
    changed_at(1_100_000_000);
    let _ = ready();
    let second = kept();
    assert_eq!(second["north"], first["north"]);
    assert_eq!(second["south"]["at"], "2004-11-09T11:33:20Z");
    fs::write(&file, [HEAD, &task("north", "todo", ""), &south].concat()).unwrap();
    let _ = ready();
    assert_eq!(kept(), json!({ "south": second["south"] }));

    fs::write(&moments, "[").unwrap();
    let _ = ready();
    assert_eq!(fs::read_to_string(&moments).unwrap(), "[");
}
