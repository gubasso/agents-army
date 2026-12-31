//! The command `task` of the real binary, with task files that a person wrote.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

use serde_json::{Value, json};
use support::{Agent, Output, World};

/// The folder of the state with the files of a soldier.
#[track_caller]
fn folder_of(world: &World, soldier: &str) -> PathBuf {
    let folders = fs::read_dir(world.state_dir().join("soldiers")).unwrap();
    let mut folders = folders.map(|one| one.unwrap().path());
    let is_its = |folder: &PathBuf| {
        let record = fs::read(folder.join("soldier.json")).unwrap();
        serde_json::from_slice::<Value>(&record).unwrap()["name"] == soldier
    };
    folders.find(is_its).unwrap()
}

/// Write the task file of a soldier as a person does.
#[track_caller]
fn write(world: &World, soldier: &str, text: &str) -> PathBuf {
    let file = folder_of(world, soldier).join("tasks.yaml");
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

const RUNS: &str = "    soldier: worker-shop\n    dir: /tmp\n";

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
        "soldier": null, "dir": null, "note": null, "outcome": null, "closed_at": null,
        "successor": null, "ready": true, "blocked_by": [],
    });
    assert_eq!(one[0], expected);
    assert_eq!(one[2]["blocked_by"], json!(["cut-it", "draw-it"]));
    assert_eq!(one[2]["ready"], false);
    assert_eq!(one[4]["ready"], false);

    let text = captain.run(&["task", "list"]).ok();
    let lines: Vec<&str> = text.stdout.lines().collect();
    assert_eq!(lines[0], "search\tThe index and the words.\t1");
    assert_eq!(lines[1], "checkout\tThe cart.\\nThe order mail.\\n\t2");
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
    // No soldier has the name of the worker, and then one runs.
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
    world.wait_for_soldier("worker-shop", "state", "ended");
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

/// A comment that brings a text to this size.
fn filled(text: &str, size: usize) -> String {
    format!("{text}#{}\n", "x".repeat(size - text.len() - 2))
}

const MIB: usize = 1024 * 1024;

// VERIFIES tasks:validate-names-each-problem
#[test]
fn a_task_file_above_the_limit_names_its_size() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let text = [HEAD, &task("north", "todo", "")].concat();
    let file = write(&world, "captain-shop", &filled(&text, 2 * MIB));
    let _ = captain.run(&["task", "list"]).ok().says("north");
    let large = filled(&text, 2 * MIB + 1);
    fs::write(&file, &large).unwrap();
    let start = format!("{}: it has 2097153 bytes", file.display());
    let shown = captain.run(&["task", "validate"]).ends_with(1);
    let shown = shown.says(&start).says("2097152 bytes").says("by hand");
    assert_eq!(shown.stdout.lines().count(), 1);
    let json = captain.run(&["task", "validate", "--json"]).ends_with(1);
    assert_eq!(json.json()["problems"][0]["line"], Value::Null);
    for words in [
        &["task", "list"][..],
        &["task", "ready"],
        &adding("south", &[]),
        &["task", "close", "north", "--outcome", "cut"],
    ] {
        let refused = captain.run(words).ends_with(1).error_says(&start);
        assert_eq!(refused.stdout, "");
    }
    let is_the_same = fs::read_to_string(&file).unwrap() == large;
    assert!(is_the_same);
    let doctor = world.user(&["doctor", "service"]).ends_with(1);
    let _ = doctor.says(&file.display().to_string());
}

/// Each file has at most 2 MiB, and its aliases repeat the rest.
// VERIFIES tasks:validate-names-each-problem
#[test]
fn a_large_task_file_counts_its_values_and_its_text() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = "summary: x, done_when: x, status: todo, depends_on: []";
    let of = |order: &str, touches: &str| {
        format!("{HEAD}- {{id: north, {north}, order: {order}, touches: [{touches}]}}\n")
    };
    let long = |name: &str, size: usize| format!("&{name} {}", "x".repeat(size));
    // 190,000 values with 15 MiB of text.
    let paths = format!(
        "{},{}{}",
        long("p", MIB),
        "*p,".repeat(14),
        "x,".repeat(189_900)
    );
    let inside = of("x", &paths);
    let file = write(&world, "captain-shop", &inside);
    let _ = captain.run(&["task", "validate"]).ok();

    let values = of("x", &"x,".repeat(400_001));
    let text = of("x", &format!("{},{}", long("p", MIB), "*p,".repeat(32)));
    // The full name of a tag is text too.
    let name = format!("%TAG !x! {}\n---\n", "x".repeat(350));
    let tags = format!("{name}{}", of("x", &"!x!a x,".repeat(120_000)));
    for (wrong, cause) in [
        (values, "more than 200,000 values"),
        (text, "more than 16 MiB of text"),
        (tags, "more than 16 MiB of text"),
    ] {
        assert!(wrong.len() <= 2 * MIB, "{}", wrong.len());
        fs::write(&file, &wrong).unwrap();
        let shown = captain.run(&["task", "validate"]).ends_with(1);
        let _ = shown.says(&file.display().to_string()).says(cause);
        let is_the_same = fs::read_to_string(&file).unwrap() == wrong;
        assert!(is_the_same, "{cause}");
    }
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
    let before = world.snapshot("~/.local/state/agents-army/soldiers");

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
        world.snapshot("~/.local/state/agents-army/soldiers"),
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
        fs::write(
            &history,
            json!({ "changes": { "first": [close, reopen] } }).to_string(),
        )
        .unwrap();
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

