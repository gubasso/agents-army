//! The acceptance tests of `SPEC-program.md`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::agents::QUESTION;
use crate::support::{
    Agent, AgentProfile, BRIEF, Doing, Notification, Notifications, Output, Pty, Snapshot,
    UserCommand, WIDE, Wait, Way, World, never_within, wait_for, wait_up_to,
};
use crate::{agents, dashboard, service, soldiers, times};

/// The time in which something that must not come has to stay away.
const A_MOMENT: Duration = Duration::from_millis(500);
const ONE_SECOND: Duration = Duration::from_secs(1);

/// Every command of the contracts.
const COMMANDS: [&str; 79] = [
    "adopt",
    "agent list",
    "agent settings",
    "agent test",
    "answer",
    "ask",
    "assign",
    "close",
    "completion",
    "config get",
    "config list",
    "config options",
    "docs",
    "doctor",
    "event",
    "focus",
    "domain add",
    "domain edit",
    "domain remove",
    "handoff add",
    "handoff check",
    "handoff close",
    "handoff list",
    "handoff log",
    "handoff new",
    "handoff show",
    "handoff story",
    "help",
    "inbox",
    "list",
    "message",
    "message list",
    "message show",
    "move",
    "open",
    "pending",
    "promote",
    "prune",
    "recover",
    "refresh",
    "reply",
    "restart",
    "resume",
    "retire",
    "rules show",
    "run",
    "sandbox needs",
    "script check",
    "script done",
    "script lock",
    "script new",
    "script preview",
    "script show",
    "script template",
    "script withdraw",
    "service restart",
    "service run",
    "setup",
    "skill land",
    "skill list",
    "skill show",
    "task add",
    "task close",
    "task edit",
    "task graph",
    "task list",
    "task ready",
    "task remove",
    "task reopen",
    "task report",
    "task return",
    "task show",
    "task start",
    "task validate",
    "track add",
    "track edit",
    "track remove",
    "uninstall",
    "whoami",
];

/// The domains of the overview.
const DOMAINS: [&str; 25] = [
    "agents",
    "board",
    "chain",
    "closing",
    "config",
    "doctor",
    "handoff",
    "inbox",
    "messages",
    "places",
    "program",
    "prompts",
    "questions",
    "queue",
    "recovery",
    "refresh",
    "rules",
    "sandbox",
    "script-files",
    "scripts",
    "service",
    "setup",
    "skills",
    "soldiers",
    "tasks",
];

const STORY: &str = "## Goal\n\nThe shop works.\n\n## Done\n\nNone\n\n## Findings\n\nNone\n\n\
    ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n## Words of the user\n\nNone\n";

#[track_caller]
fn add_task(owner: &Agent, id: &str) {
    let words = [
        "task",
        "add",
        id,
        "--summary",
        "A part.",
        "--order",
        "Do it.",
        "--done-when",
        "It works.",
    ];
    let _ = owner.run(&words).ok();
}

/// The words of a line, where a name with `-` is one word.
fn words_of(text: &str) -> Vec<&str> {
    text.split(|sign: char| !(sign.is_alphanumeric() || sign == '-'))
        .collect()
}

// VERIFIES program:exit-code-says-what-happened
#[test]
fn the_exit_code_of_an_opening_says_what_happened() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    openings_give_their_codes(&world, &shop.dir, &captain);
}

#[track_caller]
fn openings_give_their_codes(world: &World, dir: &Path, captain: &Agent) {
    let folder = dir.display().to_string();
    let open = ["open", "worker", &folder, "--new", "--brief", "-"];
    let no_end = "## Order\n\nDo the work.\n";
    let _ = captain.run_with_stdin(&open, no_end).ends_with(1);
    let home = world.path("~/").display().to_string();
    let _ = world.user(&["open", "captain", &home]).ends_with(1);
    for words in [
        &["open", "worker", &folder, "--new", "--name"][..],
        &["open", "sergeant", &folder],
        &["open", "worker", &folder, "--new", "--name", "Worker Login"],
        &["sing"],
    ] {
        let _ = world.user(words).ends_with(2);
    }
    let _ = captain.run(&["list", "--sideways"]).ends_with(2);
    let _ = captain.run_with_stdin(&open, BRIEF).ends_with(0);
    only_a_profile_stops_the_focus();
}

// VERIFIES program:exit-code-says-what-happened
#[test]
#[ignore = "The exit code says what happened: needs `agents-army task start`, `agents-army restart`, `agents-army retire`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, `agents-army recover`, `agents-army script`, `agents-army run`, and `agents-army agent test`"]
fn exit_code_says_what_happened() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let retire = ["retire", "worker-login", "--now"];
    let _ = world.user(&retire).ends_with(0);
    let _ = world.user(&retire).ends_with(1);
    let _ = world.user(&["retire"]).ends_with(2);

    let _ = world
        .user(&["retire", "captain-shop", "--sideways"])
        .ends_with(2);
    let slug = ["script", "new", "The Script", "-"];
    let _ = captain.run_with_stdin(&slug, STEPS).ends_with(2);
    openings_give_their_codes(&world, &shop.dir, &captain);
    a_mistake_has_its_own_code(&world, &shop.dir, &captain);
}

/// `focus` opens nothing, so only a profile that it uses can stop it.
#[track_caller]
fn only_a_profile_stops_the_focus() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open("worker-shop", "worker", &shop.dir);
    let works = |case: &str| {
        for soldier in ["captain-shop", "worker-shop"] {
            let _ = world.user(&["focus", soldier]).ends_with(0);
            let front = world.terminal.front().unwrap();
            assert_eq!(front.soldier.as_deref(), Some(soldier), "with {case}");
        }
    };
    let stops = |case: &str| {
        let output = world.user(&["focus", "captain-shop"]).ends_with(78);
        let front = world.terminal.front().unwrap();
        assert_eq!(front.soldier.as_deref(), Some("worker-shop"), "with {case}");
        output
    };

    let file = world.path("~/.config/agents-army/config.toml");
    let file = file.display().to_string();
    for (mistake, place) in [
        ("[run]\njobs = \"many\"\n", "run.jobs"),
        ("[places]\nterminal = 5\n", "places.terminal"),
        ("[places]\ndesktop = 5\n", "places.desktop"),
        // Nobody can read this text, so its line stands for the key.
        ("\n\n\n\n\n\n[places]\nterminal = = 5\n", "8"),
    ] {
        world.configure(mistake);
        works(mistake);
        let output = world.user(&["focus", "worker-shop"]).ok();
        let warning = output.stderr.replace(&file, "<file>");
        assert!(warning.contains("<file>"), "{output}");
        assert!(warning.contains(place), "no `{place}` in {output}");
        assert!(!output.stdout.contains(&file), "{output}");
    }
    world.configure("");
    let rule = "~/.config/agents-army/rules/mine.toml";
    world.write(rule, "[my-rule]\nrank = [\"worker\"]\ntext = \"Rest.\"\n");
    works("a mistake in a rule file");
    world.write(rule, "");

    world.configure("[places]\nterminal = \"lark\"\ndesktop = \"roost\"\n");
    works("no mistake");
    for (profile, mistake) in [
        (
            "terminals/lark.toml",
            "[actions]\nlist = [\"lark\", \"list\"]\nfocus = 5\n",
        ),
        ("desktops/roost.toml", "[actions]\nfocus = 5\n"),
    ] {
        let profile = format!("~/.config/agents-army/{profile}");
        let right = world.read(&profile);
        world.write(&profile, mistake);
        let _ = stops(&profile);
        world.write(&profile, &right);
        works(&profile);
    }
    for key in ["terminal", "desktop"] {
        world.configure(&format!("[places]\n{key} = \"nowhere\"\n"));
        let _ = stops(key);
    }
    failed_focus_still_warns(&world);
}

/// The tab of `worker-shop` is gone, so nothing can show it.
#[track_caller]
fn failed_focus_still_warns(world: &World) {
    world.configure("");
    world.terminal.tab_of("worker-shop").close();
    world.wait_for_soldier("worker-shop", "state", "ended");
    let focus = ["focus", "worker-shop"];
    let failure = world.user(&focus).ends_with(1).stderr;
    assert!(!failure.trim().is_empty());

    world.configure("[places]\nterminal = 5\n");
    let output = world.user(&focus).ends_with(1);
    let file = world.path("~/.config/agents-army/config.toml");
    for part in [
        failure.trim(),
        &file.display().to_string(),
        "places.terminal",
    ] {
        assert!(output.stderr.contains(part), "no `{part}` in {output}");
    }
}

const STEPS: &str = "version: 1\nreason: \"The test.\"\nsteps:\n  - run: [push]\n";

/// Each command that opens a soldier, starts a script, or shows the values in
/// use, while the configuration holds a mistake.
#[track_caller]
fn a_mistake_has_its_own_code(world: &World, dir: &Path, captain: &Agent) {
    world.install_command("push");
    captain.send_script("push-it", &["push"]);
    add_task(captain, "add-login");
    let ended = world.open_under(captain, "worker-ended", "worker", dir);
    ended.kill();
    world.wait_for_soldier("worker-ended", "state", "ended");
    let by_hand = world.agent_on(world.in_lark(dir, &["claude"]).main());
    let _ = by_hand.wait_until_idle();
    by_hand.start_turn("Hello.");
    by_hand.end_turn();
    let unknown = world.unknown_soldier(dir);
    world.configure("[run]\njobs = \"many\"\n");
    let before = world.soldiers();
    for words in [
        &["open", "worker", "--new", "--name", "late"][..],
        &["resume", "worker-ended"],
        &["restart", "captain-shop"],
        &["adopt", &unknown, "worker"],
        &["promote", "captain-shop", "lieutenant"],
        &["recover"],
        &["task", "start", "add-login", "--owner", "captain-shop"],
        &["run", "--yes"],
        &["agent", "test", "claude"],
        &["config", "list"],
        &["config", "get", "run.jobs"],
        // With no `uv` on this host, the plain command ends with 1.
        &["doctor", "config"],
    ] {
        let _ = world.user_in(dir, words).ends_with(78);
        assert_eq!(world.soldiers(), before, "after {words:?}");
    }
    let terminal = world.in_terminal(&["agents-army"]);
    assert_eq!(terminal.wait_for_the_end(), 78, "{}", terminal.screen());
    let _ = captain.run(&["task", "start", "add-login"]).ends_with(78);
    assert_eq!(world.soldiers(), before);
    assert!(world.command_starts("push").is_empty());
}

// VERIFIES program:refused-command-changes-nothing
#[test]
#[ignore = "A refused command changes nothing: needs `agents-army restart`, `agents-army retire`, `agents-army promote`, `agents-army move`, and `agents-army script`"]
fn refused_command_changes_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let _ = world.open_under(&captain, "lieutenant-login", "lieutenant", &shop.dir);
    let question = captain.ask("Which way?");
    captain.send_script("push-it", &["true"]);
    for soldier in world.soldier_names() {
        world.wait_for_soldier(&soldier, "state", "idle");
    }
    let folder = shop.dir.display().to_string();
    let now = || {
        let mut files: BTreeMap<PathBuf, (u32, Vec<u8>)> = BTreeMap::new();
        for folder in ["~/.config", "~/Projects"] {
            files.extend(world.snapshot(folder));
        }
        // The log of the service can tell about the refusal.
        let log = world.state_dir().join("log");
        let state = world.snapshot("~/.local/state/agents-army").into_iter();
        files.extend(state.filter(|(path, _)| !path.starts_with(&log)));
        let data = world.snapshot_if_any("~/.local/share");
        (world.soldiers(), world.pending(), files, data)
    };
    let before = now();
    let promote = ["promote", "worker-login", "lieutenant"];
    let calls = [
        (1, [&promote[..], &["--name", "lieutenant-login"]].concat()),
        (2, [&promote[..], &["--sideways"]].concat()),
        (1, vec!["promote", "worker-login", "general"]),
        (1, vec!["move", "worker-login", "lieutenant-shop"]),
        (2, vec!["move", "worker-login"]),
        (
            1,
            vec![
                "open",
                "colonel",
                &folder,
                "--scope",
                "words",
                "--superior",
                "captain-shop",
            ],
        ),
        (
            2,
            vec!["open", "worker", &folder, "--new", "--name", "Late"],
        ),
        (1, vec!["retire", "captain-shop", "--now"]),
        (1, vec!["restart", "worker-logn"]),
        (1, vec!["answer", "nothing", "1"]),
        (2, vec!["answer", &question]),
    ];
    for (code, words) in calls {
        let _ = world.user(&words).ends_with(code);
        let after = now();
        assert_eq!(after.0, before.0, "the soldiers after {words:?}");
        assert_eq!(after.1, before.1, "the items after {words:?}");
        assert!(after.3 == before.3, "the data folder after {words:?}");
        let changed: Vec<&PathBuf> = after
            .2
            .iter()
            .filter(|(path, file)| before.2.get(*path) != Some(file))
            .map(|(path, _)| path)
            .chain(before.2.keys().filter(|path| !after.2.contains_key(*path)))
            .collect();
        assert!(changed.is_empty(), "{changed:?} after {words:?}");
    }
    let soldier = world.soldier("worker-login");
    assert_eq!(soldier["rank"], "worker");
    assert!(worker.runs());
    assert_eq!(world.agent("worker-login").pid(), worker.pid());
}

// VERIFIES program:error-names-the-next-step
#[test]
#[ignore = "An error names the cause and the next step: needs `agents-army retire`, `agents-army resume`, and `agents-army move`"]
fn error_names_the_next_step() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    worker.kill();
    world.wait_for_soldier("worker-login", "state", "ended");
    let output = world.user(&["resume", "worker-logn"]).refused();
    let error = output.stderr.to_lowercase();
    for part in ["worker-logn", "unknown", "worker-login"] {
        assert!(error.contains(part), "no `{part}` in {output}");
    }
    // The next step alone does not say what the command did not do.
    let rest = error
        .replace("agents-army resume", "")
        .replace("resume worker-login", "");
    assert!(rest.contains("resume"), "what was not done? {output}");
    assert!(output.stdout.is_empty(), "{output}");
    assert_eq!(world.soldier("worker-login")["state"], "ended");

    // A cause of another kind, for a soldier.
    let order = ["retire", "captain-shop"];
    let general = world.open("general", "general", &shop.dir);
    let _ = world.user(&["move", "captain-shop", "general"]).ok();
    let output = general.run(&order).refused();
    let _ = output
        .clone()
        .error_says("captain-shop")
        .error_says("agents-army ask --authorize");
    assert!(output.stdout.is_empty(), "{output}");
}

/// The object of a command with `--json`, which is alone on stdout.
#[track_caller]
fn object(output: &Output) -> Value {
    let json = output.json();
    assert!(json["schema_version"].is_u64(), "{output}");
    json
}

/// An error is one JSON value too, and stderr still tells it.
#[track_caller]
fn errors_are_objects(world: &World) {
    for (code, words) in [
        (2, ["list", "--json", "--sideways"].as_slice()),
        (1, &["task", "list", "--owner", "captain-nobody", "--json"]),
    ] {
        error_is_an_object(&world.user(words).ends_with(code));
    }
}

#[track_caller]
fn error_is_an_object(output: &Output) {
    let error = object(output)["error"].clone();
    for field in ["code", "what", "why"] {
        let text = error[field].as_str();
        assert!(text.is_some_and(|text| !text.is_empty()), "{output}");
    }
    let next = error.get("next");
    assert!(
        next.is_some_and(|next| next.is_string() || next.is_null()),
        "{output}"
    );
    assert!(!output.stderr.is_empty(), "{output}");
}

/// Add an entry of each kind that only its owner makes.
#[track_caller]
fn fill_the_lists(captain: &Agent) {
    captain.send_script("push-it", &["push"]);
    let _ = captain
        .run(&["domain", "add", "cart", "--summary", "The cart."])
        .ok();
    let _ = captain.run(&["handoff", "new"]).ok();
    let _ = captain
        .run_with_stdin(&["handoff", "story", "-"], STORY)
        .ok();
}

const OF_SOLDIER: &str = "name rank superior task agent state dir scope generation context_tokens \
                  chain older_rules";
const OF_TASK: &str = "id domain summary order done_when status depends_on touches soldier dir ready \
               blocked_by";
const OF_CHECK: &str = "category check result text next";

/// A command, a member of its object, and the fields of each entry there.
type Fields = (&'static str, &'static str, &'static str);

const LISTS: [Fields; 13] = [
    ("agent list", "profiles", "name file cannot"),
    ("rules show worker", "rules", "name text source"),
    (
        "config list",
        "settings",
        "key value secret level origin line",
    ),
    ("list", "soldiers", OF_SOLDIER),
    ("whoami", "soldier", OF_SOLDIER),
    ("pending", "items", "id kind box soldier title mark since"),
    ("task list", "tasks", OF_TASK),
    ("task list", "domains", "id summary open"),
    ("task validate", "problems", "file line text"),
    (
        "message list",
        "messages",
        "id from to at state first_line delivered",
    ),
    (
        "agent list",
        "agents",
        "name command profile file in_use cannot",
    ),
    (
        "config options",
        "options",
        "key type accepted default description secret",
    ),
    ("task ready", "tracks", ""),
];

const MORE_LISTS: [Fields; 9] = [
    ("task graph", "tasks", "id status soldier depends_on"),
    (
        "task show add-login",
        "task",
        "id domain summary order done_when status depends_on touches soldier dir report history",
    ),
    (
        "handoff list",
        "handoffs",
        "id soldier generation for state at",
    ),
    ("skill list", "skills", "name summary"),
    ("doctor", "checks", OF_CHECK),
    ("doctor agents", "checks", OF_CHECK),
    ("sandbox needs", "needs", "kind value write why only_for"),
    ("script show push-it", "state", ""),
    ("script show push-it", "id", ""),
];

#[track_caller]
fn fields_are_there(captain: &Agent, table: &[Fields]) {
    for &(command, member, fields) in table {
        let mut words: Vec<&str> = command.split(' ').collect();
        words.push("--json");
        let output = captain.run(&words);
        let json = object(&output);
        let value = &json[member];
        assert!(!value.is_null(), "no `{member}` in {output}");
        let one = [value.clone()];
        let entries = value.as_array().map_or(&one[..], Vec::as_slice);
        let is_empty = ["task validate", "task ready"].contains(&command);
        assert_ne!(entries.is_empty(), !is_empty, "`{member}` in {output}");
        for entry in entries {
            for field in fields.split_whitespace() {
                assert!(entry.get(field).is_some(), "no `{field}` in {entry}");
                if ["at", "since"].contains(&field) {
                    times::is_utc(&entry[field]);
                }
            }
        }
    }
}

// VERIFIES program:machine-output-is-clean
#[test]
fn each_list_is_clean_for_a_machine() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_task(&captain, "add-login");
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let text = "info: the form is red.";
    let _ = worker.run(&["message", "captain-shop", text]).ok();
    let _ = captain.wait_for_message("the form is red.");
    let _ = captain.ask("Which way?");
    let _ = captain
        .run(&["domain", "add", "cart", "--summary", "The cart."])
        .ok();
    fields_are_there(&captain, &LISTS);
    errors_are_objects(&world);
}

// VERIFIES program:machine-output-is-clean
#[test]
#[ignore = "The machine output is only data: needs `agents-army task start`, `agents-army task show`, `agents-army handoff`, and `agents-army script`"]
fn machine_output_is_clean() {
    let world = World::new();
    world.install_command("push");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_task(&captain, "add-login");
    let _ = captain.run(&["task", "start", "add-login"]).ok();
    let worker = world.agent("worker-add-login");
    let text = "info: the form is red.";
    let _ = worker.run(&["message", "captain-shop", text]).ok();
    let _ = captain.wait_for_message("the form is red.");
    let _ = captain.ask("Which way?");
    fill_the_lists(&captain);

    fields_are_there(&captain, &LISTS);
    fields_are_there(&captain, &MORE_LISTS);

    // The task is in `doing`, and these fields hold a value there.
    let task = captain.run(&["task", "show", "add-login", "--json"]).ok();
    let task = object(&task)["task"].clone();
    assert_eq!(task["soldier"], "worker-add-login");
    assert_eq!(task["dir"], worker.dir().display().to_string());
    assert_eq!(task["order"], "Do it.");
    assert_eq!(task["done_when"], "It works.");
    for list in ["depends_on", "touches"] {
        assert!(task[list].is_array(), "{task}");
    }

    a_warning_goes_to_stderr(&world);
    let missing = ["script", "show", "captain-shop/nothing", "--json"];
    error_is_an_object(&world.user(&missing).ends_with(1));
    errors_are_objects(&world);
    let unknown = [
        "task",
        "show",
        "nothing",
        "--owner",
        "captain-shop",
        "--json",
    ];
    error_is_an_object(&world.user(&unknown).ends_with(1));
}

/// The world has the captain of `shop`.
#[track_caller]
fn a_warning_goes_to_stderr(world: &World) {
    world.write(
        "~/.config/agents-army/rules/mine.toml",
        "[drink-water]\ntext = \"Drink some water.\"\n",
    );
    let list = world.user(&["list", "--json"]).ok();
    assert_eq!(object(&list)["soldiers"][0]["older_rules"], true);
    assert!(list.stderr.contains("captain-shop"), "{list}");
}

#[track_caller]
fn is_plain(output: &Output) {
    let control = |sign: char| sign.is_control() && sign != '\n' && sign != '\t';
    assert!(!output.stdout.contains(control), "{:?}", output.stdout);
}

// VERIFIES program:output-fits-its-reader
#[test]
fn a_list_fits_its_reader() {
    let world = World::new();
    lists_fit_their_reader(&world);
    let _ = facts_of_an_opening_are_lines();
}

#[track_caller]
fn lists_fit_their_reader(world: &World) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let _ = world.open_under(&captain, "worker-cart", "worker", &shop.dir);
    let names = ["captain-shop", "worker-login", "worker-cart"];
    let list = world.user(&["list"]).ok();
    is_plain(&list);
    let lines: Vec<&str> = list.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{list}");
    for name in names {
        // A worker has its superior in its line, and starts with its own name.
        let own = |line: &&&str| {
            words_of(line).into_iter().find(|word| names.contains(word)) == Some(name)
        };
        assert_eq!(lines.iter().filter(own).count(), 1, "{list}");
    }
    let _ = captain.ask("Which way?");
    for words in [&["pending"][..], &["rules", "show", "worker"]] {
        is_plain(&world.user(words).ok());
    }

    let shown = |variables: &[(&str, &str)]| {
        let terminal = world.in_terminal_with(&["agents-army", "list"], &shop.dir, WIDE, variables);
        assert_eq!(terminal.wait_for_the_end(), 0);
        for name in names {
            let _ = terminal.shows(name);
        }
        terminal.has_color()
    };
    assert!(shown(&[]), "a terminal gets color");
    assert!(!shown(&[("NO_COLOR", "1")]), "`NO_COLOR` turns it off");
}

// VERIFIES program:output-fits-its-reader
#[test]
#[ignore = "The output fits its reader: needs `agents-army task start`, `agents-army docs`, `agents-army help`, and `agents-army doctor` with no category"]
fn output_fits_its_reader() {
    let world = World::new();
    lists_fit_their_reader(&world);
    for words in [&["doctor"][..], &["help"], &["docs", "refresh"]] {
        is_plain(&world.user(words));
    }
    facts_of_a_change_are_lines();
}

/// The lines `key=value` of a command, in their order.
fn facts(output: &Output) -> Vec<(&str, &str)> {
    let is_a_word = |key: &str| {
        let mut signs = key.chars();
        !key.is_empty() && signs.all(|sign| sign.is_ascii_lowercase() || sign == '_')
    };
    let lines = output.stdout.lines();
    lines
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| is_a_word(key))
        .collect()
}

/// An opening and a start of a task have no `--json`, so they tell their facts
/// to a program as lines.
#[track_caller]
fn facts_of_a_change_are_lines() {
    let (world, captain) = facts_of_an_opening_are_lines();
    let words = [
        "task",
        "add",
        "add-login",
        "--summary",
        "The login.",
        "--order",
        "Build it.",
        "--done-when",
        "It works.",
    ];
    let _ = captain.run(&words).ok();
    let output = captain.run(&["task", "start", "add-login"]);
    tells(&world, output, None, "worker-add-login");
}

#[track_caller]
fn tells(world: &World, output: Output, home: Option<&str>, name: &str) {
    let output = output.ok();
    let conversation = world.agent(name).conversation();
    let facts = facts(&output);
    let mut keys = vec!["name", "conversation", "desktop"];
    if home.is_some() {
        keys.insert(0, "home");
    }
    let own: Vec<&str> = facts.iter().map(|(key, _)| *key).collect();
    assert_eq!(own, keys, "{output}");
    let value = |key: &str| facts.iter().find(|fact| fact.0 == key).map(|fact| fact.1);
    assert_eq!(value("home"), home, "{output}");
    assert_eq!(value("name"), Some(name), "{output}");
    // The agent can tell its conversation later.
    let told = value("conversation").unwrap();
    assert!(told.is_empty() || told == conversation, "{output}");
    // No desktop is set.
    assert_eq!(value("desktop"), Some(""), "{output}");
}

#[track_caller]
fn facts_of_an_opening_are_lines() -> (World, Agent) {
    let world = World::new();
    let shop = world.project("shop");
    let fix = shop.worktree("fix");
    let main = shop.dir.display().to_string();
    // The captain works in the main checkout, and not in the given folder.
    let output = world.user_in(&fix, &["open", "captain", "--name", "captain-shop"]);
    tells(&world, output, Some(&main), "captain-shop");
    let output = world.user_in(&fix, &["open", "captain"]).ok();
    assert_eq!(facts(&output), [], "nothing opened: {output}");

    let captain = world.agent("captain-shop");
    let open = ["open", "worker", &main, "--new", "--brief", "-"];
    for name in ["worker-shop", "worker-shop-2"] {
        tells(&world, captain.run_with_stdin(&open, BRIEF), None, name);
    }
    (world, captain)
}

/// The help of a command holds its use, one example, and its exit codes.
#[track_caller]
fn is_help_of(output: &Output, command: &str) {
    let name = format!("agents-army {command}");
    let lines: Vec<&str> = output
        .stdout
        .lines()
        .filter(|line| line.contains(&name))
        .collect();
    assert!(lines.len() > 1, "no use and example in {output}");
    // An example has a value in each place where the use has a name.
    let is_example = |line: &&str| {
        let has_place =
            |word: &str| word.starts_with('[') || (word.contains('<') && word.contains('>'));
        !line.to_lowercase().contains("usage") && !line.split_whitespace().any(has_place)
    };
    assert!(lines.iter().any(is_example), "no example in {output}");

    let codes: &[&str] = match command {
        "event" => &["0"],
        "help" | "docs" | "completion" => &["0", "2"],
        _ if WITH_78.contains(&command) => &["0", "1", "2", "78"],
        _ => &["0", "1", "2"],
    };
    lists_the_codes(output, codes);
}

/// The commands that a mistake in the configuration stops.
const WITH_78: [&str; 18] = [
    "adopt",
    "agent test",
    "config get",
    "config list",
    "doctor",
    "focus",
    "open",
    "promote",
    "recover",
    "restart",
    "resume",
    "run",
    "script check",
    "script lock",
    "script new",
    "script preview",
    "setup",
    "task start",
];