/// The words that add a task with texts of its own.
fn adding<'a>(id: &'a str, more: &[&'a str]) -> Vec<&'a str> {
    let words = ["task", "add", id, "--summary", "A part."];
    let texts = ["--order", "Do it.", "--done-when", "It works."];
    [&words[..], &texts, more].concat()
}

/// The task with an id, by `task list --json`.
#[track_caller]
fn listed(owner: &Agent, id: &str) -> Value {
    let list = owner.run(&["task", "list", "--json"]).ok().json();
    let mut tasks = list["tasks"].as_array().unwrap().iter();
    let task = tasks.find(|task| task["id"] == id);
    task.unwrap_or_else(|| panic!("no `{id}` in {list}"))
        .clone()
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_command_changes_only_what_it_names() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let done = captain.run(&adding("north", &[])).ok();
    assert_eq!(done.stdout, "The task `north` was added.\n");
    let more = [
        "--depends-on",
        "north",
        "--touches",
        "src/a.rs",
        "--touches",
        "src/b.rs",
        "--waits-for",
        "decision:d9",
        "--branch",
        "side",
        "--agent",
        "robin",
        "--note",
        "- Slowly: # now",
    ];
    let mut words = adding("south", &more);
    words[6] = "-";
    let order = "First this.\n\n  - Then that.\n";
    let _ = captain.run_with_stdin(&words, order).ok();
    let mut expected = json!({
        "id": "south", "track": null, "domain": null, "branch": "side", "agent": "robin",
        "summary": "A part.", "order": order, "done_when": "It works.", "status": "todo",
        "depends_on": ["north"], "touches": ["src/a.rs", "src/b.rs"],
        "waits_for": ["decision:d9"], "soldier": null, "dir": null, "note": "- Slowly: # now",
        "outcome": null, "closed_at": null, "successor": null, "ready": false,
        "blocked_by": ["north", "decision:d9"],
    });
    assert_eq!(listed(&captain, "south"), expected);

    let edit = |more: &[&str]| captain.run(&[&["task", "edit", "south"], more].concat());
    let _ = edit(&["--summary", "Less.", "--touches", "src/c.rs"]).ok();
    expected["summary"] = json!("Less.");
    expected["touches"] = json!(["src/c.rs"]);
    assert_eq!(listed(&captain, "south"), expected);

    // An empty value takes an optional field away.
    for option in [
        "--branch",
        "--agent",
        "--note",
        "--depends-on",
        "--touches",
        "--waits-for",
    ] {
        let _ = edit(&[option, ""]).ok();
    }
    for field in ["branch", "agent", "note"] {
        expected[field] = Value::Null;
    }
    for field in ["depends_on", "touches", "waits_for", "blocked_by"] {
        expected[field] = json!([]);
    }
    expected["ready"] = json!(true);
    assert_eq!(listed(&captain, "south"), expected);
    let _ = captain.run(&["task", "remove", "north"]).ok();
    let file = folder_of(&world, "captain-shop").join("tasks.yaml");
    let text = fs::read_to_string(file).unwrap();
    assert!(!text.contains("north"), "{text}");
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_refused_command_leaves_the_file_as_it_is() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = captain.run(&adding("north", &[])).ok();
    let _ = captain
        .run(&adding("south", &["--depends-on", "north"]))
        .ok();
    let edit = |more: &[&str]| captain.run(&[&["task", "edit", "south"], more].concat());
    let before = world.snapshot("~/.local/state/agents-army/soldiers");
    let unchanged = |output: Output, code: i32, text: &str| {
        let _ = output.ends_with(code).error_says(text);
        let after = world.snapshot("~/.local/state/agents-army/soldiers");
        assert_eq!(after, before);
    };
    let circle = ["task", "edit", "north", "--depends-on", "south"];
    unchanged(captain.run(&circle), 1, "`north`, `south`, `north`");
    unchanged(edit(&["--depends-on", "nowhere"]), 1, "nowhere");
    unchanged(edit(&["--track", "nowhere"]), 1, "nowhere");
    unchanged(edit(&["--domain", "nowhere"]), 1, "nowhere");
    unchanged(edit(&["--touches", "/etc/hosts"]), 1, "/etc/hosts");
    unchanged(captain.run(&["task", "remove", "north"]), 1, "`south`");
    unchanged(captain.run(&["task", "remove", "nroth"]), 1, "`north`");
    unchanged(captain.run(&adding("north", &[])), 1, "`north`");
    for (option, value, text) in [
        ("--summary", "One.\nTwo.", "line"),
        ("--summary", "", "--summary"),
        ("--order", "", "--order"),
        ("--done-when", "", "--done-when"),
        ("--waits-for", "sometime", "sometime"),
        ("--depends-on", "West Side", "dashes"),
        ("--owner", "", "--owner"),
    ] {
        unchanged(edit(&[option, value]), 2, text);
    }
    let two = ["--depends-on", "", "--depends-on", "north"];
    unchanged(edit(&two), 2, "--depends-on");
    let empty = captain.run_with_stdin(&["task", "edit", "south", "--order", "-"], "");
    unchanged(empty, 2, "stdin");
    for option in [
        "--track",
        "--domain",
        "--branch",
        "--agent",
        "--note",
        "--depends-on",
        "--touches",
        "--waits-for",
    ] {
        unchanged(captain.run(&adding("west", &[option, ""])), 2, option);
    }
    unchanged(captain.run(&adding("West Side", &[])), 2, "dashes");
    // An edit with no value changes nothing.
    let _ = edit(&[]).ok();
    assert_eq!(
        world.snapshot("~/.local/state/agents-army/soldiers"),
        before
    );
}

// VERIFIES tasks:writes-are-checked-first
// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_command_corrects_a_problem_and_never_writes_over_a_damaged_file() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let circle = [
        HEAD,
        &task("north", "todo", "    depends_on: [south]\n"),
        &task("south", "todo", "    depends_on: [north]\n"),
    ]
    .concat();
    let file = write(&world, "captain-shop", &circle);
    let path = file.display().to_string();
    let text = || fs::read_to_string(&file).unwrap();
    // The old problem stays after this one, so it has its line.
    let refused = captain.run(&adding("west", &[])).ends_with(1);
    let _ = refused
        .error_says(&format!("{path}:17: "))
        .error_says("tasks/problem");
    assert_eq!(text(), circle);
    let edit = ["task", "edit", "south", "--depends-on", ""];
    let _ = captain.run(&edit).ok();
    assert_eq!(listed(&captain, "north")["blocked_by"], json!(["south"]));

    for damaged in [
        "version: 1\ntasks: [",
        "version: 1\ntracks: []\ntasks:\n  - id: north\n",
        "version: 1\ntracks: []\ntasks: []\nspeed: 1\n",
    ] {
        fs::write(&file, damaged).unwrap();
        for words in [
            &adding("west", &[])[..],
            &["task", "edit", "north", "--summary", "x"],
            &["task", "remove", "north"],
            &["task", "close", "north", "--outcome", "cut"],
            &["domain", "add", "search", "--summary", "x"],
            &["track", "add", "login", "--summary", "x", "--dir", "/a"],
        ] {
            let refused = captain.run(words).ends_with(1);
            assert_eq!(refused.stdout, "");
            let _ = refused.error_says(&path);
            assert_eq!(text(), damaged);
        }
    }
    // Two tasks have the id, so nobody knows which one the command means.
    let twice = [HEAD, &task("north", "todo", ""), &task("north", "todo", "")].concat();
    fs::write(&file, &twice).unwrap();
    let remove = captain.run(&["task", "remove", "north"]).ends_with(1);
    let _ = remove.error_says(&format!("{path}:11: "));
    assert_eq!(text(), twice);
}

// VERIFIES tasks:one-owner-per-file
#[test]
fn only_the_owner_and_the_user_change_a_file() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let below = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let worker = world.open_under(&below, "worker-shop", "worker", &shop.dir);
    let of = |owner: &'static str| ["--owner", owner];
    // The first task creates the file.
    let _ = below.run(&adding("fine", &[])).ok();
    let _ = world.user(&adding("late", &of("lieutenant-shop"))).ok();
    let _ = world.user(&adding("early", &of("captain-shop"))).ok();
    let _ = captain.run(&adding("own", &of("captain-shop"))).ok();
    let before = world.snapshot("~/.local/state/agents-army/soldiers");

    let refuses = |agent: &Agent, words: &[&str], code: i32, text: &str| {
        let _ = agent.run(words).ends_with(code).error_says(text);
    };
    for agent in [&general, &captain, &worker] {
        for words in [
            &adding("idea", &[])[..],
            &["task", "edit", "fine", "--summary", "x"],
            &["task", "remove", "fine"],
            &["task", "close", "fine", "--outcome", "cut"],
            &["domain", "add", "search", "--summary", "x"],
            &["track", "add", "login", "--summary", "x", "--dir", "/a"],
        ] {
            let words = [words, &of("lieutenant-shop")].concat();
            refuses(agent, &words, 1, "`lieutenant-shop` can change it");
        }
    }
    refuses(
        &worker,
        &adding("idea", &[]),
        1,
        "a worker owns no task file",
    );
    refuses(&general, &adding("idea", &[]), 2, "`captain-shop`");
    let user = world.user(&adding("idea", &[])).ends_with(2);
    let _ = user
        .error_says("`captain-shop`")
        .error_says("`lieutenant-shop`");
    let after = world.snapshot("~/.local/state/agents-army/soldiers");
    assert_eq!(after, before);
    let names = |owner: &Agent| {
        let list = owner.run(&["task", "list", "--json"]).ok().json();
        let mut names: Vec<String> = ids(&list).into_iter().map(ToOwned::to_owned).collect();
        names.sort();
        names
    };
    assert_eq!(names(&below), ["fine", "late"]);
    assert_eq!(names(&captain), ["early", "own"]);
}