/// Another number can stand in the help, but not at the start of a line.
#[track_caller]
fn lists_the_codes(output: &Output, codes: &[&str]) {
    let words = words_of(&output.stdout);
    for code in ["0", "1", "2", "78"] {
        if codes.contains(&code) {
            assert!(words.contains(&code), "no code {code} in {output}");
            continue;
        }
        let first =
            |line: &str| words_of(line).into_iter().find(|word| !word.is_empty()) == Some(code);
        assert!(!output.stdout.lines().any(first), "code {code} in {output}");
        assert!(code != "78" || !words.contains(&code), "78 in {output}");
    }
}

// VERIFIES program:help-is-at-every-level
#[test]
#[ignore = "Help is at every level: needs the other commands of the contracts and `agents-army help`"]
fn help_is_at_every_level() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let before = (world.soldiers(), world.pending());

    // The scenario, with one full example.
    let help = captain.run(&["help", "task", "add"]).ok();
    let options = [
        "--track",
        "--summary",
        "--order",
        "--done-when",
        "--depends-on",
        "--touches",
        "--waits-for",
        "--agent",
        "--branch",
        "--note",
    ];
    let count = |word: &str| {
        let words = words_of(&help.stdout);
        words.into_iter().filter(|other| *other == word).count()
    };
    for option in options {
        assert!(count(option) > 0, "no `{option}` in {help}");
    }
    for required in &options[1..4] {
        assert!(
            count(required) > 1,
            "no `{required}` in the example: {help}"
        );
    }
    let list = captain.run(&["task", "list", "--json"]).ok().json();
    assert_eq!(list["tasks"].as_array().map(Vec::len), Some(0));

    let all = [&["help"][..], &["--help"], &["-h"]].map(|words| world.user(words).ok());
    // The program alone opens the general.
    lists_the_codes(&all[1], &["0", "1", "2", "78"]);
    for command in COMMANDS {
        let words: Vec<&str> = command.split(' ').collect();
        for all in &all {
            assert!(
                words_of(&all.stdout).contains(&words[0]),
                "no `{command}` in {all}"
            );
        }
        is_help_of(&world.user(&[&["help"], &words[..]].concat()).ok(), command);
        for flag in ["--help", "-h"] {
            is_help_of(&world.user(&[&words[..], &[flag]].concat()).ok(), command);
        }
        // The level above names it.
        if let [group, own] = words[..] {
            let above = world.user(&["help", group]).ok();
            assert!(words_of(&above.stdout).contains(&own), "{above}");
        }
    }

    // It does nothing else, also with a complete command before it.
    for flag in ["--help", "-h"] {
        let words = ["retire", "captain-shop", "--now", flag];
        let _ = world.user(&words).ok().says("--now").says("--wait");
    }
    assert!(captain.runs());
    assert_eq!((world.soldiers(), world.pending()), before);
    let version = world.user(&["--version"]).ok();
    assert!(
        version.stdout.contains(|sign: char| sign.is_ascii_digit()),
        "{version}"
    );
    assert_eq!(version.stdout.lines().count(), 1, "{version}");
}

/// What the list of the needs names, each word as the user writes it.
pub const NEEDS: [&str; 26] = [
    "systemd",
    "XDG_RUNTIME_DIR",
    "git",
    "systemctl",
    "agents-army setup",
    "PATH",
    "agents.list",
    "version.lowest",
    "agents-army agent settings",
    "agents-army agent test",
    "disableSideloadFlags",
    "Interrupt",
    "agents-army sandbox needs",
    "crossSessionInbound",
    "--profile",
    "uv",
    "kitty",
    "agents-army service run",
    "--here",
    "Python",
    "agents-army doctor service",
    "agents-army doctor config",
    "agents-army doctor agents",
    "agents-army doctor sandbox",
    "agents-army doctor scripts",
    "agents-army doctor places",
];
/// What a user who writes a profile reads.
pub const ON_A_PROFILE: &str = "Put into a profile only what a feature of agents-army needs. \
    The contract lists these things. Leave the model, the files, and each other setting to \
    the configuration of the agent.";
/// What a user reads with each setting for the sandbox of Codex.
pub const ON_A_SETTING: &str = "This setting also lets each command of the agent reach the \
    network, each server on this computer, and each socket that you can reach. agents-army \
    protects no file, no login, and no network. If you want that, put a jail or a sandbox of \
    your choice around the agent.";

/// A text as one line, without the marks of code.
pub fn as_one_line(text: &str) -> String {
    let text = text.replace('`', "");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// VERIFIES program:manual-is-inside
#[test]
#[ignore = "The manual is in the program: needs `agents-army docs`"]
fn manual_is_inside() {
    let world = World::new();
    world.install_cage(&["--no-network"]);
    world.configure("[agents]\ndefault = \"caged\"\n");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    assert!(!world.cage_starts().is_empty());
    let is_markdown = |output: &Output| {
        let title = output.stdout.lines().find(|line| !line.is_empty());
        assert!(title.is_some_and(|line| line.starts_with("# ")), "{output}");
    };
    let refresh = worker.run(&["docs", "refresh"]).ok();
    is_markdown(&refresh);
    let _ = refresh.says("agents-army refresh").says("handoff");

    let list = worker.run(&["docs"]).ok();
    let topics = words_of(&list.stdout);
    let mut whole = String::new();
    for domain in DOMAINS {
        assert!(topics.contains(&domain), "no `{domain}` in {list}");
        let topic = worker.run(&["docs", domain]).ok();
        is_markdown(&topic);
        whole += &topic.stdout;
    }
    // Each procedure has its steps, with the command that does it.
    for command in ["open", "adopt", "promote", "move", "retire", "ask"] {
        let command = format!("agents-army {command}");
        assert!(whole.contains(&command), "no topic names `{command}`");
    }
    for text in [ON_A_PROFILE, QUESTION, ON_A_SETTING] {
        let found = as_one_line(&whole).contains(text);
        assert!(found, "no topic says `{text}`");
    }
    // What the program needs.
    let setup = as_one_line(&worker.run(&["docs", "setup"]).ok().stdout);
    let marks = |one: char| !one.is_alphanumeric() && !"-_./".contains(one);
    let words: Vec<&str> = setup
        .split(marks)
        .map(|word| word.trim_end_matches('.'))
        .collect();
    for need in NEEDS {
        let found = words.contains(&need) || need.contains(' ') && setup.contains(need);
        assert!(found, "no `{need}` in {setup}");
    }
    assert!(topics.contains(&"first-day"), "no `first-day` in {list}");
    is_markdown(&world.user(&["docs", "first-day"]).ok());
    let _ = world.user(&["docs", "no-such-topic"]).ends_with(2);
}

/// A shipped agent that writes its words to `~/words` and its variables to
/// `~/variables`, and ends. While `~/stays` is there, it writes the id of its
/// conversation to `~/conversation` first, reports a turn, and runs on. It makes an
/// id of its own when it gets none, and its plugin runs when it gets one. The plugin
/// of `pi` has a name of its own for the id. Its other commands work, such as the one
/// for its version.
const SHIPPED: &str = "id= plugin= wait= field=session_id\n\
    [ \"${0##*/}\" != pi ] || field=conversation\n\
    for word; do\n\
    case $word in\n\
    sandbox) while [ \"$1\" != sandbox ]; do shift; done; shift 2; exec \"$@\";;\n\
    --version|version) echo 'robin 9999.0.0'; exit 0;;\n\
    list) echo '{\"sessions\": []}'; exit 0;;\n\
    agents) echo '[]'; exit 0;;\n\
    esac\n\
    case $last in --session-id|--session|--resume|resume) id=$word;; esac\n\
    case $word in --session-id=*|--session=*|--resume=*) id=${word#*=};; esac\n\
    case $word in --plugin-dir*|--extension*) plugin=yes;; esac\n\
    last=$word\n\
    done\n\
    export -p > ~/variables\n\
    printf '%s\\0' \"$@\" > ~/words.new\n\
    mv ~/words.new ~/words\n\
    [ -e ~/stays ] || exit 0\n\
    [ \"$id\" ] || id=$(cat /proc/sys/kernel/random/uuid)\n\
    printf '%s' \"$id\" > ~/conversation\n\
    if [ \"$plugin\" ]; then agents-army message wait --json > /dev/null & wait=$!; fi\n\
    for kind in started prompt turn_ended; do\n\
    printf '{\"%s\": \"%s\", \"prompt\": \"Look.\"}' \"$field\" \"$id\" | agents-army event $kind > /dev/null\n\
    done\n\
    while [ -e ~/stays ]; do sleep 0.05; done\n\
    [ -z \"$wait\" ] || kill \"$wait\"\n";

/// Install the stand-in of an agent with the profile that the program ships.
#[track_caller]
pub fn install_shipped(world: &World, name: &str) {
    // The host of a test has a profile of its own for `claude`.
    let _ = fs::remove_file(world.path(&format!("~/.config/agents-army/agents/{name}.toml")));
    world.install_shell_program(name, SHIPPED);
    world.enable_agent(name, &[name], name);
}

/// The words of the newest start of a shipped agent, which this takes away.
#[track_caller]
pub fn words_of_the_start(world: &World) -> Vec<String> {
    let file = world.path("~/words");
    let text = wait_for("start of the agent", || fs::read_to_string(&file).ok());
    fs::remove_file(&file).unwrap();
    let text = text.strip_suffix('\0').unwrap_or(&text);
    text.split('\0').map(str::to_owned).collect()
}

/// The value of an option, as the next word or behind a `=`.
pub fn value_of<'a>(words: &'a [String], option: &str) -> Option<&'a str> {
    let place = words
        .iter()
        .position(|word| word.split('=').next() == Some(option))?;
    let value = words[place].split_once('=').map(|(_, value)| value);
    value.or_else(|| words.get(place + 1).map(String::as_str))
}