// VERIFIES tasks:status-changes-follow-the-table
// VERIFIES tasks:reshaped-names-its-successor
// VERIFIES tasks:history-keeps-each-change
#[test]
fn a_task_that_nobody_does_closes_with_a_record() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for id in ["store-it", "use-it", "cut-it"] {
        let _ = captain.run(&adding(id, &[])).ok();
    }
    let _ = captain
        .run(&adding("login", &["--depends-on", "store-it"]))
        .ok();
    let folder = folder_of(&world, "captain-shop");
    let close = |id: &str, more: &[&str]| captain.run(&[&["task", "close", id], more].concat());
    let before = world.snapshot("~/.local/state/agents-army/soldiers");
    for (more, code, text) in [
        (&[][..], 1, "`todo`"),
        (&["--outcome", "done"], 1, "`todo`"),
        (&["--outcome", "reshaped"], 2, "--successor"),
        (
            &["--outcome", "cut", "--successor", "use-it"],
            2,
            "successor",
        ),
        (
            &["--outcome", "reshaped", "--successor", "nowhere"],
            1,
            "nowhere",
        ),
        (
            &["--outcome", "reshaped", "--successor", "store-it"],
            1,
            "own successor",
        ),
        (&["--outcome", "late"], 2, "late"),
    ] {
        let _ = close("store-it", more).ends_with(code).error_says(text);
    }
    let _ = close("nowhere", &["--outcome", "cut"]).ends_with(1);
    let after = world.snapshot("~/.local/state/agents-army/soldiers");
    assert_eq!(after, before);

    let as_reshaped = ["--outcome", "reshaped", "--successor", "use-it"];
    let done = close("store-it", &as_reshaped).ok();
    assert_eq!(
        done.stdout,
        "The task `store-it` is closed as `reshaped`.\n"
    );
    let closed = listed(&captain, "store-it");
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["outcome"], "reshaped");
    assert_eq!(closed["successor"], "use-it");
    assert_eq!(listed(&captain, "login")["depends_on"], json!(["use-it"]));
    let of_the_user = [
        "task",
        "close",
        "cut-it",
        "--outcome",
        "cut",
        "--owner",
        "captain-shop",
    ];
    let _ = world.user(&of_the_user).ok();
    let _ = close("cut-it", &["--outcome", "cut"])
        .ends_with(1)
        .error_says("`closed`");

    let history = fs::read(folder.join("task-history.json")).unwrap();
    let history: Value = serde_json::from_slice(&history).unwrap();
    let record = |at: &Value, by: &str, outcome: &str| {
        json!([{ "at": at, "by": by, "from": "todo", "to": "closed", "outcome": outcome,
            "reason": null }])
    };
    let cut = listed(&captain, "cut-it");
    let expected = json!({
        "store-it": record(&closed["closed_at"], "captain-shop", "reshaped"),
        "cut-it": record(&cut["closed_at"], "user", "cut"),
    });
    assert_eq!(history, json!({ "changes": expected }));
}

// VERIFIES tasks:history-keeps-each-change
#[test]
fn a_new_task_has_no_history_of_an_earlier_one() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = [HEAD, &task("north", "todo", "")].concat();
    let file = write(&world, "captain-shop", &north);
    let history = file.with_file_name("task-history.json");
    let change = |from: &str, to: &str, outcome: Value| {
        json!({ "at": "2026-12-28T09:12:00Z", "by": "user", "from": from, "to": to,
                "outcome": outcome })
    };
    let changes = json!([
        change("review", "closed", json!("done")),
        change("closed", "todo", Value::Null),
    ]);
    let keep = || {
        fs::write(
            &history,
            json!({ "changes": { "north": changes } }).to_string(),
        )
        .unwrap();
    };
    let kept = || -> Value { serde_json::from_slice(&fs::read(&history).unwrap()).unwrap() };
    keep();
    let _ = captain.run(&["task", "edit", "north", "--note", "x"]).ok();
    assert_eq!(kept()["changes"]["north"].as_array().unwrap().len(), 2);
    let _ = captain.run(&["task", "remove", "north"]).ok();
    assert_eq!(kept(), json!({ "changes": {} }));
    // A person took the task out of the file, and a command adds it again.
    keep();
    let _ = captain.run(&adding("north", &[])).ok();
    assert_eq!(kept(), json!({ "changes": {} }));
}

// VERIFIES service:failure-loses-nothing
// VERIFIES tasks:history-keeps-each-change
#[test]
fn the_file_the_history_and_the_question_change_together() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = [HEAD, &task("north", "todo", "")].concat();
    let file = write(&world, "captain-shop", &north);
    let history = file.with_file_name("task-history.json");
    let earlier = json!({ "changes": { "north": [
        { "at": "2026-12-28T09:12:00Z", "by": "user", "from": "review", "to": "closed",
          "outcome": "done" },
        { "at": "2026-12-28T09:13:00Z", "by": "user", "from": "closed", "to": "todo",
          "outcome": null },
    ] } });
    fs::write(&history, earlier.to_string()).unwrap();
    let id = id_of(&ask_about(&captain, "north").ok());
    let questions = world.state_dir().join("questions");
    let question = questions.join(format!("{}.json", id.trim_start_matches('d')));
    let all = || [&file, &history, &question].map(|one| fs::read_to_string(one).unwrap());
    let before = all();
    // Each of the two folders refuses the change once.
    for closed in [&questions, &file.parent().unwrap().to_owned()] {
        let mode = |mode| fs::set_permissions(closed, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o500);
        let _ = captain.run(&["task", "remove", "north"]).ends_with(1);
        mode(0o700);
        assert_eq!(all(), before, "{}", closed.display());
    }
    let _ = captain.run(&["task", "remove", "north"]).ok();
    let after = all();
    for (before, after) in before.iter().zip(&after) {
        assert_ne!(before, after);
    }
}

// VERIFIES tasks:history-keeps-each-change
#[test]
fn a_damaged_history_refuses_only_what_needs_it() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let text = [
        HEAD,
        &task("first", "todo", ""),
        &task("after", "doing", RUNS),
    ]
    .concat();
    let file = write(&world, "captain-shop", &text);
    let history = file.with_file_name("task-history.json");
    fs::write(&history, "{\n\"first\": [{").unwrap();
    let place = format!("{}:2", history.display());
    for words in [
        &["task", "close", "first", "--outcome", "cut"][..],
        &["task", "edit", "after", "--depends-on", "first"],
    ] {
        let _ = captain.run(words).ends_with(1).error_says(&place);
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
    for words in [
        &adding("new", &[])[..],
        &["task", "edit", "after", "--summary", "Less."],
        &["task", "edit", "new", "--depends-on", "first"],
        &["task", "remove", "new"],
        &["domain", "add", "search", "--summary", "x"],
        &["track", "add", "login", "--summary", "x", "--dir", "/a"],
        &["track", "remove", "login"],
    ] {
        let _ = captain.run(words).ok();
    }
    assert_eq!(listed(&captain, "after")["summary"], "Less.");
    assert_eq!(fs::read_to_string(&history).unwrap(), "{\n\"first\": [{");
}