/// What the table `What the program gives to an agent` of the contract names for an
/// agent: each text between backticks in its rows.
#[track_caller]
fn listed_for(agent: &str) -> Vec<String> {
    let file = "docs/specs/SPEC-agents/interface-contract.md";
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
    let title = "\n## What the program gives to an agent\n";
    let (_, table) = text.split_once(title).expect("no table in the contract");
    let table = table.split("\n## ").next().unwrap();
    let name = if agent == "claude" {
        "claude code"
    } else {
        agent
    };
    let agents = [
        "claude code",
        "claude-session",
        "codex",
        "codex-session",
        "pi",
    ];
    let mut listed = Vec::new();
    for row in table.lines().filter(|line| line.starts_with('|')).skip(2) {
        let cells: Vec<&str> = row.split('|').collect();
        let of = cells[2].to_lowercase();
        let of: Vec<&str> = of.split(',').map(str::trim).collect();
        // A row that names no agent holds for each one that fits its words.
        if of.contains(&name) || !of.iter().any(|one| agents.contains(one)) {
            listed.extend(cells[1].split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    assert!(!listed.is_empty(), "no row for `{agent}`");
    listed
}

/// Whether one of the texts begins with this word.
fn names(listed: &[String], word: &str) -> bool {
    listed
        .iter()
        .any(|text| text.split([' ', '=']).next() == Some(word))
}

/// Each word of a start stands in the table of the contract. The values that the
/// table states in words stand here. `quiet` says whether the rank turns the
/// notifications off.
#[track_caller]
fn has_only_the_listed_words(agent: &str, words: &[String], quiet: bool) {
    let listed = listed_for(agent);
    let of_codex = agent.starts_with("codex");
    let mut left = words.iter();
    if agent.ends_with("-session") {
        assert_eq!(left.next().map(String::as_str), Some("--"), "`{agent}`");
    }
    let mut is_quiet = false;
    while let Some(word) = left.next() {
        let (option, value) = word
            .split_once('=')
            .map_or((word.as_str(), None), |(option, value)| {
                (option, Some(value.to_owned()))
            });
        let is_word = option.starts_with('-') || option == "resume";
        let is_listed = is_word && names(&listed, option);
        assert!(is_listed, "`{agent}` gets `{word}` in {words:?}");
        // This one stands alone, and each other one has a value.
        if option == "--no-daemon" {
            continue;
        }
        let value = value.or_else(|| left.next().cloned()).unwrap_or_default();
        assert!(!value.is_empty(), "`{agent}`: no value of `{word}`");
        match option {
            // The text of the first turn is the last word.
            "--" => assert_eq!(left.next(), None, "`{agent}`: {words:?}"),
            "-c" => {
                is_quiet = true;
                assert!(listed.contains(&value), "`{agent}` gets `{value}`");
            }
            "--settings" => {
                is_quiet = true;
                let text: Value = serde_json::from_str(&value).unwrap();
                let only = json!({ "preferredNotifChannel": "notifications_disabled" });
                assert_eq!(text, only, "`{agent}`");
            }
            _ => {}
        }
    }
    let can = agent == "claude" || of_codex;
    assert_eq!(is_quiet, quiet && can, "`{agent}`: {words:?}");
}

/// The words that the features of the program need stand in a start, or in the
/// resume of this conversation.
#[track_caller]
fn has_the_needed_words(agent: &str, words: &[String], resumes: Option<&str>) {
    let of_codex = agent.starts_with("codex");
    let needed: &[&str] = match agent {
        "pi" => &["--extension", "--append-system-prompt", "--name"],
        _ if of_codex => &["--no-daemon"],
        _ => &["--plugin-dir", "--append-system-prompt-file", "--name"],
    };
    for option in needed {
        let is_there = value_of(words, option).is_some();
        assert!(is_there, "`{agent}` gets no `{option}` in {words:?}");
    }
    let Some(conversation) = resumes else {
        return;
    };
    if of_codex {
        // The hook reports only when a turn begins, so a text begins one.
        let text = "Your conversation is open again. Wait for the next message.";
        let ends = words.ends_with(&["--".to_owned(), text.to_owned()]);
        assert!(ends, "`{agent}`: {words:?}");
    }
    let option = match agent {
        "pi" => "--session",
        _ if of_codex => "resume",
        _ => "--resume",
    };
    let id = value_of(words, option);
    assert_eq!(id, Some(conversation), "`{agent}`: {words:?}");
}

/// Each key of a hook stands in the table, or belongs to the form of the file.
#[track_caller]
fn has_only_listed_keys<'a>(agent: &str, keys: impl Iterator<Item = &'a String>) {
    let listed = listed_for(agent);
    for key in keys {
        let of_the_form = ["hooks", "type", "command"].contains(&key.as_str());
        assert!(
            of_the_form || names(&listed, key),
            "`{agent}` gets the key `{key}`"
        );
    }
}

/// The program names no choice of the user in a variable of an agent.
#[track_caller]
fn has_no_variable_of_an_agent(world: &World, agent: &str) {
    let variables = world.read("~/variables");
    for line in variables.lines() {
        let name = line.strip_prefix("declare -x ").unwrap_or_default();
        for start in ["ANTHROPIC_", "CLAUDE_", "CODEX_", "OPENAI_", "PI_"] {
            assert!(!name.starts_with(start), "`{agent}` gets `{line}`");
        }
    }
}

/// The printed settings of Claude Code hold the hooks of the program, and of each
/// one only what a feature needs.
#[track_caller]
fn claude_gets_only_hooks(world: &World, agent: &str) {
    let output = world.user(&["agent", "settings", agent]).ok();
    let start = output.stdout.find('{').expect("no settings");
    let mut texts = serde_json::Deserializer::from_str(&output.stdout[start..]).into_iter();
    let settings: Value = texts.next().unwrap().unwrap();
    let has_only = |value: &Value| {
        has_only_listed_keys(agent, value.as_object().unwrap().keys());
    };
    has_only(&settings);
    let mut waits = Vec::new();
    for (event, entries) in settings["hooks"].as_object().unwrap() {
        for entry in entries.as_array().unwrap() {
            if event == "PermissionRequest" {
                // A menu is no wait for a permission.
                let matcher = entry["matcher"].as_str().unwrap();
                let menu = "AskUserQuestion";
                let mut parts = matcher.split('|');
                let takes_it = parts.any(|part| part.trim_matches(['^', '$', '(', ')']) == menu);
                assert!(matcher.contains(menu) && !takes_it, "{entry}");
            }
            has_only(entry);
            for hook in entry["hooks"].as_array().unwrap() {
                has_only(hook);
                let command = hook["command"].as_str().unwrap();
                if command.contains("agents-army message wait") {
                    assert!(command.contains("--exit-code 2"), "{hook}");
                    assert_eq!(hook["asyncRewake"], true, "{hook}");
                    assert_eq!(hook["timeout"], 2_147_483, "{hook}");
                    waits.push(event.as_str());
                } else {
                    assert!(command.contains("agents-army event "), "{hook}");
                }
            }
        }
    }
    waits.sort_unstable();
    assert_eq!(waits, ["SessionStart", "Stop"]);
    assert!(settings["hooks"]["PermissionRequest"].is_array());
}

/// The same for the printed settings of Codex, which hold one more key.
#[track_caller]
fn codex_gets_only_hooks_and_its_title(world: &World, agent: &str) {
    let output = world.user(&["agent", "settings", agent]).ok();
    let lines: Vec<&str> = output.stdout.lines().collect();
    // The name of the file stands around the settings.
    let settings = (0..lines.len())
        .flat_map(|start| (start + 1..=lines.len()).rev().map(move |end| (start, end)))
        .filter_map(|(start, end)| lines[start..end].join("\n").parse::<toml::Table>().ok())
        .find(|table| !table.is_empty());
    let settings = settings.unwrap_or_else(|| panic!("no settings in {output}"));
    let listed = listed_for(agent);
    for (table, value) in &settings {
        if table == "hooks" {
            continue;
        }
        for key in value.as_table().into_iter().flat_map(toml::Table::keys) {
            let key = format!("{table}.{key}");
            assert!(names(&listed, &key), "`{agent}` gets the key `{key}`");
        }
        assert!(value.is_table(), "`{agent}` gets the key `{table}`");
    }
    let title = settings["tui"]["terminal_title"].as_array().unwrap();
    assert!(title.iter().any(|item| item.as_str() == Some("session-id")));
    for entries in settings["hooks"].as_table().unwrap().values() {
        for entry in entries.as_array().unwrap() {
            has_only_listed_keys(agent, entry.as_table().unwrap().keys());
            for hook in entry["hooks"].as_array().unwrap() {
                has_only_listed_keys(agent, hook.as_table().unwrap().keys());
                let command = hook["command"].as_str().unwrap();
                assert!(command.contains("agents-army event "), "{hook}");
            }
        }
    }
}

// VERIFIES program:agent-stays-as-configured
#[test]
#[ignore = "An agent stays as the user configured it: needs `agents-army retire`, `agents-army resume`, and the failure of an opening whose agent ends at once"]
fn agent_stays_as_configured() {
    let world = World::new();
    let shop = world.project("shop");
    let agents = ["claude", "claude-session", "codex", "codex-session", "pi"];
    for agent in agents {
        install_shipped(&world, agent);
    }
    for quiet in [true, false] {
        world.configure(&format!("[ranks.captain]\nquiet = {quiet}\n"));
        for agent in agents {
            let words = ["open", "captain", "--new", "--agent", agent];
            // The agent ends at once, so no soldier stays.
            let _ = world.user_in(&shop.dir, &words).refused();
            let words = words_of_the_start(&world);
            has_only_the_listed_words(agent, &words, quiet);
            has_the_needed_words(agent, &words, None);
            has_no_variable_of_an_agent(&world, agent);
        }
    }

    // A resume gives nothing more, and nothing less.
    for agent in agents {
        world.write("~/stays", "");
        let words = [
            "open", "captain", "--new", "--name", "head", "--agent", agent,
        ];
        let _ = world.user_in(&shop.dir, &words).ok();
        let _ = words_of_the_start(&world);
        let conversation = world.read("~/conversation");
        fs::remove_file(world.path("~/stays")).unwrap();
        world.wait_for_soldier("head", "state", "ended");
        let _ = world.user(&["resume", "head"]).refused();
        let words = words_of_the_start(&world);
        has_only_the_listed_words(agent, &words, false);
        has_the_needed_words(agent, &words, Some(&conversation));
        let _ = world.user(&["retire", "head", "--now"]).ok();
    }

    for agent in ["claude", "claude-session"] {
        claude_gets_only_hooks(&world, agent);
    }
    for agent in ["codex", "codex-session"] {
        codex_gets_only_hooks_and_its_title(&world, agent);
    }
}

// VERIFIES program:shell-completes-names
#[test]
#[ignore = "The shell completes commands and names: needs `agents-army completion`"]
fn shell_completes_names() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let _ = world.open_under(&captain, "worker-cart", "worker", &shop.dir);
    add_task(&captain, "add-login");
    let question = captain.ask("Which way?");
    let shells = [
        (
            &["bash", "--norc"][..],
            "source <(agents-army completion bash)",
        ),
        (
            &["zsh", "-f"],
            "autoload -U compinit; compinit -D; source <(agents-army completion zsh)",
        ),
        (
            &["fish", "--no-config"],
            "agents-army completion fish | source",
        ),
    ];
    let answer = format!("answer {question}");
    let cases = [
        ("focus worker-l", "focus worker-login"),
        ("refr", "agents-army refresh"),
        ("task add --summ", "task add --summary"),
        (
            "task show --owner captain-shop add-l",
            "task show --owner captain-shop add-login",
        ),
        (&answer[..=7], &answer),
    ];
    for (shell, load) in shells {
        world.install_host_tool(shell[0]);
        let terminal = world.in_terminal(shell);
        terminal.keys(&format!("{load}; echo rea''dy\r"));
        let _ = terminal.shows("ready");
        for (typed, completed) in cases {
            terminal.keys(&format!("agents-army {typed}\t"));
            let _ = terminal.shows(completed);
            // The next line of the shell is empty again.
            terminal.keys("\x15");
            let _ = terminal.hides(completed);
        }
        terminal.close();
    }
}

// VERIFIES program:missing-tool-is-named-first
// VERIFIES inbox:history-is-kept
#[test]
#[ignore = "A missing tool is named before the work starts: needs the history of the items in git"]
fn a_missing_git_stops_no_question() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    world.uninstall("git");
    let question = captain.ask("Which way?");
    let items = world.pending();
    assert!(
        items.iter().any(|item| item["id"] == *question),
        "{items:?}"
    );
    let _ = world.user(&["answer", &question, "1"]).ok();
    let _ = captain.wait_for_message("the first way");
}

/// The captain of a project, and the agents `caged` and `robin`.
#[track_caller]
fn captain_with_two_more_agents(world: &World) -> (PathBuf, Agent) {
    world.install_cage(&[]);
    world.install_agent(&AgentProfile::new("robin"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    (shop.dir, captain)
}

// VERIFIES program:missing-tool-is-named-first
#[test]
fn an_opening_names_each_missing_tool() {
    let world = World::new();
    let (dir, captain) = captain_with_two_more_agents(&world);
    openings_name_each_missing_tool(&world, &dir, &captain);
}

#[track_caller]
fn openings_name_each_missing_tool(world: &World, dir: &Path, captain: &Agent) {
    world.configure("[ranks.worker]\nagent = \"caged\"\n");
    opens_nothing_without(world, dir, captain, &["cage"], &[]);
    world.configure("[places]\nterminal = \"lark\"\n");
    opens_nothing_without(world, dir, captain, &["robin"], &["--agent", "robin"]);
    opens_nothing_without(world, dir, captain, &["lark"], &[]);
}

/// An opening with no such programs starts nothing, and its error holds the
/// name of each one.
#[track_caller]
fn opens_nothing_without(
    world: &World,
    dir: &Path,
    captain: &Agent,
    missing: &[&str],
    more: &[&str],
) {
    let folder = dir.display().to_string();
    let soldiers = world.soldiers();
    let agents = world.agents().len();
    for tool in missing {
        world.uninstall(tool);
    }
    let words = [
        "open", "worker", &folder, "--new", "--name", "late", "--brief", "-",
    ];
    let words = [&words[..], more].concat();
    let mut output = captain.run_with_stdin(&words, BRIEF).refused();
    for tool in missing {
        output = output.error_says(tool);
    }
    // The list can need it too.
    if missing == ["git"] {
        world.install_host_tool("git");
    }
    assert_eq!(world.soldiers(), soldiers);
    assert_eq!(world.agents().len(), agents);
}

// VERIFIES program:missing-tool-is-named-first
#[test]
#[ignore = "A missing tool is named before the work starts: needs the look for each missing tool, `git` included, before a change, `agents-army script`, `agents-army service restart`, and `agents-army setup`"]
fn missing_tool_is_named_first() {
    let world = World::new();
    let (dir, captain) = captain_with_two_more_agents(&world);
    let script = "# /// script\n# requires-python = \">=3.12\"\n# ///\n\
        from agents_army import run, script\n\n\n\
        @script(reason=\"Move the pages.\")\ndef main() -> None:\n    run([\"true\"])\n";
    let file = dir.join("move.py");
    fs::write(&file, script).unwrap();
    let words = ["script", "new", "move-it", "move.py"];
    let output = captain.run(&words).refused().error_says("uv");
    assert!(output.stderr.to_lowercase().contains("python"), "{output}");
    assert!(world.pending().is_empty());
    opens_nothing_without(&world, &dir, &captain, &["git"], &[]);
    // Each one that is missing has its name in the error.
    world.configure("[places]\ndesktop = \"roost\"\n");
    let two = ["robin", "roost"];
    opens_nothing_without(&world, &dir, &captain, &two, &["--agent", "robin"]);
    world.install_agent(&AgentProfile::new("robin"));
    openings_name_each_missing_tool(&world, &dir, &captain);

    world.uninstall("systemctl");
    let service = world.service.pid();
    let restart = world.user(&["service", "restart"]).refused();
    let _ = restart.error_says("systemctl");
    assert_eq!(world.service.pid(), service);
    let fresh = World::before_setup();
    fresh.uninstall("systemctl");
    let before = fresh.snapshot("~/");
    assert!(!before.is_empty());
    let setup = fresh.user(&["setup", "--yes"]).refused();
    let _ = setup.error_says("systemctl");
    assert!(fresh.snapshot("~/") == before, "the setup changed a file");
}

// VERIFIES program:files-follow-the-xdg-folders
#[test]
#[ignore = "The files follow the XDG folders: needs `agents-army retire`, `agents-army completion`, `agents-army docs`, `agents-army help`, and `agents-army doctor` with no category"]
fn files_follow_the_xdg_folders() {
    let world = World::without_service();
    files_stand_in_the_folders(&world);
    some_commands_need_no_runtime_folder(&world);
}

// VERIFIES program:files-follow-the-xdg-folders
#[test]
fn each_file_stands_in_its_xdg_folder() {
    files_stand_in_the_folders(&World::without_service());
}

/// The world has no service that runs.
#[track_caller]
fn files_stand_in_the_folders(world: &World) {
    let shop = world.project("shop");
    let folders = [
        ("XDG_CONFIG_HOME", "conf"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_RUNTIME_DIR", "run"),
    ]
    .map(|(name, folder)| (name, world.path(&format!("~/other/{folder}"))));
    let old = world.path("~/.config/agents-army");
    for (path, (_, text)) in world.snapshot("~/.config/agents-army") {
        let to = folders[0].1.join("agents-army");
        let to = to.join(path.strip_prefix(&old).unwrap_or(&path));
        if path.is_file() {
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, text).unwrap();
        }
    }
    let file = folders[0].1.join("agents-army/config.toml");
    fs::write(&file, "[run]\njobs = 7\n").unwrap();
    world.configure("[run]\njobs = 3\n");
    world.write("~/other/run/.keep", "");
    let private = std::os::unix::fs::PermissionsExt::from_mode(0o700);
    fs::set_permissions(&folders[3].1, private).unwrap();

    let there = |words: &[&str]| -> UserCommand {
        folders
            .iter()
            .fold(world.command(words), |command, (name, path)| {
                command.env(name, &path.display().to_string())
            })
    };
    // The login of the user sets the folders, also for each new login shell.
    let login = ["~/.bash_profile", "~/.profile", "~/.zprofile"];
    let before = world.read(login[0]);
    let mut text = before.clone();
    for (name, path) in &folders {
        let _ = writeln!(text, "export {name}='{}'", path.display());
    }
    for file in login {
        world.write(file, &text);
    }
    let service = there(&["service", "run"]).start();
    let socket = folders[3].1.join("agents-army/user.sock");
    wait_for("socket", || socket.exists().then_some(()));
    let list = there(&["config", "list"]).run().ok();
    let _ = list
        .says(&format!("{}:2", file.display()))
        .says("run.jobs=7")
        .never_says("run.jobs=3");
    let _ = there(&["open", "general"]).dir(&shop.dir).run().ok();
    let general = world.agent("general");
    assert!(general.dir().starts_with(folders[2].1.join("agents-army")));
    let scratch = general.env("AGENTS_ARMY_SCRATCH").unwrap();
    let state = folders[1].1.join("agents-army");
    assert!(Path::new(scratch).starts_with(&state), "{scratch}");
    let socket = general.env("AGENTS_ARMY_SOCKET").unwrap();
    assert!(Path::new(socket).starts_with(&folders[3].1), "{socket}");
    for unused in ["~/.local/state/agents-army", "~/.local/share/agents-army"] {
        assert!(!world.path(unused).exists(), "{unused} exists");
    }
    assert!(!world.runtime_dir().exists());
    general.kill();
    service.kill();

    // Without the variables, the folders are the ones of the specification.
    let plain = |words: &[&str]| -> UserCommand {
        folders[..3]
            .iter()
            .fold(world.command(words), |command, (name, _)| {
                command.without_env(name)
            })
    };
    let unset = "unset XDG_CONFIG_HOME XDG_STATE_HOME XDG_DATA_HOME\n";
    for file in login {
        world.write(file, &format!("{before}{unset}"));
    }
    let service = plain(&["service", "run"]).start();
    let socket = world.runtime_dir().join("user.sock");
    wait_for("socket", || socket.exists().then_some(()));
    let _ = plain(&["open", "general"]).dir(&shop.dir).run().ok();
    let general = world.agent("general");
    let data = world.path("~/.local/share/agents-army");
    assert!(general.dir().starts_with(&data), "{:?}", general.dir());
    let scratch = general.env("AGENTS_ARMY_SCRATCH").unwrap();
    let state = world.path("~/.local/state/agents-army");
    assert!(Path::new(scratch).starts_with(&state), "{scratch}");
    let _ = plain(&["config", "list"])
        .run()
        .ok()
        .says(&format!("{}:2", old.join("config.toml").display()))
        .says("run.jobs=3");
    service.kill();
    for words in [&["list"][..], &["config", "list"], &["service", "run"]] {
        let command = world.command(words).without_env("XDG_RUNTIME_DIR");
        let _ = command.run().failed().error_says("XDG_RUNTIME_DIR");
    }
}

#[track_caller]
fn some_commands_need_no_runtime_folder(world: &World) {
    let run = |words: &[&str]| {
        let command = world.command(words).without_env("XDG_RUNTIME_DIR");
        command.run()
    };
    for words in [
        &["help"][..],
        &["help", "task", "add"],
        &["--help"],
        &["retire", "--help"],
        &["--version"],
        &["docs"],
        &["docs", "refresh"],
        &["completion", "bash"],
    ] {
        let output = run(words).ok();
        assert!(!output.stdout.is_empty(), "{output}");
    }
    let event = run(&["event", "turn_ended"]).ok();
    assert!(event.stdout.is_empty(), "{event}");
    let _ = event.error_says("XDG_RUNTIME_DIR");

    // The checks that need no such folder run too.
    let checks = run(&["doctor", "--json"]).json()["checks"].clone();
    let checks = checks.as_array().unwrap();
    let of_service = |check: &&Value| check["category"] == "service";
    let failed = |check: &Value| check["result"] == "failed";
    assert!(checks.iter().filter(of_service).any(failed), "{checks:#?}");
    for category in ["config", "agents", "places", "scripts"] {
        let mut of_it = checks.iter().filter(|check| check["category"] == category);
        let ran = of_it.any(|check| check["result"] != "skipped");
        assert!(ran, "no check of {category} ran: {checks:#?}");
    }
}

/// The user stops the service and works on in an agent that is no soldier.
#[track_caller]
fn works_on_with_no_service() {
    let world = World::new();
    let blog = world.project("blog");
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let _ = world.unknown_soldier(&blog.dir);
    world.service.stop();
    let log = || world.snapshot_if_any("~/.local/state/agents-army/log");
    let before = log();
    // The settings of this agent run the command at each prompt.
    by_hand.start_turn("Go on.");
    by_hand.end_turn();
    let start = Instant::now();
    let _ = by_hand.run_with_stdin(&["event", "prompt"], "{}").ok();
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(log(), before);

    world.start_service();
    let _ = world.unknown_soldier(&blog.dir);
    never_within(ONE_SECOND, "item of the event", || world.pending().pop());
    assert_eq!(log_lines(&world, "event"), Vec::<String>::new());
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn the_user_works_on_with_no_service() {
    works_on_with_no_service();
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs `agents-army handoff`, `agents-army refresh`, the dashboard, the desktop notification, the failure of an opening whose agent ends at once, and the end of a turn by the state that the agent reports"]
fn failure_without_a_screen_is_seen() {
    works_on_with_no_service();
    each_lost_event_counts_once();
    a_later_event_keeps_the_state("works", "working");
    a_later_event_keeps_the_state("rests", "idle");
    a_command_shows_its_failure_beside_a_hanging_service();
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    worker.start_turn("Go on in a fresh context.");
    let _ = worker.run(&["handoff", "new"]).ok();
    let _ = worker
        .run_with_stdin(&["handoff", "story", "-"], STORY)
        .ok();
    let _ = worker.run(&["refresh"]).ok();
    world.program_fails("claude", "Please log in");
    worker.end_turn();

    let item = world.wait_for_item("stuck", Some("worker-login"));
    assert_eq!(item["box"], "inbox");
    let title = item["title"].as_str().unwrap();
    assert!(title.starts_with("failure: "), "{item}");
    assert!(title.contains("Please log in"), "{item}");
    assert!(item["id"].as_str().unwrap().starts_with('w'), "{item}");
    let items = world.pending();
    assert_eq!(items.len(), 1, "{items:?}");
    let inbox = world.in_terminal(&["agents-army", "inbox", "--tab", "stuck"]);
    let _ = inbox.shows("worker-login").shows("Please log in");
    let _ = inbox.wait_until("each next step", |screen| {
        screen.contains("resume") && screen.contains("restart")
    });
    let log = world.snapshot("~/.local/state/agents-army/log");
    let tells = |text: &[u8]| {
        let text = String::from_utf8_lossy(text);
        text.contains("worker-login") && text.contains("Please log in")
    };
    assert!(
        log.values().any(|(_, text)| tells(text)),
        "nothing in the log"
    );

    // The user ends it with a key.
    inbox.keys("x");
    wait_for("end of the item", || {
        world.pending().is_empty().then_some(())
    });
}

/// The lines of the log that hold a text.
#[track_caller]
pub fn log_lines(world: &World, text: &str) -> Vec<String> {
    let log = world.snapshot("~/.local/state/agents-army/log");
    let texts = log.values().map(|(_, text)| String::from_utf8_lossy(text));
    let lines = texts.flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>());
    lines.filter(|line| line.contains(text)).collect()
}

/// The user chooses an entry of the desktop menu that runs this command.
#[track_caller]
fn from_the_menu(world: &World, words: &[&str]) -> Output {
    world.command(words).with_no_terminal().run()
}

/// The one item of a failure that waits now.
#[track_caller]
fn one_failure(world: &World) -> Value {
    let item = world.wait_for_item("stuck", None);
    assert_eq!(world.pending(), std::slice::from_ref(&item));
    assert_eq!(item["box"], "inbox");
    let title = item["title"].as_str().unwrap();
    assert!(title.starts_with("failure: "), "{item}");
    let number = item["id"].as_str().unwrap().strip_prefix('w');
    assert!(number.unwrap().parse::<u64>().is_ok(), "{item}");
    item
}

/// The one notification on the desktop, which names these words.
#[track_caller]
fn one_notification(desktop: &Notifications, words: &[&str]) -> Notification {
    wait_for(&format!("notification with {words:?}"), || {
        let mut shown = desktop.shown();
        assert!(shown.len() < 2, "{shown:#?}");
        let shown = shown.pop()?;
        let text = format!("{}\n{}", shown.title, shown.text);
        words
            .iter()
            .all(|word| text.contains(word))
            .then_some(shown)
    })
}

/// The user ends an item with its key, and closes the dashboard.
#[track_caller]
fn end_the_item(world: &World, item: &Value, shows: &[&str]) {
    let id = item["id"].as_str().unwrap();
    let inbox = dashboard::open(world, &[id, "--tab", "stuck"]);
    for text in shows {
        inbox.shows(text);
    }
    inbox.keys("x");
    wait_for("end of the item", || {
        world
            .pending()
            .iter()
            .all(|item| item["id"] != id)
            .then_some(())
    });
    dashboard::end(&inbox);
}

const MISTAKE: &str = "[run]\njobs = \"many\"\n";

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the dashboard and the desktop notification"]
fn a_failure_from_the_menu_is_seen() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let fails = || {
        world.configure(MISTAKE);
        let output = from_the_menu(&world, &[]).ends_with(78);
        world.configure("");
        output.error_says("run.jobs")
    };
    let error = fails();
    let first = one_failure(&world);
    assert!(
        first["title"].as_str().unwrap().contains("run.jobs"),
        "{first}"
    );
    assert_eq!(first["soldier"], Value::Null);
    assert_eq!(first["last"], first["since"]);
    let shown = one_notification(&desktop, &["agents-army", "run.jobs"]);
    let last = error.stderr.trim_end().lines().last().unwrap();
    assert_eq!(log_lines(&world, last).len(), 1, "{error}");

    // The same failure again shows the notification again, and no second item. The
    // times have seconds, so one passes before it.
    desktop.close(shown.id);
    never_within(ONE_SECOND * 2, "notification", || desktop.shown().pop());
    let _ = fails();
    let _ = one_notification(&desktop, &["run.jobs"]);
    came_again(&world, &first);
    assert_eq!(log_lines(&world, last).len(), 2);

    // Another failure is another item, and both names are in one notification.
    let words = ["focus", "worker-nobody"];
    let _ = from_the_menu(&world, &words).refused();
    let second = wait_for("second item", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["id"] != first["id"])
    });
    assert_eq!(world.pending().len(), 2);
    let _ = one_notification(&desktop, &["run.jobs", "focus", "worker-nobody"]);
    end_the_item(&world, &second, &["focus", "worker-nobody"]);
    came_again(&world, &first);

    // After its end, the same failure is a new item.
    let texts = ["run.jobs", "First time: ", "Last time: "];
    end_the_item(&world, &first, &texts);
    wait_for("desktop with no notification", || {
        desktop.shown().is_empty().then_some(())
    });
    let _ = fails();
    let third = one_failure(&world);
    assert!(third["id"] != first["id"] && third["id"] != second["id"]);
    let _ = one_notification(&desktop, &["run.jobs"]);
}

/// The item of an earlier failure is still the only one, and shows a later time.
#[track_caller]
fn came_again(world: &World, first: &Value) {
    let again = wait_for("later time", || {
        let item = one_failure(world);
        (item["last"] != first["last"]).then_some(item)
    });
    for field in ["id", "title", "soldier", "since"] {
        assert_eq!(again[field], first[field], "{again}");
    }
    times::is_utc(&again["last"]);
    assert!(again["last"].as_str() > again["since"].as_str(), "{again}");
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the desktop notification"]
fn a_hook_that_fails_again_is_one_item() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let fails = || {
        let event = worker.run_with_stdin(&["event", "turn_ended"], "{ no JSON");
        let event = event.ok();
        assert!(!event.stderr.is_empty(), "{event}");
        assert!(event.stdout.is_empty(), "{event}");
    };
    fails();
    let first = one_failure(&world);
    assert_eq!(first["soldier"], "worker-login");
    let shown = one_notification(&desktop, &["worker-login"]);
    desktop.close(shown.id);
    never_within(ONE_SECOND * 2, "notification", || desktop.shown().pop());

    // Nobody chose this command, so its notification stays away.
    fails();
    came_again(&world, &first);
    never_within(ONE_SECOND, "notification", || desktop.shown().pop());

    // The id of another conversation is no failure.
    let known = world.pending();
    let other = "{ \"hook\": \"on_stop\", \"session_id\": \"another\" }";
    let _ = worker.run_with_stdin(&["event", "turn_ended"], other).ok();
    never_within(ONE_SECOND, "change", || {
        Some(world.pending()).filter(|items| *items != known)
    });
}

/// The item in full holds these texts from the top to the bottom.
#[track_caller]
fn stand_in_this_order(world: &World, item: &Value, texts: &[&str]) {
    let inbox = dashboard::open(world, &[item["id"].as_str().unwrap(), "--tab", "stuck"]);
    inbox.wait_until("texts in their order", |screen| {
        // The list beside it can hold the first error too.
        let mut rest = screen;
        texts.iter().all(|text| {
            let place = rest.find(text);
            rest = place.map_or("", |place| &rest[place + text.len()..]);
            place.is_some()
        })
    });
    dashboard::end(&inbox);
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the dashboard"]
fn the_user_ends_the_item_of_a_hook() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    // Each failure counts, also with another error than the one before.
    for kind in ["walk", "climb"] {
        let _ = worker.run_with_stdin(&["event", kind], "{}").ok();
    }
    let first = one_failure(&world);
    let texts = [
        "worker-login",
        "First time: ",
        "walk",
        "Last time: ",
        "climb",
        "Failures: 2",
    ];
    stand_in_this_order(
        &world,
        &first,
        &["First time: ", "walk", "Last time: ", "climb"],
    );
    end_the_item(&world, &first, &texts);

    let _ = worker.run_with_stdin(&["event", "swim"], "{}").ok();
    let second = one_failure(&world);
    assert_eq!(second["soldier"], "worker-login");
    assert_ne!(second["id"], first["id"]);
    end_the_item(&world, &second, &["worker-login"]);
}