// VERIFIES tasks:readiness-is-computed
#[test]
fn an_entry_of_a_command_counts_from_the_command_on() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = task("north", "todo", "    waits_for: [reboot]\n");
    let file = write(&world, "captain-shop", &[HEAD, &north].concat());
    let moments = file.with_file_name("task-restarts.json");
    let kept = || -> Value { serde_json::from_slice(&fs::read(&moments).unwrap()).unwrap() };
    let saved_at = |seconds: u64| {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        let file = fs::File::options().write(true).open(&file).unwrap();
        file.set_modified(time).unwrap();
    };
    // The check does not count as a reading of the entry, so a later save moves its
    // moment. The first command after it keeps it.
    saved_at(1_000_000_000);
    let _ = captain.run(&["task", "validate"]).ok();
    let south = task("south", "todo", "");
    fs::write(&file, [HEAD, &north, &south].concat()).unwrap();
    saved_at(1_100_000_000);
    let waits = ["--waits-for", "reboot"];
    let _ = captain.run(&adding("west", &waits)).ok();
    let first = kept();
    assert_eq!(first["north"]["at"], "2004-11-09T11:33:20Z");
    assert_eq!(first["south"], Value::Null);
    let of_the_command = first["west"]["at"].as_str().unwrap();
    assert!(of_the_command > "2026", "{first}");

    // An edit that names the entry again keeps its moment.
    fs::write(
        &moments,
        json!({
            "north": first["north"],
            "west": { "at": "2026-01-01T00:00:00Z", "boot": "an-earlier-start" },
        })
        .to_string(),
    )
    .unwrap();
    let edit = |entry: &str| {
        let _ = captain
            .run(&["task", "edit", "west", "--waits-for", entry])
            .ok();
    };
    let two = ["--waits-for", "decision:d9"];
    let again = ["task", "edit", "west", "--waits-for", "reboot"];
    let _ = captain.run(&[&again[..], &two].concat()).ok();
    assert_eq!(kept()["west"]["boot"], "an-earlier-start");
    // One that was gone is new.
    edit("");
    assert_eq!(kept(), json!({ "north": first["north"] }));
    edit("reboot");
    assert_eq!(kept()["west"]["boot"], first["west"]["boot"]);
    let _ = captain.run(&["task", "remove", "west"]).ok();
    assert_eq!(kept(), json!({ "north": first["north"] }));

    // Its damaged file stops no change.
    fs::write(&moments, "[").unwrap();
    let _ = captain.run(&adding("west", &waits)).ok();
    assert_eq!(fs::read_to_string(&moments).unwrap(), "[");
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_command_keeps_the_comments_of_a_person() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = task(
        "north",
        "todo",
        "    # Ask Robin first.\n    note: Slowly.\n",
    );
    let south = task("south", "todo", "");
    let head = "# The shop.\nversion: 1\ntracks: [] # none yet\ntasks:\n  # First of all.\n";
    let text = [head, &north, "\n  # The rest.\n", &south].concat();
    let file = write(&world, "captain-shop", &text);
    let edit = ["task", "edit", "south", "--summary", "Less."];
    let _ = captain.run(&edit).ok();
    let expected = text.replace("\"The part south.\"", "Less.");
    let expected = expected.replace("summary: Less.", "summary: \"Less.\"");
    let written = fs::read_to_string(&file).unwrap();
    assert_eq!(
        written.replace("summary: Less.", "summary: \"Less.\""),
        expected
    );
    let _ = captain.run(&["task", "remove", "south"]).ok();
    let _ = captain.run(&adding("west", &[])).ok();
    let written = fs::read_to_string(&file).unwrap();
    for comment in [
        "# The shop.",
        "# none yet",
        "# First of all.",
        "# Ask Robin first.",
        "# The rest.",
    ] {
        assert!(written.contains(comment), "{written}");
    }
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_comment_outside_the_values_stays() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = task("north", "todo", "    note: Slowly. # why\n");
    for (above, below) in [
        ("# The shop.\n---\n", ""),
        ("\n# The shop.\n\n# Of Robin.\n--- # here\n", ""),
        ("", "...\n# The end.\n"),
        ("# The shop.\n---\n", "# Below.\n...\n\n# The end.\n"),
    ] {
        let text = [above, HEAD, &north, below].concat();
        let file = write(&world, "captain-shop", &text);
        let checked = captain.run(&["task", "validate"]).ok();
        assert_eq!(checked.stderr, "");
        let edit = ["task", "edit", "north", "--note", "Now."];
        let shown = captain.run(&edit).ok();
        assert_eq!(shown.stderr, "");
        let expected = text.replace("Slowly.", "Now.");
        assert_eq!(fs::read_to_string(&file).unwrap(), expected);
        let _ = captain.run(&adding("south", &[])).ok();
        let written = fs::read_to_string(&file).unwrap();
        assert!(written.starts_with(above), "{written}");
        assert!(written.ends_with(below), "{written}");
        // Only the comment inside the removed task goes, with its line.
        let shown = captain.run(&["task", "remove", "north"]).ok();
        let line = 1 + text.lines().position(|one| one.ends_with("# why")).unwrap();
        let gone = format!("{}:{line}: the comment `# why` is gone\n", file.display());
        assert_eq!(shown.stderr, gone);
    }
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_command_keeps_what_a_person_saves_while_it_runs() {
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // The checks of a large text take a while after the first read of the file.
    let text = filled(&[HEAD, &task("north", "todo", "")].concat(), MIB / 2);
    let file = write(&world, "captain-shop", &text);
    let draft = file.with_file_name("draft");
    let asked = ["ask", "Which way?", "--context", "Any.", "--open"];
    for (round, (words, new)) in [
        (
            &["task", "edit", "north", "--note", "Now."][..],
            "note: Now.",
        ),
        (&[&asked[..], &["--task", "north"]].concat(), "decision:d1"),
    ]
    .into_iter()
    .enumerate()
    {
        let watch = inotify::init(CreateFlags::CLOEXEC).unwrap();
        inotify::add_watch(&watch, &file, WatchFlags::CLOSE_NOWRITE).unwrap();
        let change = captain.start(words, "");
        let _ = rustix::io::read(&watch, &mut [0; 1024]).unwrap();
        let mark = format!("# save {round}\n");
        let saved = format!("{}{mark}", fs::read_to_string(&file).unwrap());
        fs::write(&draft, &saved).unwrap();
        fs::rename(&draft, &file).unwrap();
        let shown = change.wait().ok();
        let left = fs::read_to_string(&file).unwrap();
        assert!(left.ends_with(&mark), "{shown}");
        assert!(left.contains(new), "{shown}");
    }
}