/// The time in which the service finds a failure after it goes on: the minute of the
/// rule, and three seconds for the commands that look.
const A_MINUTE_WITH_ROOM: Duration = Duration::from_secs(63);

// VERIFIES program:failure-without-a-screen-is-seen
// VERIFIES agents:stuck-soldier-is-noticed
// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_event_that_a_hanging_service_missed_is_found() {
    let _ = lost_events_are_found();
}

/// Neither a second look nor a new start counts a failure again.
#[track_caller]
fn each_lost_event_counts_once() {
    let (world, items) = lost_events_are_found();
    for item in &items {
        let name = item["soldier"].as_str().unwrap();
        // The event of this one failed a second time.
        let number = 1 + usize::from(name == "worker-works");
        end_the_item(&world, item, &[name, &format!("Failures: {number}")]);
    }
}

// VERIFIES program:failure-without-a-screen-is-seen
// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_event_after_a_lost_one_keeps_the_state() {
    a_later_event_keeps_the_state("works", "working");
}

// VERIFIES program:failure-without-a-screen-is-seen
// VERIFIES agents:stuck-soldier-is-noticed
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the end of a turn by the state that the agent reports"]
fn a_turn_that_the_agent_ended_stays_ended_after_a_lost_event() {
    a_later_event_keeps_the_state("rests", "idle");
}

/// A soldier has a failure that the service did not find yet. Then an event of one
/// soldier arrives, and the agent of the other one gives this answer, which means this
/// state. The service ends, and the next one finds both failures.
#[track_caller]
fn a_later_event_keeps_the_state(answer: &str, state: &str) {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").tells_that_it_rests());
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let asks = agents::waits_at_a_prompt(&world, &shop.dir, "worker-asks");
    let id = asks.conversation();
    let report = |state: &str| agents::report(&world, &[(&id, "yes", json!(state))]);
    report("asks");
    world.service.stop();
    let both = [&worker, &asks];
    let lines = both.map(|agent| fails_with_no_service(&world, agent));
    world.start_service();
    let _ = failures_of(&world, Some("worker-login"));
    world.wait_for_soldier("worker-login", "state", "unknown");
    // An event after the service found the failure gives the state.
    let _ = service::event(&worker, "prompt", &worker.conversation());
    world.wait_for_soldier("worker-login", "state", "working");

    // Each soldier has one more failure in this second.
    let clock = worker.run_program(&["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"]);
    let time = clock.ok().stdout.trim().to_owned();
    wait_for_the_next_second();
    let _ = service::event(&worker, "turn_ended", &worker.conversation());
    world.wait_for_soldier("worker-login", "state", "idle");
    // The user leaves the prompt, which sends no event.
    world.terminal.tab_of("worker-asks").main().keys("\x1b");
    let _ = asks.wait_until(Doing::Idle);
    report(answer);
    wait_up_to(Duration::from_secs(22), "answer of the agent", || {
        (world.soldier("worker-asks")["state"] == state).then_some(())
    });

    world.service.stop();
    for (agent, line) in both.into_iter().zip(&lines) {
        leave_in_the_scratch_folder(agent, &[failed_at(line, &time, "wren")]);
    }
    world.start_service();
    let states = [("worker-login", "idle"), ("worker-asks", state)];
    for (name, _) in states {
        wait_for("later failure in the item", || {
            let items = world.pending();
            let mut own = items.iter().filter(|item| item["soldier"] == name);
            own.any(|item| item["last"] == *time).then_some(())
        });
    }
    never_within(ONE_SECOND, "other state", || {
        states
            .iter()
            .find(|(name, state)| world.soldier(name)["state"] != *state)
    });
}

#[track_caller]
fn idle_worker(world: &World, dir: &Path, name: &str, agent: &str) -> Agent {
    let words = ["open", "worker", "--new", "--name", name, "--agent", agent];
    let _ = world.user_in(dir, &words).ok();
    world.wait_for_soldier(name, "state", "idle");
    world.agent(name)
}

/// The event of each soldier gets lost while the service hangs. All of them wait
/// for the same minute. Gives the item of each soldier.
#[track_caller]
fn lost_events_are_found() -> (World, Vec<Value>) {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").tells_that_it_rests());
    // The program sends this one a notice of a message only while no turn runs.
    world.install_agent(&AgentProfile::new("wren").way(Way::EventOrCommand));
    world.install_cage(&[]);
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let rests = idle_worker(&world, &shop.dir, "worker-rests", "wren");
    let busy = idle_worker(&world, &shop.dir, "worker-works", "wren");
    let later = world.open("worker-later", "worker", &shop.dir);
    let slow = world.open("worker-slow", "worker", &shop.dir);
    let caged = idle_worker(&world, &shop.dir, "worker-caged", "caged");
    let asks = agents::waits_at_a_prompt(&world, &shop.dir, "worker-asks");
    let state_of_asks = |state: &str| {
        let id = asks.conversation();
        agents::report(&world, &[(&id, "yes", json!(state))]);
    };
    state_of_asks("asks");
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let unknown = world.unknown_soldier(&blog.dir);
    world.wait_for_soldier(&unknown, "state", "idle");
    busy.start_turn("Go on.");
    world.wait_for_soldier("worker-works", "state", "working");

    let service = service::hangs(&world);
    let lost = [
        (&rests, "prompt"),
        (&busy, "turn_ended"),
        (&later, "prompt"),
        (&caged, "prompt"),
        (&asks, "tool"),
    ]
    .map(|(agent, kind)| {
        let event = json!({ "hook": kind, "session_id": agent.conversation() });
        agent.start(&["event", kind], &event.to_string())
    });
    let from_the_menu = world.command(&["heron"]).with_no_terminal().start();
    let _ = service::event(&by_hand, "prompt", &by_hand.conversation());
    for event in lost {
        let _ = event.wait().ok().error_says("service");
    }
    // A command of the user writes its line too, and no item comes for it.
    let error = from_the_menu.wait().ends_with(2);
    let of_the_user = || log_lines(&world, "agents-army heron");
    assert_eq!(of_the_user().len(), 1, "{:?}", of_the_user());
    assert!(holds_a_cause(&of_the_user()[0], &error), "{error}");
    // The sandbox closes the log to its soldier.
    let lines = log_lines(&world, "agents-army event");
    assert_eq!(lines.len(), 4, "{lines:?}");
    let own = Path::new(caged.env("AGENTS_ARMY_SCRATCH").unwrap()).join("failures.log");
    assert_eq!(fs::read_to_string(&own).unwrap().lines().count(), 1);
    // The user leaves the prompt, which sends no event.
    world.terminal.tab_of("worker-asks").main().keys("\x1b");
    let _ = asks.wait_until(Doing::Idle);
    // An answer or an event of the same second leaves the state open.
    wait_for_the_next_second();
    state_of_asks("works");
    service::goes_on(&world, service);
    let _ = service::event(&later, "prompt", &later.conversation());

    // The event of this one gave up only after the service went on.
    let clock = slow.run_program(&["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"]);
    let time = clock.ok().stdout;
    leave_in_the_scratch_folder(&slow, &[failed_at(&lines[0], time.trim(), "")]);

    let failures = || {
        let mut items = world.pending();
        items.retain(|item| item["title"].as_str().unwrap().starts_with("failure: "));
        items
    };
    let items = wait_up_to(A_MINUTE_WITH_ROOM, "item of each soldier", || {
        // An event arrived after the failure of this one.
        assert_eq!(world.soldier("worker-later")["state"], "working");
        let items = failures();
        (items.len() >= 6).then_some(items)
    });
    let mut names: Vec<&str> = items
        .iter()
        .map(|item| item["soldier"].as_str().unwrap_or("nobody"))
        .collect();
    names.sort_unstable();
    let all = ["asks", "caged", "later", "rests", "slow", "works"];
    let all = all.map(|name| format!("worker-{name}"));
    assert_eq!(names, all);
    for item in &items {
        assert_eq!(item["since"], item["last"], "{item}");
    }
    for name in [
        "worker-rests",
        "worker-works",
        "worker-caged",
        "worker-slow",
    ] {
        world.wait_for_soldier(name, "state", "unknown");
    }
    assert_eq!(world.soldier("worker-later")["state"], "working");
    assert_eq!(world.soldier(&unknown)["state"], "idle");
    assert!(!own.exists());
    // The answer of the agent came after the failure.
    wait_up_to(Duration::from_secs(22), "answer of the agent", || {
        (world.soldier("worker-asks")["state"] == "working").then_some(())
    });
    assert_eq!(failures(), items);

    the_last_event_tells_of_the_turn(&world, &rests, &busy);
    a_start_finds_it_too(&world, &busy, &items);
    assert_eq!(of_the_user().len(), 1, "{:?}", of_the_user());
    (world, items)
}

/// Both states show as `unknown`. The last event of one soldier is the end of a turn,
/// and the one of the other soldier is the begin of a turn.
#[track_caller]
fn the_last_event_tells_of_the_turn(world: &World, rests: &Agent, busy: &Agent) {
    let text = "info: the bell is red";
    for name in ["worker-works", "worker-rests"] {
        let _ = world.user(&["message", name, text]).ok();
    }
    let _ = rests.wait_for_message(text);
    // The next hang of the service takes no event of this turn.
    let _ = rests.wait_until_idle();
    world.wait_for_soldier("worker-rests", "state", "idle");
    let has_it = || {
        let context = busy.context();
        let mut texts = context.iter().filter(|entry| entry.role == "message");
        texts.any(|entry| entry.text.contains(text)).then_some(())
    };
    never_within(ONE_SECOND, "message in a turn", has_it);
    busy.end_turn();
    let _ = busy.wait_for_message(text);
    world.wait_for_soldier("worker-works", "state", "idle");
}

/// The service ends while it hangs, and the next one finds the failure at its start.
/// It counts no earlier failure again.
#[track_caller]
fn a_start_finds_it_too(world: &World, busy: &Agent, before: &[Value]) {
    let _ = service::hangs(world);
    let _ = service::event(busy, "prompt", &busy.conversation());
    world.service.crash();
    world.service.wait_until_ready();
    world.wait_for_soldier("worker-works", "state", "unknown");
    let has_it = |item: &Value| item["soldier"] == "worker-works";
    for old in before {
        let mut now = world.pending().into_iter();
        let now = now.find(|item| item["id"] == old["id"]).unwrap();
        assert_eq!(now["since"], old["since"], "{now}");
        assert_eq!(now["last"] != old["last"], has_it(old), "{now}");
    }
    assert_eq!(world.pending().len(), before.len());
}

/// The item of a soldier for all failures of its hooks.
#[track_caller]
fn failures_of(world: &World, soldier: Option<&str>) -> Value {
    wait_for(&format!("item of the failures of {soldier:?}"), || {
        let mut items = world.pending();
        items.retain(|item| item["soldier"].as_str() == soldier);
        assert!(items.len() < 2, "{items:#?}");
        let title = items.first()?["title"].as_str().unwrap();
        assert!(title.starts_with("failure: "), "{items:?}");
        items.pop()
    })
}

/// The lines of the item in full, without its count. No number and no width of
/// a space tells two of them apart. The line with the count stands beside them.
#[track_caller]
fn whole_item(world: &World, item: &Value) -> (Vec<String>, String) {
    let inbox = dashboard::open(world, &[item["id"].as_str().unwrap(), "--tab", "stuck"]);
    let _ = inbox.shows("Failures: ");
    let screen = inbox.screen();
    let count = screen.lines().find(|line| line.contains("Failures: "));
    let count = count.unwrap_or_default().trim_end().to_owned();
    let screen = screen.replace(char::is_numeric, "");
    dashboard::end(&inbox);
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let lines = screen.lines().filter(|line| !line.contains("Failures:"));
    (lines.map(words).collect(), count)
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the desktop notification"]
fn failures_of_a_hook_share_one_item() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let fails = |agent: &Agent, kind: &str| {
        let event = agent.run_with_stdin(&["event", kind], "{}").ok();
        assert!(event.stderr.contains(kind), "{event}");
    };
    fails(&worker, "swim-1");
    let first = failures_of(&world, Some("worker-login"));
    assert!(
        first["title"].as_str().unwrap().contains("swim-1"),
        "{first}"
    );
    let shown = one_notification(&desktop, &["worker-login"]);
    desktop.close(shown.id);
    never_within(ONE_SECOND, "notification", || desktop.shown().pop());
    for number in 2..=30 {
        fails(&worker, &format!("swim-{number}"));
    }
    never_within(ONE_SECOND, "notification", || desktop.shown().pop());
    fails(&captain, "fly");
    let _ = failures_of(&world, Some("captain-shop"));
    let again = failures_of(&world, Some("worker-login"));
    for field in ["id", "title", "since"] {
        assert_eq!(again[field], first[field], "{again}");
    }
    assert_eq!(world.pending().len(), 2);
    let _ = one_notification(&desktop, &["captain-shop"]);
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_failure_with_a_reader_is_only_in_the_log() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let _ = worker
        .run(&["message", "worker-logn", "Rebase first."])
        .refused();
    let line = wait_for("line in the log", || log_lines(&world, "worker-logn").pop());
    assert!(line.contains("worker-login"), "{line}");
    // The user reads the error of this one on the terminal.
    let _ = world.user(&["focus", "worker-nobody"]).refused();
    never_within(ONE_SECOND, "item or notification", || {
        let (items, shown) = (world.pending(), desktop.shown());
        (!items.is_empty() || !shown.is_empty()).then_some((items, shown))
    });
}