/// One task of a file with comments at each place.
const COMMENTED: &str = "\
version: 1
tracks: []
tasks:
  # above north
  - id: north # behind the id
    # between the fields
    summary: x # behind the summary
    order:
      It is long # behind the order
    done_when: x
    status: todo
    depends_on: []
    touches:
      - src/a.rs # the first path
      - src/b.rs # the second path
    note: x # behind the note
    # below north
  # above south
  - {id: south, summary: x, order: x, done_when: x, status: todo, depends_on: [], touches: []}
";

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_command_names_each_comment_that_goes() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let file = write(&world, "captain-shop", COMMENTED);
    let path = file.display().to_string();
    let run = |words: &[&str], gone: &[(usize, &str)], left: &[&str]| {
        fs::write(&file, COMMENTED).unwrap();
        let done = captain.run(words).ok();
        let line = |(line, text): &(usize, &str)| {
            format!("{path}:{line}: the comment `# {text}` is gone\n")
        };
        assert_eq!(done.stderr, gone.iter().map(line).collect::<String>());
        let text = fs::read_to_string(&file).unwrap();
        for text_of_one in left {
            assert!(text.contains(&format!("# {text_of_one}\n")), "{text}");
        }
        for (_, text_of_one) in gone {
            assert!(!text.contains(text_of_one), "{text}");
        }
        text
    };
    let edit = ["task", "edit", "north"];
    let values = ["--summary", "y", "--order", "y", "--note", "y"];
    let behind = ["behind the summary", "behind the order", "behind the note"];
    let _ = run(&[&edit[..], &values].concat(), &[], &behind);
    let _ = run(
        &[&edit[..], &["--note", ""]].concat(),
        &[(16, "behind the note")],
        &["below north"],
    );
    // An item in both lists keeps its place, in whatever order the command names it.
    let lists = [
        "--touches",
        "src/new.rs",
        "--touches",
        "src/b.rs",
        "--touches",
        "./src/a.rs",
    ];
    let text = run(&[&edit[..], &lists].concat(), &[], &[]);
    let after = "      - src/b.rs # the second path\n      - src/new.rs\n";
    assert!(text.contains(&format!("      - src/a.rs # the first path\n{after}")));
    let one = [&edit[..], &["--touches", "src/b.rs"]].concat();
    let _ = run(&one, &[(14, "the first path")], &["the second path"]);
    let gone = [
        (5, "behind the id"),
        (6, "between the fields"),
        (7, "behind the summary"),
        (9, "behind the order"),
        (14, "the first path"),
        (15, "the second path"),
        (16, "behind the note"),
    ];
    let around = ["above north", "below north", "above south"];
    let _ = run(&["task", "remove", "north"], &gone, &around);
}

// VERIFIES tasks:writes-are-checked-first
// VERIFIES tasks:validate-names-each-problem
#[test]
fn a_line_with_a_directive_stops_only_a_change() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let text = format!("%YAML 1.2\n---\n{HEAD}{}", task("north", "todo", ""));
    let file = write(&world, "captain-shop", &text);
    let place = format!("{}:1: ", file.display());
    let _ = captain.run(&["task", "list"]).ok().says("north");
    for more in [&[][..], &["--json"]] {
        let shown = captain.run(&[&["task", "validate"], more].concat()).ok();
        let shown = shown.error_says(&place).error_says("`%`");
        assert!(!shown.stdout.contains('%'), "{shown}");
    }
    for words in [
        &adding("late", &[])[..],
        &["task", "edit", "north", "--note", "x"],
    ] {
        let _ = captain.run(words).ends_with(1).error_says(&place);
    }
    let asked = ask_about(&captain, "north").ends_with(1);
    let _ = asked
        .error_says(&place)
        .error_says("No question was asked.");
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    // With a byte order mark, too.
    let marked = format!("\u{feff}%FOO\n{HEAD}{}", task("north", "todo", ""));
    fs::write(&file, &marked).unwrap();
    let late = captain.run(&adding("late", &[])).ends_with(1);
    let _ = late.error_says(&place);
    assert_eq!(fs::read_to_string(&file).unwrap(), marked);
    // The mark alone stops nothing.
    let marked = marked.replace("%FOO\n", "");
    fs::write(&file, &marked).unwrap();
    let _ = captain.run(&adding("late", &[])).ok();
    assert!(fs::read_to_string(&file).unwrap().starts_with(&marked));
    // The warning stands beside a problem too.
    fs::write(&file, format!("{text}speed: 1\n")).unwrap();
    let shown = captain.run(&["task", "validate"]).ends_with(1);
    let _ = shown.says("speed").error_says(&place);
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_change_through_an_anchor_names_its_line() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let text = "\
version: 1
tracks: []
tasks:
  - &base
    id: north
    summary: &text Hello
    order: x
    done_when: x
    status: todo
    depends_on: []
    touches: &paths [src/a.rs]
  - id: south
    summary: *text
    order: &text x
    done_when: *text
    status: todo
    depends_on: []
    touches: *paths
  - {<<: *base, id: west, summary: x}
";
    let file = write(&world, "captain-shop", text);
    let refused = |words: &[&str], line: usize| {
        let _ = captain
            .run(words)
            .ends_with(1)
            .error_says(&format!("{}:{line}: ", file.display()))
            .error_says("anchor");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    };
    let edit = |id: &'static str, option: &'static str| ["task", "edit", id, option, "new"];
    refused(&edit("north", "--summary"), 6);
    refused(&edit("north", "--order"), 4);
    refused(&edit("north", "--touches"), 11);
    refused(&edit("south", "--order"), 14);
    refused(&["task", "remove", "north"], 4);
    // No other entry takes these values.
    for words in [
        edit("south", "--summary"),
        edit("south", "--touches"),
        edit("south", "--done-when"),
        edit("south", "--order"),
        edit("west", "--order"),
        edit("north", "--summary"),
    ] {
        let _ = captain.run(&words).ok();
    }
    assert_eq!(listed(&captain, "west")["touches"], json!(["src/a.rs"]));
    assert_eq!(listed(&captain, "west")["order"], "new");
    assert_eq!(listed(&captain, "south")["summary"], "new");
}

// VERIFIES tasks:history-keeps-each-change
// VERIFIES tasks:validate-names-each-problem
#[test]
fn a_task_that_a_person_closed_counts_as_done_after_a_change() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let closed = |outcome: &str| {
        let more = format!("    outcome: {outcome}\n    closed_at: 2026-12-28T09:12:00Z\n");
        task("first", "closed", &more)
    };
    let after = task(
        "after",
        "doing",
        &format!("    depends_on: [first]\n{RUNS}"),
    );
    let open = [HEAD, &task("first", "todo", ""), &after].concat();
    let file = write(
        &world,
        "captain-shop",
        &[HEAD, &closed("done"), &after].concat(),
    );
    let is_allowed = |code| {
        fs::write(&file, &open).unwrap();
        let _ = captain.run(&["task", "validate"]).ends_with(code);
    };
    // No command changed the task yet, only another one.
    let _ = captain.run(&["task", "edit", "after", "--note", "x"]).ok();
    is_allowed(1);
    fs::write(&file, [HEAD, &closed("cut")].concat()).unwrap();
    let _ = captain.run(&["task", "edit", "first", "--note", "x"]).ok();
    is_allowed(1);
    fs::write(&file, [HEAD, &closed("done"), &after].concat()).unwrap();
    let _ = captain.run(&["task", "edit", "first", "--note", "x"]).ok();
    is_allowed(0);
}

// VERIFIES tasks:validate-names-each-problem
#[test]
fn a_task_closed_by_hand_counts_where_a_command_for_another_one_changes_it() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let done = "    outcome: done\n    closed_at: 2026-12-28T09:12:00Z\n";
    let next = |status: &str, needs: &str, more: &str| {
        let more = format!("    depends_on: [{needs}]\n{more}");
        task("next", status, &more)
    };
    let new = task("new", "todo", "");
    let last = task("last", "doing", &format!("    depends_on: [next]\n{RUNS}"));
    let closed = [
        HEAD,
        &task("old", "closed", done),
        &new,
        &next("closed", "old", done),
        &last,
    ];
    let file = write(&world, "captain-shop", &closed.concat());
    let _ = captain.run(&["task", "edit", "old", "--note", "x"]).ok();
    // The user opens the first one again, and the owner replaces it.
    let open = [
        HEAD,
        &task("old", "todo", ""),
        &new,
        &next("closed", "old", done),
        &last,
    ];
    fs::write(&file, open.concat()).unwrap();
    let words = ["task", "close", "old", "--outcome", "reshaped"];
    let words = [&words[..], &["--successor", "new"]].concat();
    let _ = captain.run(&words).ok();
    assert_eq!(listed(&captain, "next")["depends_on"], json!(["new"]));
    // It opens again too, and the last one runs on.
    let after = [HEAD, &new, &next("todo", "new", ""), &last].concat();
    fs::write(&file, after).unwrap();
    let _ = captain.run(&["task", "validate"]).ok();
}

// VERIFIES tasks:domain-says-what-belongs
#[test]
fn a_task_names_no_domain_that_its_track_has() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for id in ["api", "web"] {
        let _ = captain
            .run(&["domain", "add", id, "--summary", "A part."])
            .ok();
    }
    for id in ["login", "search"] {
        let words = ["track", "add", id, "--summary", "A part.", "--dir", "."];
        let _ = captain
            .run(&[&words[..], &["--domain", "api"]].concat())
            .ok();
    }
    // The list shows the domain that counts, so the field comes from the file.
    let own = |id: &str| {
        let file = folder_of(&world, "captain-shop").join("tasks.yaml");
        let text = fs::read_to_string(file).unwrap();
        let (_, tasks) = text.split_once("tasks:\n").unwrap();
        let mut tasks = tasks.split("  - id: ");
        let task = tasks.find(|task| task.lines().next() == Some(id)).unwrap();
        let mut lines = task.lines();
        lines.find_map(|line| Some(line.strip_prefix("    domain: ")?.to_owned()))
    };
    let edit = |id: &str, more: &[&str]| {
        let _ = captain.run(&[&["task", "edit", id], more].concat()).ok();
    };
    let login = ["--track", "login", "--domain", "api"];
    let _ = captain.run(&adding("one", &login)).ok();
    assert_eq!(own("one"), None);
    let _ = captain.run(&adding("two", &["--track", "login"])).ok();
    edit("two", &["--domain", "web"]);
    assert_eq!(own("two").as_deref(), Some("web"));
    edit("two", &["--domain", "api"]);
    assert_eq!(own("two"), None);
    // The task goes with its track to another domain.
    let _ = captain
        .run(&["track", "edit", "login", "--domain", "web"])
        .ok();
    let list = ["task", "list", "--domain", "web", "--json"];
    assert_eq!(ids(&captain.run(&list).ok().json()), ["one", "two"]);
    // The new track counts, and not the old one.
    edit("two", &["--track", "search", "--domain", "web"]);
    assert_eq!(own("two").as_deref(), Some("web"));
    // Without a track, the field stands there.
    let _ = captain.run(&adding("three", &["--domain", "api"])).ok();
    assert_eq!(own("three").as_deref(), Some("api"));
    // A command that names no domain leaves the field of a person.
    edit("three", &["--track", "search"]);
    edit("three", &["--note", "x"]);
    assert_eq!(own("three").as_deref(), Some("api"));
}

// VERIFIES tasks:readiness-is-computed
#[test]
fn a_refused_file_still_counts_as_a_reading() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = task("north", "todo", "    waits_for: [reboot]\n");
    let twice = task("twice", "todo", "    waits_for: [reboot]\n");
    let odd = task("odd", "todo", "    waits_for: [reboot, moon]\n");
    let text = [HEAD, &north, &twice, &twice, &odd, "speed: 1\n"].concat();
    let file = write(&world, "captain-shop", &text);
    let moments = file.with_file_name("task-restarts.json");
    let kept = || -> Value { serde_json::from_slice(&fs::read(&moments).unwrap()).unwrap() };
    let _ = captain.run(&["task", "validate"]).ends_with(1);
    assert!(!moments.exists());
    for words in [
        &["task", "list"][..],
        &["task", "ready"],
        &adding("new", &[]),
    ] {
        if moments.exists() {
            fs::remove_file(&moments).unwrap();
        }
        let _ = captain.run(words).ends_with(1);
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        let kept = kept();
        let ids: Vec<&String> = kept.as_object().unwrap().keys().collect();
        assert_eq!(ids, ["north", "odd"]);
    }
    // A task that nobody can read keeps its moment, and an entry that is gone loses it.
    let first = kept();
    let unreadable = odd.replace("id: odd", "id: [odd]");
    let text = [HEAD, &task("north", "todo", ""), &unreadable].concat();
    fs::write(&file, text).unwrap();
    let _ = captain.run(&["task", "list"]).ends_with(1);
    assert_eq!(kept(), json!({ "odd": first["odd"] }));
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_command_refuses_a_file_that_gets_too_large() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let more = format!("    note: Slowly.\n{RUNS}");
    let text = [
        HEAD,
        &task("north", "todo", "    note: Slowly.\n"),
        &task("south", "doing", &more),
    ]
    .concat();
    let file = write(&world, "captain-shop", &filled(&text, MIB - 100));
    let read = || fs::read_to_string(&file).unwrap();
    let note = "y".repeat(200);
    let refused = |words: &[&str], limit: &str| {
        let before = read();
        let shown = captain.run(words).ends_with(1).error_says(limit);
        assert!(read() == before, "{shown}");
        shown
    };
    let _ = captain.run(&["domain", "add", "a", "--summary", "x"]).ok();
    let longer = ["task", "edit", "north", "--note", &note];
    for words in [&longer[..], &adding("west", &["--note", &note])] {
        let shown = refused(words, "1048576 bytes").error_says("task reopen");
        let _ = shown
            .error_says("task remove")
            .error_says("--depends-on")
            .error_says("would have 10");
    }

    // Above that limit, a change can make the file smaller, change a status, or let a
    // task wait for a question.
    fs::write(&file, filled(&text, MIB + 500)).unwrap();
    let _ = refused(&longer, "1048576 bytes");
    let _ = captain.run(&["task", "edit", "north", "--note", ""]).ok();
    let _ = ask_about(&captain, "north").ok();
    let _ = ask_about(&worker, "south").ok();
    let cut = ["task", "close", "north", "--outcome", "cut"];
    let _ = captain.run(&cut).ok();
    assert!(read().len() > MIB);

    fs::write(&file, filled(&text, 2 * MIB)).unwrap();
    let _ = refused(&cut, "2097152 bytes").error_says("task reopen");
    let asked = ask_about(&worker, "south").ends_with(1);
    let asked = asked
        .error_says("2097152 bytes")
        .error_says("`captain-shop`");
    assert!(!asked.stderr.contains("task reopen"), "{asked}");
}