/// A text holds a line of the error of a command, with its label or without it.
fn holds_a_cause(text: &str, output: &Output) -> bool {
    let mut lines = output.stderr.lines().filter(|line| !line.trim().is_empty());
    lines.any(|line| {
        let cause = line.split_once(": ").map_or(line, |(_, cause)| cause);
        text.contains(cause)
    })
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the dashboard and the desktop notification"]
fn a_failure_with_no_service_is_seen() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    world.service.stop();

    // An event ends with 0, and shows nothing yet.
    for kind in ["prompt", "turn_ended"] {
        let event = worker.run(&["event", kind]).ok();
        assert!(!event.stderr.is_empty(), "{event}");
        assert!(event.stdout.is_empty(), "{event}");
        assert_eq!(log_lines(&world, &format!("event {kind}")).len(), 1);
    }
    // The settings of an agent hold a code that no program can end with.
    let output = worker.run(&WRONG_WAIT).ends_with(2);
    let lines = log_lines(&world, &WRONG_WAIT.join(" "));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(holds_a_cause(&lines[0], &output), "{lines:?} {output}");
    assert!(lines[0].contains("worker-login"), "{lines:?}");
    never_within(A_MOMENT, "notification", || desktop.shown().pop());

    // A command of the user shows its own notification, which goes away.
    let error = from_the_menu(&world, &["focus", "worker-login"]).refused();
    let shown = one_notification(&desktop, &["agents-army focus worker-login"]);
    assert_eq!((shown.urgency, shown.expire_timeout), (1, -1), "{shown:?}");
    assert!(holds_a_cause(&shown.text, &error), "{shown:?} for {error}");
    let lines = log_lines(&world, "focus worker-login");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(holds_a_cause(&lines[0], &error), "{lines:?} for {error}");
    desktop.close(shown.id);

    world.start_service();
    let of_the_event = || {
        let items = world.pending().into_iter();
        items
            .filter(|item| item["soldier"] == "worker-login")
            .collect::<Vec<_>>()
    };
    let item = wait_for("item of the event", || of_the_event().pop());
    assert!(
        item["title"].as_str().unwrap().starts_with("failure: "),
        "{item}"
    );
    let shown = one_notification(&desktop, &["worker-login"]);
    assert_eq!((shown.urgency, shown.expire_timeout), (2, 0), "{shown:?}");
    never_within(A_MOMENT, "second item", || {
        (of_the_event().len() != 1).then(of_the_event)
    });

    // The next start does not read the old lines again.
    end_the_item(&world, &item, &["worker-login", "Failures: 3"]);
    world.service.stop();
    world.start_service();
    never_within(ONE_SECOND, "old failure", || of_the_event().pop());
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the desktop notification"]
fn a_command_that_a_hanging_service_missed_is_seen() {
    a_command_shows_its_failure_beside_a_hanging_service();
}

/// The service gives no answer to the report of a command of the user. So the command
/// does the same as with no service, and the service does nothing later.
#[track_caller]
fn a_command_shows_its_failure_beside_a_hanging_service() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let _ = world.user(&["list"]).ok();
    let service = service::hangs(&world);
    let error = from_the_menu(&world, &["heron"]).ends_with(2);
    let shown = one_notification(&desktop, &["agents-army heron"]);
    assert_eq!((shown.urgency, shown.expire_timeout), (1, -1), "{shown:?}");
    assert!(holds_a_cause(&shown.text, &error), "{shown:?} for {error}");
    assert_eq!(log_lines(&world, "agents-army heron").len(), 1);
    desktop.close(shown.id);

    service::goes_on(&world, service);
    never_within(ONE_SECOND * 2, "item or notification", || {
        (!world.pending().is_empty() || !desktop.shown().is_empty()).then_some(())
    });
    world.service.stop();
    world.start_service();
    never_within(ONE_SECOND, "item or notification", || {
        (!world.pending().is_empty() || !desktop.shown().is_empty()).then_some(())
    });
    assert_eq!(log_lines(&world, "agents-army heron").len(), 1);
}

/// A command of the settings of an agent, with a code out of the range.
const WRONG_WAIT: [&str; 4] = ["message", "wait", "--exit-code", "300"];

/// Stop the service, let the hook of a soldier fail, and give the file in its
/// scratch folder.
#[track_caller]
fn fail_behind_a_sandbox(world: &World, worker: &Agent) -> PathBuf {
    world.service.stop();
    let _ = worker.run(&["event", "turn_ended"]).ok();
    let scratch = Path::new(worker.env("AGENTS_ARMY_SCRATCH").unwrap());
    let file = scratch.join("failures.log");
    assert!(file.is_file(), "no {}", file.display());
    assert!(log_lines(world, "event turn_ended").is_empty());
    file
}

/// The time of a line of the log.
#[track_caller]
fn time_of(line: &str) -> String {
    let time = line.split_whitespace().next().unwrap().to_owned();
    times::is_utc(&Value::from(&*time));
    time
}

/// A line holds its time in whole seconds.
#[track_caller]
fn wait_for_the_next_second() {
    let seconds = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let before = seconds();
    wait_for("next second", || (seconds() > before).then_some(()));
}

/// The same failure at another time, with one more word at the end of its error.
#[track_caller]
fn failed_at(line: &str, time: &str, word: &str) -> String {
    let line = line.replacen(&time_of(line), time, 1);
    format!("{} {word}\n", line.trim_end())
}

/// The failure of a soldier with no service, as its line in the log.
#[track_caller]
fn fails_with_no_service(world: &World, agent: &Agent) -> String {
    let _ = agent.run(&["event", "turn_ended"]).ok();
    let name = agent.soldier().unwrap();
    let mut lines = log_lines(world, "event turn_ended");
    lines.retain(|line| line.contains(name));
    assert_eq!(lines.len(), 1, "{lines:?}");
    lines.remove(0)
}

/// Write the lines that the soldier could not write into the log.
#[track_caller]
fn leave_in_the_scratch_folder(agent: &Agent, lines: &[String]) {
    let scratch = Path::new(agent.env("AGENTS_ARMY_SCRATCH").unwrap());
    fs::write(scratch.join("failures.log"), lines.concat()).unwrap();
}

/// The item of a soldier has these times, and its title holds this word.
#[track_caller]
fn began_with(item: &Value, word: &str, since: &str, last: &str) {
    assert!(item["title"].as_str().unwrap().contains(word), "{item}");
    assert_eq!(item["since"], since, "{item}");
    assert_eq!(item["last"], last, "{item}");
}

/// Two times long before each test. Both have the same date in each time zone.
const EARLY: &str = "2020-02-03T12:05:06Z";
const LESS_EARLY: &str = "2021-02-03T12:05:06Z";

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn failures_count_in_the_order_of_their_times() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    world.service.stop();
    // The failure of the captain is later than the one of the worker.
    let of_worker = fails_with_no_service(&world, &worker);
    let first = time_of(&of_worker);
    wait_for_the_next_second();
    let of_captain = fails_with_no_service(&world, &captain);
    let last = time_of(&of_captain);
    assert!(last > first, "{last} after {first}");

    // For one soldier, the earliest failure is in its own file, and there it is not
    // the first line. For the other one, it is in the log.
    leave_in_the_scratch_folder(
        &captain,
        &[
            failed_at(&of_captain, LESS_EARLY, "wren"),
            failed_at(&of_captain, EARLY, "heron"),
        ],
    );
    leave_in_the_scratch_folder(&worker, &[failed_at(&of_worker, &last, "wren")]);
    world.start_service();
    let item = failures_of(&world, Some("captain-shop"));
    began_with(&item, "heron", EARLY, &last);
    let item = failures_of(&world, Some("worker-login"));
    began_with(&item, "", &first, &last);
    assert!(!item["title"].as_str().unwrap().contains("wren"), "{item}");
}