/// Ask an open question that names a task.
fn ask_about(agent: &Agent, task: &str) -> Output {
    let words = ["ask", "Which way?", "--context", "Both work.", "--open"];
    agent.run(&[&words[..], &["--task", task]].concat())
}

#[track_caller]
fn id_of(output: &Output) -> String {
    let id = output.stdout.trim_end().strip_prefix("id=");
    id.unwrap().to_owned()
}

/// The messages of an agent that say that a task is ready.
fn news_of(agent: &Agent, task: &str) -> Vec<String> {
    let mut messages = agent.messages();
    messages.retain(|text| text.contains(&format!("the task `{task}` is ready")));
    messages
}

// VERIFIES questions:waiting-task-is-blocked
#[test]
fn a_question_about_an_earlier_task_says_nothing_about_a_new_one() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let needs = task("after", "todo", "    depends_on: [north]\n");
    let both = [HEAD, &task("north", "todo", ""), &needs].concat();
    let _ = write(&world, "captain-shop", &both);
    let _ = ask_about(&captain, "north").ok();
    // A person takes the task out, and the other one still names it.
    let _ = write(&world, "captain-shop", &[HEAD, &needs].concat());
    let _ = captain.run(&adding("north", &[])).ok();
    assert_eq!(listed(&captain, "north")["ready"], true);
    // This message comes after each earlier one.
    let _ = world.user(&["message", "captain-shop", "a last word"]).ok();
    let _ = captain.wait_for_message("a last word");
    assert_eq!(news_of(&captain, "north"), Vec::<String>::new());
}

// VERIFIES questions:waiting-task-is-blocked
#[test]
fn the_owner_hears_once_that_a_task_can_start() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let text = [HEAD, "  # Slowly.\n", &task("north", "todo", "")].concat();
    let file = write(&world, "captain-shop", &text);
    let first = id_of(&ask_about(&captain, "north").ok());
    let second = id_of(&ask_about(&captain, "north").ok());
    let north = listed(&captain, "north");
    let both = json!([format!("decision:{first}"), format!("decision:{second}")]);
    assert_eq!(north["waits_for"], both);
    assert_eq!(north["blocked_by"], both);
    assert_eq!(north["ready"], false);
    assert!(fs::read_to_string(&file).unwrap().contains("# Slowly."));

    let _ = world.user(&["answer", &first, "by the lake"]).ok();
    let _ = captain.wait_for_message("by the lake");
    assert_eq!(listed(&captain, "north")["ready"], false);
    assert_eq!(news_of(&captain, "north").len(), 0);

    let _ = world.user(&["answer", &second, "by the hill"]).ok();
    let _ = captain.wait_for_message("by the hill");
    let news = captain.wait_for_message("the task `north` is ready");
    assert!(news.contains(&first) && news.contains(&second), "{news}");
    assert_eq!(listed(&captain, "north")["ready"], true);

    // Neither a later change nor a new service says it again.
    let _ = captain
        .run(&["task", "edit", "north", "--summary", "x"])
        .ok();
    world.service.crash();
    world.service.wait_until_ready();
    let _ = captain.run(&["task", "ready"]).ok();
    let _ = world.user(&["message", "captain-shop", "a last word"]).ok();
    let _ = captain.wait_for_message("a last word");
    assert_eq!(news_of(&captain, "north").len(), 1);
}

// VERIFIES questions:waiting-task-is-blocked
#[test]
fn the_news_waits_until_nothing_else_blocks_the_task() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let north = task("north", "todo", "    depends_on: [south]\n");
    let text = [
        HEAD,
        &task("south", "todo", ""),
        &task("east", "todo", ""),
        &north,
    ]
    .concat();
    let file = write(&world, "captain-shop", &text);
    let of_east = id_of(&ask_about(&captain, "east").ok());
    let of_north = id_of(&ask_about(&captain, "north").ok());
    let of_south = id_of(&ask_about(&captain, "south").ok());
    let _ = world.user(&["answer", &of_north, "by the lake"]).ok();
    let _ = captain.wait_for_message("by the lake");
    assert_eq!(news_of(&captain, "north").len(), 0);
    let _ = captain
        .run(&["task", "edit", "north", "--depends-on", ""])
        .ok();
    let _ = captain.wait_for_message("the task `north` is ready");

    // A damaged file never stops an answer, and the news comes after its correction.
    let right = fs::read_to_string(&file).unwrap();
    fs::write(&file, right.replace("version: 1", "version: [")).unwrap();
    let _ = world.user(&["answer", &of_south, "by the hill"]).ok();
    let _ = captain.wait_for_message("by the hill");
    assert_eq!(news_of(&captain, "south").len(), 0);
    fs::write(&file, right).unwrap();
    let _ = captain.run(&["task", "ready"]).ok();
    let _ = captain.wait_for_message("the task `south` is ready");

    // A new service looks too.
    let right = fs::read_to_string(&file).unwrap();
    fs::write(&file, right.replace("version: 1", "version: [")).unwrap();
    let _ = world.user(&["answer", &of_east, "by the sea"]).ok();
    let _ = captain.wait_for_message("by the sea");
    fs::write(&file, right).unwrap();
    world.service.crash();
    world.service.wait_until_ready();
    let _ = captain.wait_for_message("the task `east` is ready");
}

// VERIFIES questions:waiting-task-is-blocked
#[test]
fn a_worker_names_only_the_task_that_it_works_on() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let other = RUNS.replace("worker-shop", "worker-else");
    let text = [
        HEAD,
        &task("own", "doing", RUNS),
        &task("free", "todo", ""),
        &task("else", "doing", &other),
    ]
    .concat();
    let file = write(&world, "captain-shop", &text);
    for name in ["free", "else", "gone"] {
        let _ = ask_about(&worker, name).ends_with(1).error_says("`own`");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    assert_eq!(world.pending().len(), 0);

    let id = id_of(&ask_about(&worker, "own").ok());
    let own = listed(&captain, "own");
    assert_eq!(own["status"], "doing");
    assert_eq!(own["blocked_by"], json!([format!("decision:{id}")]));
    let _ = world.user(&["answer", &id, "by the lake"]).ok();
    let _ = worker.wait_for_message("by the lake");
    let own = listed(&captain, "own");
    assert_eq!(own["status"], "doing");
    assert_eq!(own["blocked_by"], json!([]));
    assert_eq!(news_of(&captain, "own").len(), 0);
}