/// The worker has an item for a hook that failed. The next start of the service
/// then finds an earlier failure, whose error ends with `heron`.
#[track_caller]
fn an_earlier_failure_comes(world: &World, worker: &Agent) -> Value {
    let first = failures_of(world, Some("worker-login"));
    assert!(
        first["title"].as_str().unwrap().contains("swim-1"),
        "{first}"
    );
    let line = log_lines(world, "event swim-1").remove(0);
    world.service.stop();
    leave_in_the_scratch_folder(worker, &[failed_at(&line, EARLY, "heron")]);
    world.start_service();
    let item = wait_for("earlier failure", || {
        let item = failures_of(world, Some("worker-login"));
        (item["since"] != first["since"]).then_some(item)
    });
    began_with(&item, "heron", EARLY, first["last"].as_str().unwrap());
    assert_eq!(item["id"], first["id"], "{item}");
    item
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn an_earlier_failure_becomes_the_first_one() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let _ = worker.run_with_stdin(&["event", "swim-1"], "{}").ok();
    let item = an_earlier_failure_comes(&world, &worker);

    // The program also kept the new title and times for its next start.
    world.service.stop();
    world.start_service();
    let kept = failures_of(&world, Some("worker-login"));
    for field in ["id", "title", "since", "last"] {
        assert_eq!(kept[field], item[field], "{kept}");
    }

    // A later failure changes only the last time.
    let _ = worker.run_with_stdin(&["event", "swim-2"], "{}").ok();
    never_within(ONE_SECOND, "another first failure", || {
        let now = failures_of(&world, Some("worker-login"));
        let same = |field: &&str| now[*field] == item[*field];
        (!["id", "title", "since"].iter().all(same)).then_some(now)
    });
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the desktop notification"]
fn an_earlier_failure_shows_no_notification() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let _ = worker.run_with_stdin(&["event", "swim-1"], "{}").ok();
    let shown = one_notification(&desktop, &["worker-login"]);
    desktop.close(shown.id);
    let _ = an_earlier_failure_comes(&world, &worker);
    never_within(ONE_SECOND, "notification", || desktop.shown().pop());
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the dashboard"]
fn an_earlier_failure_shows_in_full() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let _ = worker.run_with_stdin(&["event", "swim-1"], "{}").ok();
    let item = an_earlier_failure_comes(&world, &worker);
    let id = item["id"].as_str().unwrap();
    let inbox = dashboard::open(&world, &[id, "--tab", "stuck"]);
    inbox.shows("Failures: 2");
    inbox.wait_until("the first error below its time", |screen| {
        let below = screen.split_once(&EARLY[..10]);
        below.is_some_and(|(_, below)| below.contains("heron"))
    });
    dashboard::end(&inbox);
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_cut_log_makes_one_failure() {
    let world = World::new();
    world.install_cage(&[]);
    let shop = world.project("shop");
    world.configure("[agents]\ndefault = \"caged\"\n");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let file = fail_behind_a_sandbox(&world, &worker);
    // The limit cuts the only line, so the item has only this cause. Its time is the
    // one of the item, and not the one of the line.
    let line = fs::read_to_string(&file).unwrap();
    let failed = time_of(&line);
    let line = line.replacen(&failed, EARLY, 1);
    let text = format!("{}{}\n", line.trim_end(), "r".repeat(70 * 1024));
    fs::write(&file, text).unwrap();
    world.start_service();
    let first = failures_of(&world, Some("worker-login"));
    let title = first["title"].as_str().unwrap();
    assert!(!title.contains("rrr"), "{first}");
    times::is_utc(&first["since"]);
    assert!(first["since"].as_str().unwrap() >= &*failed, "{first}");
    assert_eq!(first["last"], first["since"], "{first}");
    // A time can have no part of a second.
    never_within(ONE_SECOND * 2, "another item", || {
        Some(world.pending()).filter(|items| *items != [first.clone()])
    });

    let _ = worker.run_with_stdin(&["event", "swim"], "{}").ok();
    let again = wait_for("later time", || {
        let item = failures_of(&world, Some("worker-login"));
        (item["last"] != first["last"]).then_some(item)
    });
    for field in ["id", "title", "since"] {
        assert_eq!(again[field], first[field], "{again}");
    }
}

/// The open items, which are all failures of `worker-login`.
#[track_caller]
fn failures_of_the_worker(world: &World) -> Vec<Value> {
    let items = world.pending();
    for item in &items {
        assert_eq!(item["soldier"], "worker-login", "{item}");
        let title = item["title"].as_str().unwrap();
        assert!(title.starts_with("failure: "), "{item}");
        assert!(!title.contains(char::is_control), "{item}");
    }
    items
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_failure_behind_a_sandbox_becomes_an_item() {
    let world = World::new();
    let _ = failures_behind_a_sandbox_become_an_item(&world);
}

#[track_caller]
fn failures_behind_a_sandbox_become_an_item(world: &World) -> (Agent, PathBuf, String, Value) {
    world.install_cage(&[]);
    let shop = world.project("shop");
    world.configure("[agents]\ndefault = \"caged\"\n");
    let worker = world.open("worker-login", "worker", &shop.dir);
    assert_eq!(world.cage_starts().len(), 1);
    let file = fail_behind_a_sandbox(world, &worker);
    let line = fs::read_to_string(&file).unwrap();
    assert_eq!(line.lines().count(), 1, "{line}");
    assert!(line.contains("event turn_ended"), "{line}");

    // Another line of the soldier counts too, and stays a safe text.
    let forged = line.replace("turn_ended", "turn_ended \u{1b}[2Jnew");
    fs::write(&file, format!("{line}{forged}")).unwrap();
    world.start_service();
    let item = wait_for("item", || failures_of_the_worker(world).pop());
    assert!(!file.exists());
    (worker, file, line, item)
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
#[ignore = "A failure that nobody sees reaches the dashboard: needs the dashboard"]
fn a_failure_behind_a_sandbox_is_seen() {
    let world = World::new();
    let (worker, file, line, item) = failures_behind_a_sandbox_become_an_item(&world);
    end_the_item(&world, &item, &["worker-login", "Failures: 2"]);

    // A wait in the settings of an agent with a wrong code comes this way too.
    world.service.stop();
    let _ = worker.run(&WRONG_WAIT).ends_with(2);
    let wrong = fs::read_to_string(&file).unwrap();
    assert_eq!(wrong.lines().count(), 1, "{wrong}");
    assert!(wrong.contains(&WRONG_WAIT.join(" ")), "{wrong}");
    world.start_service();
    let item = wait_for("item", || failures_of_the_worker(&world).pop());
    end_the_item(&world, &item, &["worker-login"]);

    // More than 64 KiB: the item also says that later failures are missing. A line
    // that the limit cuts is one of them, also when it is the only one.
    let mut wholes = Vec::new();
    let too_many = line.repeat(70 * 1024 / line.len() + 1);
    let too_long = format!("{}{}\n", line.trim_end(), "r".repeat(70 * 1024));
    for text in [line.repeat(2), too_many, too_long] {
        let _ = fail_behind_a_sandbox(&world, &worker);
        fs::write(&file, text).unwrap();
        world.start_service();
        let item = wait_for("item", || failures_of_the_worker(&world).pop());
        never_within(A_MOMENT, "second item", || {
            Some(failures_of_the_worker(&world)).filter(|items| items.len() != 1)
        });
        let shown = whole_item(&world, &item);
        // The first case has two failures, and the last one only the cut line.
        match wholes.len() {
            0 => assert!(shown.1.contains("Failures: 2"), "{}", shown.1),
            2 => assert!(shown.1.contains("Failures: 1"), "{}", shown.1),
            _ => {}
        }
        wholes.push(shown.0);
        let mut last = vec!["worker-login"];
        if wholes.len() == 3 {
            // A later failure joins the item of the cut line.
            let _ = worker.run_with_stdin(&["event", "swim"], "{}").ok();
            last.push("Failures: 2");
        }
        end_the_item(&world, &item, &last);
    }
    let [complete, too_many, too_long] = &wholes[..] else {
        unreachable!()
    };
    for cut in [too_many, too_long] {
        let says_more = cut.iter().any(|line| !complete.contains(line));
        assert!(says_more, "{cut:#?} after {complete:#?}");
    }
    assert!(
        !too_long.iter().any(|line| line.contains("rrr")),
        "{too_long:#?}"
    );

    // A link and a pipe are no plain file.
    let other = world.path("~/notes");
    fs::write(&other, &line).unwrap();
    for link in [true, false] {
        world.service.stop();
        if link {
            std::os::unix::fs::symlink(&other, &file).unwrap();
        } else {
            let mode = rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR;
            let kind = rustix::fs::FileType::Fifo;
            rustix::fs::mknodat(rustix::fs::CWD, &file, kind, mode, 0).unwrap();
        }
        world.start_service();
        never_within(ONE_SECOND, "item", || failures_of_the_worker(&world).pop());
        assert_eq!(fs::read_to_string(&other).unwrap(), line);
        let _ = fs::remove_file(&file);
    }
}

/// The terminal names the soldier that a command waits for, and the reason.
#[track_caller]
pub fn names_its_wait(terminal: &Pty, soldier: &str, reason: &str) {
    let _ = terminal.wait_until(&format!("`{reason}` of {soldier}"), |screen| {
        screen.contains(soldier) && screen.to_lowercase().contains(reason)
    });
}

// VERIFIES program:wait-says-what-it-waits-for
#[test]
#[ignore = "A command that waits says why: needs `agents-army adopt`"]
fn an_adoption_says_what_it_waits_for() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").tells_that_it_rests());
    let by_hand = |name: &str| {
        let project = world.project(name);
        let tab = world.in_lark(&project.dir, &["robin"]);
        let agent = world.agent_on(tab.main());
        agent.wait_until_idle();
        agent.start_turn("The word is heron.");
        agent.end_turn();
        let soldier = world.unknown_soldier(&project.dir);
        world.wait_for_soldier(&soldier, "state", "idle");
        (agent, soldier)
    };
    let adopts = |soldier: &str, reason: &str| {
        let terminal = world.in_terminal(&["agents-army", "adopt", soldier, "captain"]);
        names_its_wait(&terminal, soldier, reason);
        assert_eq!(terminal.end(), None, "{}", terminal.screen());
        terminal
    };
    let [working, asking, silent] = ["shop", "blog", "wiki"].map(by_hand);

    let (agent, soldier) = working;
    agent.start_turn("One more thing.");
    world.wait_for_soldier(&soldier, "state", "working");
    let terminal = adopts(&soldier, "turn");
    agent.end_turn();
    assert_eq!(terminal.wait_for_the_end(), 0);

    let (agent, soldier) = asking;
    agent.start_turn("One more thing.");
    agent.wait_for_the_user(Wait::Permission);
    world.wait_for_soldier(&soldier, "state", "stuck");
    let terminal = adopts(&soldier, "prompt");
    let _ = service::event(&agent, "turn_ended", &agent.conversation());
    assert_eq!(terminal.wait_for_the_end(), 0);

    // The program asks this agent for its state and gets no answer.
    let (_, soldier) = silent;
    world.write("~/.robin/states.json", "");
    world.service.stop();
    world.start_service();
    world.wait_for_soldier(&soldier, "state", "unknown");
    let terminal = adopts(&soldier, "state");
    assert_eq!(terminal.wait_for_the_end(), 0);
}

// VERIFIES program:wait-says-what-it-waits-for
#[test]
#[ignore = "A command that waits says why: needs `agents-army retire`"]
fn wait_says_what_it_waits_for() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let waits = |words: &[&str]| -> Pty {
        worker.start_turn("Look for the cause.");
        world.wait_for_soldier("worker-login", "state", "working");
        let terminal = world.in_terminal(words);
        names_its_wait(&terminal, "worker-login", "turn");
        assert_eq!(terminal.end(), None, "{}", terminal.screen());
        assert!(worker.runs());
        terminal
    };
    let words = ["agents-army", "retire", "worker-login", "--now"];
    let terminal = waits(&words);
    worker.end_turn();
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert!(!worker.runs());

    // Another command, and its output goes to a pipe.
    let worker = world.open_under(&captain, "worker-cart", "worker", &shop.dir);
    worker.start_turn("Look for the cause.");
    world.wait_for_soldier("worker-cart", "state", "working");
    let line = "set -o pipefail; agents-army restart worker-cart 2>&1 | cat";
    let terminal = world.in_terminal(&["bash", "-c", line]);
    names_its_wait(&terminal, "worker-cart", "turn");
    assert_eq!(terminal.end(), None, "{}", terminal.screen());
    assert!(worker.runs());
    worker.end_turn();
    assert_eq!(terminal.wait_for_the_end(), 0);
}

/// How often a network was tried, by the counters of the kernel in the text of
/// `/proc/net/snmp` and `/proc/net/snmp6`.
fn tries(text: &str) -> u64 {
    let names = ["ActiveOpens", "OutDatagrams", "OutRequests", "OutNoRoutes"];
    let lines: Vec<Vec<&str>> = text
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    let mut sum = 0;
    for pair in lines.windows(2) {
        // In the first file, a line of names stands above a line of numbers.
        if pair[0].first() == pair[1].first() && pair[0].len() == pair[1].len() {
            let both = pair[0].iter().zip(&pair[1]);
            sum += both
                .filter(|(name, _)| names.contains(name))
                .filter_map(|(_, number)| number.parse::<u64>().ok())
                .sum::<u64>();
        }
    }
    for line in &lines {
        if let [name, number] = line[..]
            && name.contains('6')
            && names.iter().any(|end| name.ends_with(end))
        {
            sum += number.parse::<u64>().unwrap_or(0);
        }
    }
    sum
}

// VERIFIES program:no-data-leaves-the-host
#[test]
#[ignore = "The program sends no data away: needs `agents-army script`"]
fn no_data_leaves_the_host() {
    let world = World::without_service();
    world.install_cage(&[]);
    world.install_command_that_ends("paint", 0);
    let bin = |name: &str| world.path("~/../bin").join(name).display().to_string();
    world.write(
        "~/.config/systemd/user/agents-army.service",
        &format!(
            "[Service]\nExecStart={} --no-network -- {} service run\nRestart=always\n",
            bin("cage"),
            bin("agents-army")
        ),
    );
    world.start_service();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = captain.ask("Which way?");
    captain.send_script("paint-it", &["paint"]);

    let service = world.service.pid().unwrap();
    let network = |process: &str| fs::read_link(format!("/proc/{process}/ns/net")).unwrap();
    assert_ne!(network(&service.to_string()), network("self"));
    // Each command of the user runs on a host without a network too, and shows
    // the counters of this host at its end.
    let offline = |command: &str| {
        let line =
            format!("{command}; cat /proc/net/snmp /proc/net/snmp6 > ~/counters; echo rea''dy");
        world.in_terminal(&["cage", "--no-network", "--", "bash", "-c", &line])
    };
    let none_tried = || assert_eq!(tries(&world.read("~/counters")), 0);
    let inbox = offline("agents-army inbox");
    let _ = inbox.shows("Which way?");
    inbox.keys("a1\r");
    let _ = captain.wait_for_message("the first way");
    inbox.keys("q");
    let _ = inbox.shows("ready");
    none_tried();
    let run = offline("agents-army run --yes");
    let _ = run.shows("ready");
    none_tried();
    assert_eq!(world.command_starts("paint").len(), 1);

    let counters = ["snmp", "snmp6"]
        .map(|file| fs::read_to_string(format!("/proc/{service}/net/{file}")).unwrap_or_default());
    assert!(counters[0].contains("ActiveOpens"));
    assert_eq!(world.service.pid(), Some(service));
    assert_eq!(tries(&counters.concat()), 0, "{}", counters.concat());
}

/// The file with the number of the form of the state.
pub const FORM: &str = "~/.local/state/agents-army/form";

/// The service of a newer version left its state here: the number of its form
/// goes up. Gives the number of this program, and the higher one.
#[track_caller]
pub fn raise_the_form(world: &World) -> [String; 2] {
    let own: u64 = world.read(FORM).trim().parse().unwrap();
    let newer = own + 40;
    world.write(FORM, &format!("{newer}\n"));
    [own.to_string(), newer.to_string()]
}

/// A command ends with both numbers and with the next step.
#[track_caller]
fn names_the_newer_version(output: Output, forms: &[String; 2]) {
    let output = output.refused();
    let words: Vec<&str> = output
        .stderr
        .split(|one: char| !one.is_alphanumeric())
        .collect();
    for form in forms {
        assert!(words.contains(&form.as_str()), "no {form} in {output}");
    }
    for word in ["install", "newer"] {
        assert!(output.stderr.contains(word), "no `{word}` in {output}");
    }
}

/// The state without its log.
#[track_caller]
fn state_of(world: &World) -> Snapshot {
    let mut files = world.snapshot("~/.local/state/agents-army");
    let log = world.state_dir().join("log");
    files.retain(|path, _| !path.starts_with(&log) && *path != world.state_dir());
    files
}

// VERIFIES program:newer-state-is-refused
#[test]
#[ignore = "A state of a newer version stays as it is: needs the number of the form of the state and `agents-army service restart`"]
fn newer_state_is_refused() {
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    for name in ["captain-shop", "worker-shop"] {
        world.wait_for_soldier(name, "state", "idle");
    }

    // A restart into the older version ends no service of the newer one.
    let own = world.read(FORM);
    let service = world.service.pid();
    let forms = raise_the_form(&world);
    for more in [&[][..], &["--now"]] {
        let words = [&["service", "restart"][..], more].concat();
        names_the_newer_version(world.user(&words), &forms);
        assert_eq!(world.service.pid(), service);
    }
    assert_eq!(world.soldiers().len(), 2);

    // The older version runs, and it changes nothing but its log.
    world.service.stop();
    let before = state_of(&world);
    world.start_service();
    let start = Instant::now();
    for words in [
        &["list"][..],
        &["pending"],
        &["open", "general"],
        &["message", "worker-shop", "info: it works"],
    ] {
        names_the_newer_version(world.user(words), &forms);
    }
    names_the_newer_version(captain.run(&["whoami"]), &forms);
    // It answers at once, and does not wait for a service.
    assert!(start.elapsed() < Duration::from_secs(8), "{start:?}");
    let event = worker.run(&["event", "turn_ended"]).ok();
    assert!(!event.stderr.is_empty(), "{event}");
    assert!(event.stdout.is_empty(), "{event}");
    let wait = worker.start(&["message", "wait"], "");
    never_within(ONE_SECOND, "end of the wait", || wait.ended().then_some(()));
    assert_eq!(state_of(&world), before);
    assert!(captain.runs() && worker.runs());

    // The newer version takes the state up again, and counts the event.
    world.service.stop();
    world.write(FORM, &own);
    world.start_service();
    assert_eq!(world.soldiers().len(), 2);
    let item = world.wait_for_item("stuck", Some("worker-shop"));
    assert!(
        item["title"].as_str().unwrap().starts_with("failure: "),
        "{item}"
    );
    assert!(!wait.ended());

    // The same holds after a restart of the host.
    let fixed = |world: &World| {
        let mut soldiers = world.soldiers();
        for soldier in &mut soldiers {
            let fields = soldier.as_object_mut().unwrap();
            fields.retain(|name, _| {
                ["name", "rank", "superior", "agent", "dir", "conversation"].contains(&&**name)
            });
        }
        soldiers
    };
    let known = fixed(&world);
    let forms = raise_the_form(&world);
    world.restart_the_host();
    names_the_newer_version(world.user(&["list"]), &forms);
    world.service.stop();
    world.write(FORM, &own);
    world.start_service();
    assert_eq!(fixed(&world), known);

    // A state with no number is an older one, and needs no step of the user.
    world.service.stop();
    fs::remove_file(world.path(FORM)).unwrap();
    world.start_service();
    assert_eq!(fixed(&world), known);
}