// VERIFIES questions:waiting-task-is-blocked
#[test]
fn a_question_that_cannot_block_its_task_is_not_asked() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let general = world.open("general", "general", &shop.dir);
    let _ = ask_about(&captain, "north")
        .ends_with(1)
        .error_says("No question was asked.")
        .error_says("no task `north`");
    let _ = ask_about(&general, "north").ends_with(1);
    let broken = [HEAD, &task("north", "started", "")].concat();
    let file = write(&world, "captain-shop", &broken);
    let place = format!("{}:8", file.display());
    let _ = ask_about(&captain, "north").ends_with(1).error_says(&place);
    assert_eq!(fs::read_to_string(&file).unwrap(), broken);
    assert_eq!(world.pending().len(), 0);
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_message_of_the_program_waits_for_its_number() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let text = [HEAD, &task("north", "todo", "")].concat();
    let file = write(&world, "captain-shop", &text);
    let first = id_of(&ask_about(&captain, "north").ok());
    let second = id_of(
        &captain
            .run(&["ask", "And now?", "--context", "x", "--open"])
            .ok(),
    );
    // Nobody can tell yet that the task is ready.
    let right = fs::read_to_string(&file).unwrap();
    fs::write(&file, "version: [").unwrap();
    let _ = world.user(&["answer", &first, "by the lake"]).ok();
    let _ = captain.wait_for_message("by the lake");
    world.service.stop();
    fs::write(&file, right).unwrap();
    let state = world.state_dir();
    let counter = state.join("messages/last-number");
    let count: u64 = fs::read_to_string(&counter)
        .unwrap()
        .trim_end()
        .parse()
        .unwrap();
    fs::write(&counter, "x").unwrap();
    fs::create_dir(state.join("messages/closed.json")).unwrap();
    world.start_service();
    let waits = || {
        let own = fs::read_dir(state.join("messages-without-a-number"));
        let files = own.into_iter().flatten().map(|one| one.unwrap().path());
        files.filter(|file| file.extension().is_some()).count()
    };
    support::wait_for("a message with no number", || (waits() == 1).then_some(()));
    // It stays over a restart, and nobody writes it a second time.
    world.service.stop();
    world.start_service();
    let place = counter.display().to_string();
    for words in [
        &["message", "captain-shop", "info: a word"][..],
        &["answer", &second, "now"],
        &["open", "worker", &shop.dir.display().to_string(), "--tab"],
    ] {
        let _ = world.user(words).ends_with(1).error_says(&place);
    }
    assert_eq!(world.soldier_names(), ["captain-shop"]);
    assert_eq!(waits(), 1);
    assert_eq!(news_of(&captain, "north").len(), 0);
    assert_eq!(fs::read_to_string(&counter).unwrap(), "x");

    fs::remove_dir(state.join("messages/closed.json")).unwrap();
    let _ = world
        .user(&["message", "captain-shop", "info: a word"])
        .ok();
    let _ = captain.wait_for_message("the task `north` is ready");
    support::wait_for("the number", || (waits() == 0).then_some(()));
    let _ = world.user(&["message", "captain-shop", "a last word"]).ok();
    let _ = captain.wait_for_message("a last word");
    assert_eq!(news_of(&captain, "north").len(), 1);
    let last: u64 = fs::read_to_string(&counter)
        .unwrap()
        .trim_end()
        .parse()
        .unwrap();
    assert_eq!(last, count + 3);
}

// VERIFIES messages:sender-is-shown
#[test]
fn a_text_inside_a_line_of_a_list_has_no_mark() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = write(
        &world,
        "captain-shop",
        "version: 1\ndomains:\n  - id: cart\n    summary: \"One\\nTwo\\r\\u2028\\U000E0001\"\n\
         tracks: []\ntasks:\n  - id: draw-it\n    summary: \"> A\\u202Eb\\u200Dc\"\n    \
         order: \"x\"\n    done_when: \"x\"\n    domain: cart\n    status: todo\n    depends_on: []\n    \
         touches: []\n",
    );
    let list = captain.run(&["task", "list"]).ok().stdout;
    let lines: Vec<&str> = list.lines().collect();
    let summary = "cart\tOne\\nTwo\\r\\u2028\\U000e0001\t1";
    assert_eq!(lines[0], summary);
    let own = "> A\\u202eb\u{200d}c";
    assert!(lines[1].ends_with(&format!("\t{own}")), "{list}");
    assert_eq!(lines.len(), 2, "{list}");
    let ready = captain.run(&["task", "ready"]).ok().stdout;
    assert!(ready.lines().any(|line| line.contains(own)), "{ready}");
}

// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_long_text_of_a_task_comes_from_stdin() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let text = "First.\nThen \"this\".\n";
    let fields = [
        ("--order", "order"),
        ("--done-when", "done_when"),
        ("--note", "note"),
    ];
    for (place, (option, field)) in fields.into_iter().enumerate() {
        let id = format!("part-{}", ["a", "b", "c"][place]);
        let mut add = vec!["task", "add", &id, "--summary", "x"];
        let mut edit = vec!["task", "edit", &id];
        for (other, _) in fields {
            let value = if other == option { "-" } else { "x" };
            add.extend([other, value]);
            edit.extend([other, value]);
        }
        let _ = captain.run_with_stdin(&add, text).ok();
        assert_eq!(listed(&captain, &id)[field], text);
        let _ = captain.run_with_stdin(&edit, "Other.").ok();
        assert_eq!(listed(&captain, &id)[field], "Other.");
        // Stdin holds one text, and an empty one takes no field away.
        let shown = captain.run_with_stdin(&edit, "").ends_with(2);
        let _ = shown.error_says(option);
        assert_eq!(listed(&captain, &id)[field], "Other.");
    }
    for (one, two) in [
        ("--order", "--done-when"),
        ("--order", "--note"),
        ("--done-when", "--note"),
    ] {
        let edit = ["task", "edit", "part-a", one, "-", two, "-"];
        let shown = captain.run_with_stdin(&edit, "Both.").ends_with(2);
        let _ = shown.error_says(one).error_says(two);
        let mut add = vec![
            "task",
            "add",
            "part-d",
            "--summary",
            "x",
            one,
            "-",
            two,
            "-",
        ];
        for (other, _) in fields {
            if other != one && other != two {
                add.extend([other, "x"]);
            }
        }
        let _ = captain.run_with_stdin(&add, "Both.").ends_with(2);
    }
    assert_eq!(listed(&captain, "part-a")["note"], "x");
    let all = captain.run(&["task", "list", "--json"]).ok().json();
    assert_eq!(ids(&all), ["part-a", "part-b", "part-c"]);
}

// VERIFIES program:help-is-at-every-level
#[test]
fn the_help_names_each_text_that_other_soldiers_can_see() {
    let world = World::new();
    let help = |words: &[&str]| {
        let words = [words, &["--help"]].concat();
        let help = world.user(&words).ok().stdout;
        help.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    for (words, count) in [
        (&["message"][..], 1),
        (&["ask"], 4),
        (&["answer"], 1),
        (&["open"], 1),
        (&["task", "add"], 5),
        (&["task", "edit"], 5),
        (&["domain", "add"], 1),
        (&["domain", "edit"], 1),
        (&["track", "add"], 1),
        (&["track", "edit"], 1),
    ] {
        let help = help(words);
        assert_eq!(
            help.to_lowercase()
                .matches("other soldiers can see")
                .count(),
            count,
            "{help}"
        );
    }
    let add = help(&["task", "add"]);
    let (_, end) = add.split_once("Stdin holds one text").unwrap();
    for part in ["`--order`", "`--done-when`", "`--note`", "the summary"] {
        assert!(end.contains(part), "no {part} in {end}");
    }
    let ask = help(&["ask"]);
    let (_, end) = ask
        .split_once("Only the context can come from stdin")
        .unwrap();
    assert!(end.contains("the question and each option"), "{end}");
}
