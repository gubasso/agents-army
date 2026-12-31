//! The rules of `docs/specs/SPEC-doctor.md`.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::Path;

use serde_json::Value;

use crate::agents::NO_ANSWER;
use crate::support::{AgentProfile, Notifications, Output, World, wait_for};

/// The categories in the order of the contract.
const CATEGORIES: [&str; 6] = [
    "service", "config", "agents", "sandbox", "places", "scripts",
];
const MISTAKE: &str = "[run]\nheron = 7\n";
/// Without these lines, no missing terminal and no missing desktop is a problem.
const PLACES: &str = "[places]\nterminal = \"lark\"\ndesktop = \"roost\"\n";
/// With these lines, a problem of the agent `claude` is a failure.
const CLAUDE: &str = "[agents]\ndefault = \"claude\"\n";

/// The ways to say that a program is not there.
const MISSING: [&str; 3] = ["missing", "not installed", "not found"];

/// A host where nothing is wrong, and where the service runs.
#[track_caller]
fn healthy_host() -> (World, Notifications) {
    let world = World::without_service();
    let notifications = world.notifications();
    let _ = world.install_python_scripts();
    world.configure(&format!("{PLACES}{CLAUDE}"));
    world.start_service();
    (world, notifications)
}

/// The checks of every category, with the fields of the contract.
#[track_caller]
fn checks(world: &World) -> Vec<Value> {
    let result = world.user(&["doctor", "--json"]).json();
    assert_eq!(result["schema_version"], 1);
    let checks = result["checks"].as_array().unwrap().clone();
    for check in &checks {
        assert!(CATEGORIES.contains(&check["category"].as_str().unwrap()));
        assert!(!check["check"].as_str().unwrap().is_empty(), "{check}");
        assert!(!check["text"].as_str().unwrap().is_empty(), "{check}");
        let next = check["next"].as_str();
        assert!(next.is_some() || check["next"].is_null(), "{check}");
        match check["result"].as_str().unwrap() {
            "ok" | "note" | "skipped" => {}
            "failed" => assert!(next.is_some_and(|next| !next.is_empty()), "{check}"),
            other => panic!("the result `{other}` in {check}"),
        }
    }
    checks
}

/// The name and the result of each check of a category.
fn results(checks: &[Value], category: &str) -> Vec<(String, String)> {
    let word = |check: &Value, field: &str| check[field].as_str().unwrap().to_owned();
    checks
        .iter()
        .filter(|check| check["category"] == category)
        .map(|check| (word(check, "check"), word(check, "result")))
        .collect()
}

/// The checks of a category with this result.
fn with_result<'a>(checks: &'a [Value], category: &str, result: &str) -> Vec<&'a Value> {
    checks
        .iter()
        .filter(|check| check["category"] == category && check["result"] == result)
        .collect()
}

/// The one failed check of a category whose text holds each word.
#[track_caller]
fn failure<'a>(checks: &'a [Value], category: &str, words: &[&str]) -> &'a Value {
    let failed = with_result(checks, category, "failed");
    let found = failed.iter().find(|check| {
        let text = check["text"].as_str().unwrap();
        words.iter().all(|word| text.contains(word))
    });
    found.unwrap_or_else(|| panic!("no failure of {category} with {words:?} in {checks:#?}"))
}

/// The output for a person shows a problem and its next step.
#[track_caller]
fn shows(output: &Output, check: &Value) {
    for field in ["text", "next"] {
        let text = check[field].as_str().unwrap();
        assert!(output.stdout.contains(text), "no `{text}` in {output}");
    }
}

/// The profile of `claude` needs 1.4.0. A pre-release is older than its release,
/// and each other word after the numbers of a version does not count.
#[track_caller]
fn version_of_an_agent_fits(world: &World) {
    let file = "~/.config/agents-army/agents/claude.toml";
    let profile = world.read(file);
    let mut table: toml::Table = profile.parse().unwrap();
    let version = table["version"].as_table_mut().unwrap();
    version.insert("lowest".into(), "1.4.0".into());
    world.write(file, &table.to_string());
    let with = |command: &str| {
        let words = ["sh", "-c", command, "{dir}", "{socket_dir}", "{scratch}"];
        world.enable_agent("claude", &words, "claude");
        checks(world)
    };
    // The first number with a dot counts, else the first number.
    for fits in [
        "1.4.0",
        "1.4.0 stable",
        "1.4.1-rc1",
        "1.10.0",
        "1 of 1.4.0",
        "2 or 1",
    ] {
        let checks = with(&format!("echo claude {fits}"));
        let failed = with_result(&checks, "agents", "failed");
        assert!(failed.is_empty(), "{fits}: {failed:?}");
    }
    for old in ["1.3.9", "1.4.0-rc1", "1.3.9-rc1", "9 of 1.3.9", "1 or 2"] {
        let checks = with(&format!("echo claude {old}"));
        let check = failure(&checks, "agents", &["claude"]);
        let next = check["next"].as_str().unwrap();
        assert!(next.contains("1.4.0"), "{old}: {check}");
    }
    for wrong in [
        "echo The clock is wrong.; exit 3",
        "echo The clock is wrong.",
    ] {
        let _ = failure(&with(wrong), "agents", &["The clock is wrong."]);
    }

    // The command has no terminal on stdin, also when the user has one.
    let _ = with("if [ -t 0 ]; then echo yes; else echo no; fi >> ~/has-a-terminal; echo 1.4.0");
    let seen = "~/has-a-terminal";
    world.write(seen, "");
    let doctor = world.in_terminal(&["agents-army", "doctor", "agents"]);
    let _ = doctor.wait_for_the_end();
    let seen = world.read(seen);
    assert!(!seen.is_empty(), "no version in {}", doctor.screen());
    assert!(seen.lines().all(|line| line == "no"), "{seen}");

    // Outside a soldier, the three folders of the command are one new empty
    // folder, where the command runs.
    let _ = with("echo \"$(pwd)|$0|$1|$2|$(ls -A)\" >> ~/folders; echo 1.4.0");
    let seen = world.read("~/folders");
    assert!(!seen.is_empty());
    for line in seen.lines() {
        let parts: Vec<&str> = line.split('|').collect();
        assert!(parts[1..4].iter().all(|part| *part == parts[0]), "{seen}");
        assert_eq!(parts[4], "", "{seen}");
    }
    world.write(file, &profile);
    world.enable_agent("claude", &["claude"], "claude");
}

/// An agent is in use when a soldier has it or a key names it. A problem of any
/// other agent is a note with the same next step.
#[track_caller]
fn an_agent_in_use_needs_its_settings() {
    let (world, _notifications) = healthy_host();
    let shop = world.project("shop");
    let result = |result: &str, word: &str| {
        let checks = checks(&world);
        let mut found = with_result(&checks, "agents", result).into_iter();
        let found = found.any(|check| {
            let next = check["next"].as_str().unwrap_or_default();
            check["text"].as_str().unwrap().contains("claude") && next.contains(word)
        });
        assert!(found, "no `{result}` with `{word}` in {checks:#?}");
        if result == "note" {
            let failed = with_result(&checks, "agents", "failed");
            assert!(failed.is_empty(), "{failed:#?}");
        }
    };
    let of_the_project = |lines: &str| {
        let dir = shop.dir.display();
        format!("{PLACES}[projects.\"{dir}\"]\n{lines}\n")
    };
    let file = "~/.claude/hooks.json";
    let whole = world.read(file);
    let mut events: Value = serde_json::from_str(&whole).unwrap();
    let one = events.as_object().unwrap().keys().next().unwrap().clone();
    let _ = events.as_object_mut().unwrap().remove(&one);
    let next = "agents-army agent settings";

    // One call is missing, no call is there, and then the whole file is missing.
    for text in [events.to_string(), "{}".to_owned()] {
        world.write(file, &text);
        result("failed", next);
    }
    fs::remove_file(world.path(file)).unwrap();
    result("failed", next);
    world.configure(PLACES);
    result("note", next);
    let _ = world.user(&["doctor", "agents"]).ok();
    for named in [
        format!("{PLACES}[ranks.aide]\nagent = \"claude\"\n"),
        of_the_project("agent = \"claude\""),
        of_the_project("ranks.worker.agent = \"claude\""),
    ] {
        world.configure(&named);
        result("failed", next);
    }

    // No key names the agent, and a soldier has it.
    world.configure(PLACES);
    world.write(file, &whole);
    let one = world.open("one", "captain", &shop.dir);
    world.uninstall("claude");
    result("failed", "");
    one.end();
    result("failed", "");
    let _ = world.user(&["prune"]).ok();
    result("note", "");
}

/// A new login shell finds the program of the service. A look that takes too
/// long tells nothing.
#[track_caller]
fn a_login_shell_finds_the_program() {
    let (world, _notifications) = healthy_host();
    let files = ["~/.bash_profile", "~/.profile", "~/.zprofile"];
    let whole = world.read(files[0]);
    let login = |line: &str| {
        for file in files {
            world.write(file, &format!("{whole}{line}\n"));
        }
    };
    let failures = || {
        let checks = checks(&world);
        let failed = with_result(&checks, "service", "failed").into_iter();
        failed.cloned().collect::<Vec<Value>>()
    };
    let own = world.path("~").with_file_name("bin").join("agents-army");
    let real = fs::canonicalize(&own).unwrap();
    let other = world.path("~/other/agents-army");
    fs::create_dir_all(other.parent().unwrap()).unwrap();

    // It finds nothing, then a link to the program, and then another file.
    login("export PATH=/nowhere");
    let missing = failures();
    assert_eq!(missing.len(), 1, "{missing:#?}");
    let text = missing[0]["text"].as_str().unwrap();
    assert!(text.contains("agents-army"), "{text}");
    login("export PATH=\"$HOME/other:$PATH\"");
    symlink(&real, &other).unwrap();
    assert_eq!(failures(), [] as [Value; 0]);
    fs::remove_file(&other).unwrap();
    fs::write(&other, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&other, fs::Permissions::from_mode(0o755)).unwrap();
    let another = failures();
    assert_eq!(another.len(), 1, "{another:#?}");
    let next = another[0]["next"].as_str().unwrap();
    let names = |path: &Path| next.contains(path.to_str().unwrap());
    assert!(names(&other) && (names(&own) || names(&real)), "{next}");

    // The login shell and the version of the agent give no answer.
    login("exec tail -f /dev/null");
    let silent = ["sh", "-c", "exec tail -f /dev/null"];
    world.enable_agent("claude", &silent, "claude");
    let checks = checks(&world);
    for (category, word) in [("service", "agents-army"), ("agents", "claude")] {
        let failed = with_result(&checks, category, "failed");
        assert!(failed.is_empty(), "{failed:#?}");
        let notes = with_result(&checks, category, "note");
        let mut texts = notes.iter().filter_map(|check| check["text"].as_str());
        assert!(texts.any(|text| text.contains(word)), "{checks:#?}");
    }
}

/// Whether a note says that `uv` is not there.
fn misses_uv(checks: &[Value]) -> bool {
    let notes = with_result(checks, "scripts", "note");
    notes.iter().any(|check| {
        let text = check["text"].as_str().unwrap();
        text.contains("uv") && MISSING.iter().any(|word| text.contains(word))
    })
}

/// The terminal, the desktop, and the names of the desktops.
#[track_caller]
fn a_place_has_its_result() {
    let (world, _notifications) = healthy_host();
    let places = || {
        let result = world.user(&["doctor", "places", "--json"]).json();
        result["checks"].as_array().unwrap().clone()
    };
    let key = "[places.ranks]\nworker = \"11\"\n";
    world.configure(&format!("{PLACES}{key}"));
    let unknown = places();
    let _ = failure(&unknown, "places", &["11", "places.ranks.worker"]);
    let _ = world.user(&["doctor", "places"]).ends_with(1);

    // The desktop gives no names, so nobody can compare the keys with them.
    let profile = "~/.config/agents-army/desktops/roost.toml";
    let whole = world.read(profile);
    let mut table: toml::Table = whole.parse().unwrap();
    let actions = table["actions"].as_table_mut().unwrap();
    let _ = actions.remove("desktops").unwrap();
    world.write(profile, &table.to_string());
    let nameless = places();
    assert!(with_result(&nameless, "places", "failed").is_empty());
    assert!(!with_result(&nameless, "places", "note").is_empty());
    let _ = world.user(&["doctor", "places"]).ok();
    world.write(profile, &whole);

    world.configure(PLACES);
    world.install_shell_program("roost-now", "echo No desktop answers. >&2\nexit 1\n");
    world.write(profile, &whole.replace("\"roost\"", "\"roost-now\""));
    let _ = failure(&places(), "places", &["roost"]);
    world.write(profile, &whole);
    let working = places();
    assert!(with_result(&working, "places", "failed").is_empty());

    // Nobody named a terminal, and no profile fits.
    let terminal = world.path("~/.config/agents-army/terminals/lark.toml");
    std::fs::remove_file(terminal).unwrap();
    world.configure("[places]\ndesktop = \"roost\"\n");
    let without = places();
    assert!(with_result(&without, "places", "failed").is_empty());
    assert!(!with_result(&without, "places", "note").is_empty());
    let _ = world.user(&["doctor", "places"]).ok();
}

#[track_caller]
fn a_closed_folder_is_a_failure() {
    let (world, _notifications) = healthy_host();
    let folder = world.state_dir().join("scratch");
    std::fs::create_dir_all(&folder).unwrap();
    let mode = |mode: u32| {
        let permissions = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&folder, permissions).unwrap();
    };
    mode(0o500);
    let checks = checks(&world);
    mode(0o700);
    let _ = failure(&checks, "service", &["scratch"]);
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
#[ignore = "Each problem names its next step: needs `agents-army doctor` with no category, `agents-army doctor sandbox`, `agents-army doctor places`, `agents-army doctor scripts`, and `agents-army prune`"]
fn each_problem_has_a_next_step() {
    an_agent_in_use_needs_its_settings();
    a_login_shell_finds_the_program();
    let (world, _notifications) = healthy_host();
    for category in CATEGORIES {
        assert_eq!(with_result(&checks(&world), category, "failed").len(), 0);
    }

    // Each problem names what is wrong and the cause.
    let problem = |category: &str, words: &[&str]| {
        let checks = checks(&world);
        let check = failure(&checks, category, words);
        shows(&world.user(&["doctor"]).failed(), check);
    };
    world.uninstall("claude");
    problem("agents", &["claude"]);
    world.install_agent_program("claude");

    version_of_an_agent_fits(&world);

    world.uninstall("lark");
    problem("places", &["lark"]);

    a_place_has_its_result();
    a_closed_folder_is_a_failure();

    world.install_cage(&[]);
    world.configure(&format!("{PLACES}[agents]\ndefault = \"caged\"\n"));
    world.uninstall("cage");
    problem("agents", &["cage"]);

    world.configure(&format!("{MISTAKE}{PLACES}"));
    problem("config", &["config.toml", "heron"]);
    world.configure(PLACES);

    world.service.stop();
    problem("service", &["service"]);
    world.start_service();

    // No script in Python waits here, so this is only a note.
    world.uninstall("uv");
    let checks = checks(&world);
    let note = with_result(&checks, "scripts", "note");
    let mut nexts = note.iter().filter_map(|check| check["next"].as_str());
    let output = world.user(&["doctor", "scripts"]).ok();
    let named = nexts.any(|next| names_uv(&output, next));
    assert!(named, "no line about `uv` with a next step in {output}");
}

/// Whether one line says that `uv` is missing, for what, and how to get it.
fn names_uv(output: &Output, next: &str) -> bool {
    output.stdout.lines().any(|line| {
        let mut words = ["Python", "uv", next].into_iter();
        words.all(|word| line.contains(word)) && MISSING.iter().any(|word| line.contains(word))
    })
}

/// `git` belongs to the checks of the service, and to no other category.
#[track_caller]
fn a_missing_git_is_a_failure_of_the_service() {
    let (world, _notifications) = healthy_host();
    world.uninstall("git");
    let checks = checks(&world);
    // The text says who needs it.
    let check = failure(&checks, "service", &["git", "project", "history"]);
    shows(&world.user(&["doctor", "service"]).ends_with(1), check);
    for category in CATEGORIES.iter().filter(|one| **one != "service") {
        let _ = world.user(&["doctor", category]).ok();
    }
}

// VERIFIES doctor:category-runs-alone
#[test]
#[ignore = "One category runs alone: needs `agents-army doctor` with no category, `agents-army doctor sandbox`, `agents-army doctor places`, and `agents-army doctor scripts`"]
fn category_runs_alone() {
    a_missing_git_is_a_failure_of_the_service();
    let (world, _notifications) = healthy_host();
    world.configure(&format!("{MISTAKE}{PLACES}"));
    world.service.stop();
    let all = checks(&world);
    let mut order: Vec<&str> = all
        .iter()
        .map(|check| check["category"].as_str().unwrap())
        .collect();
    order.dedup();
    assert_eq!(order, CATEGORIES);

    for category in CATEGORIES.iter().filter(|one| **one != "config") {
        let result = world.user(&["doctor", category, "--json"]).json();
        let own = result["checks"].as_array().unwrap();
        assert!(own.iter().all(|check| check["category"] == *category));
        assert_eq!(results(own, category), results(&all, category));
        let output = world.user(&["doctor", category]);
        for check in &all {
            let text = check["text"].as_str().unwrap();
            let here = check["category"] == *category;
            // Two categories can give the same cause.
            let shared = own
                .iter()
                .any(|own| own["text"].as_str().unwrap().contains(text));
            if here || !shared {
                assert_eq!(output.stdout.contains(text), here, "`{text}` in {output}");
            }
        }
    }

    let service = failure(&all, "service", &["service"]);
    let _ = world
        .user(&["doctor", "config"])
        .ends_with(78)
        .says("config.toml:2")
        .says("heron")
        .never_says(service["text"].as_str().unwrap())
        .never_says("systemctl");
    let _ = world.user(&["doctor", "herons"]).ends_with(2);
}

/// The test of a sandbox runs with no soldier, in folders of its own, and leaves
/// none of them.
#[track_caller]
fn the_test_of_a_sandbox_leaves_nothing() {
    let (world, _notifications) = healthy_host();
    world.install_agent(&AgentProfile::new("robin").with_own_sandbox());
    world.enable_agent_with("robin", &["robin"], "robin", &["--net"]);
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.wait_until_idle();
    let _ = worker.run(&["whoami"]).ok();
    let calls = world.path("~/.robin/sandbox.calls");
    let files = || {
        let runtime = world.runtime_dir().display().to_string();
        let mut files = world.snapshot("~");
        files.extend(world.snapshot(&runtime));
        let log = world.state_dir().join("log");
        files.retain(|path, _| !path.starts_with(&log) && *path != calls);
        files
    };
    // The agent itself makes its folder at its first run.
    let _ = world.user(&["doctor", "agents"]).ok();
    let before = (files(), world.soldiers());
    let earlier = world.sandbox_calls("robin").len();
    assert!(earlier > 0, "no test of the sandbox");
    let _ = world.user(&["doctor", "agents"]).ok();
    let calls = world.sandbox_calls("robin");
    assert!(calls.len() > earlier, "no test of the sandbox");
    assert_eq!((files(), world.soldiers()), before);
    assert_eq!(world.agents().len(), 1);
    assert!(worker.runs());

    for call in calls {
        let [dir, socket] = ["dir", "socket"].map(|one| Path::new(call[one].as_str().unwrap()));
        assert!(dir.starts_with(world.state_dir()), "{call}");
        // No soldier can have a name that starts with a dot.
        let folder = socket.parent().unwrap();
        assert_eq!(
            folder.parent(),
            Some(&*world.runtime_dir().join("soldiers"))
        );
        let name = folder.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with('.'), "{call}");
        assert!(!dir.exists() && !folder.exists(), "{call}");
    }
}

// VERIFIES doctor:doctor-changes-nothing
#[test]
#[ignore = "A check changes nothing: needs `agents-army doctor` with no category, `agents-army doctor sandbox`, `agents-army doctor places`, `agents-army doctor scripts`, and the field `sandbox.args`"]
fn doctor_changes_nothing() {
    the_test_of_a_sandbox_leaves_nothing();
    let (world, _notifications) = healthy_host();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.wait_until_idle();
    // After this command, the agent wrote its whole conversation.
    let _ = worker.run(&["whoami"]).ok();
    // The service can write its log while it runs.
    let files = |world: &World| {
        let mut files = world.snapshot("~");
        files.retain(|path, _| !path.starts_with(world.state_dir().join("log")));
        files
    };
    let check_all = |world: &World| {
        let before = files(world);
        let output = world.user(&["doctor"]);
        for category in CATEGORIES {
            let _ = world.user(&["doctor", category]);
        }
        let _ = world.user(&["doctor", "--json"]);
        assert_eq!(files(world), before);
        output
    };
    let list = world.soldiers();
    let service = world.service.pid();
    let _ = check_all(&world);
    assert_eq!(world.soldiers(), list);
    assert_eq!(world.service.pid(), service);
    assert!(worker.runs());
    assert_eq!(world.agents().len(), 1);

    // It starts no service, not even one that is not enabled.
    world.service.stop();
    let output = check_all(&world);
    assert!(!world.service.is_active());
    assert!(world.service.is_enabled());
    assert!(worker.runs());
    let checks = checks(&world);
    let next = with_result(&checks, "service", "failed")
        .iter()
        .map(|check| check["next"].as_str().unwrap())
        .find(|next| {
            ["systemctl", "agents-army service", "agents-army setup"]
                .iter()
                .any(|command| next.contains(command))
        })
        .expect("a command that starts the service");
    let _ = output.says(next);
    assert!(!world.service.is_active());
}

// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
#[ignore = "The checks run when nothing else does: needs `agents-army doctor` with no category, `agents-army doctor sandbox`, `agents-army doctor places`, and `agents-army doctor scripts`"]
fn doctor_runs_on_a_broken_host() {
    let (world, _notifications) = healthy_host();
    let healthy = checks(&world);
    let same = |broken: &[Value], categories: &[&str]| {
        for category in categories {
            assert_eq!(
                results(broken, category),
                results(&healthy, category),
                "{category}"
            );
        }
    };
    let skipped = |category: &str, cause: &str| {
        let broken = checks(&world);
        let skipped = with_result(&broken, category, "skipped");
        let named = skipped
            .iter()
            .any(|check| check["text"].as_str().unwrap().contains(cause));
        assert!(named, "no skipped check with `{cause}` in {broken:#?}");
        let output = world.user(&["doctor", category]).failed();
        let mut lines = output.stdout.lines();
        let line = lines.any(|line| line.contains("skipped") && line.contains(cause));
        assert!(line, "{output}");
    };

    // The service does not start.
    world.service.stop();
    let broken = checks(&world);
    same(&broken, &["config", "places", "scripts"]);
    skipped("service", "service");
    let output = world.user(&["doctor"]).refused();
    let _ = output.says("run.jobs");
    let agents = with_result(&broken, "agents", "ok");
    let claude = agents
        .iter()
        .any(|check| check["text"].as_str().unwrap().contains("claude"));
    assert!(claude, "{broken:#?}");
    world.start_service();

    // Without the folder of the sockets, nobody can ask the service.
    let output = world
        .command(&["doctor", "--json"])
        .without_env("XDG_RUNTIME_DIR")
        .run()
        .refused();
    let result = output.json();
    let broken = result["checks"].as_array().unwrap();
    assert!(!with_result(broken, "service", "failed").is_empty());
    same(broken, &["config", "places", "scripts"]);

    // No file of the configuration can be read.
    world.configure("[run\n");
    let broken = checks(&world);
    same(&broken, &["service"]);
    let _ = failure(&broken, "config", &["config.toml"]);
    for category in CATEGORIES {
        assert!(!results(&broken, category).is_empty(), "{category}");
    }
    // The agents in use stand in the configuration.
    skipped("agents", "config");
    world.configure(&format!("{PLACES}{CLAUDE}"));

    // Outside tools are missing or fail.
    world.uninstall("lark");
    world.uninstall("uv");
    world.uninstall("claude");
    let broken = checks(&world);
    same(&broken, &["service", "config", "sandbox"]);
    for (category, tool) in [("places", "lark"), ("agents", "claude")] {
        let _ = failure(&broken, category, &[tool]);
    }
    assert!(misses_uv(&broken), "{broken:#?}");
    // The desktop does not need the terminal.
    let desktop = |checks: &[Value]| {
        let mut places = checks.iter().filter(|check| check["category"] == "places");
        places.any(|check| {
            check["result"] == "ok" && check["text"].as_str().unwrap().contains("roost")
        })
    };
    assert!(desktop(&healthy) && desktop(&broken), "{broken:#?}");
    a_left_socket_of_kitty_is_no_failure();
}

/// A crash of the terminal left its socket, and no program listens there.
#[track_caller]
fn a_left_socket_of_kitty_is_no_failure() {
    let mut world = World::new();
    world.start_a_window_system();
    for name in ["kitty", "kitten"] {
        world.install_command_that_ends(name, 1);
    }
    let folder = world.runtime_dir().with_file_name("kitty");
    fs::create_dir_all(&folder).unwrap();
    drop(UnixListener::bind(folder.join("left")).unwrap());
    world.configure("[places]\nterminal = \"kitty\"\n");
    let checks = checks(&world);
    assert!(!results(&checks, "places").is_empty(), "{checks:#?}");
    let failed = with_result(&checks, "places", "failed");
    assert!(failed.is_empty(), "{failed:#?}");
}

/// An agent that stands only in the list is in use, so the test of its sandbox
/// counts.
#[track_caller]
fn a_sandbox_that_closes_the_service_is_a_failure() {
    let (world, _notifications) = healthy_host();
    let of_the_sandbox = |name: &str| {
        let checks = checks(&world);
        let mut failed = with_result(&checks, "agents", "failed").into_iter();
        let check = failed.find(|check| {
            let next = check["next"].as_str().unwrap();
            check["text"].as_str().unwrap().contains(name)
                && next.contains("agents-army skill show agents-army-setup")
        });
        let check = check.unwrap_or_else(|| panic!("no failure of {name} in {checks:#?}"));
        shows(&world.user(&["doctor", "agents"]).ends_with(1), check);
        check.clone()
    };
    world.install_agent_program("codex");
    world.enable_agent("codex", &["codex"], "codex");
    let next = of_the_sandbox("codex")["next"].to_string();
    assert!(next.contains("sandbox_mode"), "{next}");
    world.disable_agent("codex");

    world.install_agent(&AgentProfile::new("robin").with_own_sandbox());
    let _ = of_the_sandbox("robin");
    world.enable_agent_with("robin", &["robin"], "robin", &["--net"]);
    let _ = world.user(&["doctor", "agents"]).ok();

    // The test needs the service.
    world.service.stop();
    let without = checks(&world);
    let skipped = with_result(&without, "agents", "skipped");
    let of_robin = |check: &&Value| check["text"].as_str().unwrap().contains("robin");
    assert!(skipped.iter().any(of_robin), "{without:#?}");
    world.start_service();

    // A command that ended with no answer is a failure too, with another text.
    let text = "for word; do if [ \"$word\" = sandbox ]; then \
        echo 'wrap: unknown word' >&2; exit 43; fi; done\nexec robin \"$@\"\n";
    world.install_shell_program("wrap", text);
    world.enable_agent_with("robin", &["wrap"], "robin", &["--net"]);
    let words = [NO_ANSWER, "43", "wrap: unknown word"];
    let _ = failure(&checks(&world), "agents", &words);
    let _ = world.user(&["doctor", "agents"]).ends_with(1);
}

/// The service looks at a login shell for the check, so it took the request when the
/// first login shell waits.
// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
fn a_check_goes_on_when_the_service_ends() {
    let (world, _notifications) = healthy_host();
    let of_the_service = ["doctor", "service", "--json"];
    let _ = world.user(&of_the_service).ok();
    world.write("~/hold", "");
    let wait = "if mkdir ~/held 2> /dev/null; then\n\
                while [ -e ~/hold ]; do sleep 0.05; done; fi\n";
    for file in ["~/.bash_profile", "~/.profile", "~/.zprofile"] {
        let whole = fs::read_to_string(world.path(file)).unwrap_or_default();
        world.write(file, &format!("{whole}{wait}"));
    }
    let doctor = world.command(&of_the_service).start();
    wait_for("login shell of the service", || {
        world.path("~/held").exists().then_some(())
    });
    world.service.crash();
    fs::remove_file(world.path("~/hold")).unwrap();

    // Before the crash, no check failed.
    let output = doctor.wait().refused();
    let result = output.json();
    let checks = result["checks"].as_array().unwrap();
    let failed = with_result(checks, "service", "failed");
    let names_the_service = failed.iter().any(|check| {
        let text = check["text"].as_str().unwrap();
        text.contains("service") && !text.contains("notification")
    });
    assert!(names_the_service, "{checks:#?}");
    for result in ["skipped", "ok"] {
        let some = !with_result(checks, "service", result).is_empty();
        assert!(some, "nothing is `{result}` in {checks:#?}");
    }
}

// VERIFIES doctor:failure-shows-in-the-exit-code
#[test]
#[ignore = "The exit code tells whether all is well: needs `agents-army doctor` with no category, `agents-army doctor sandbox`, `agents-army doctor places`, `agents-army doctor scripts`, and the field `sandbox.args`"]
fn failure_shows_in_the_exit_code() {
    a_sandbox_that_closes_the_service_is_a_failure();
    let (world, _notifications) = healthy_host();
    // The check of the needs runs only inside a sandbox, and the first script in
    // Python makes the script environment.
    let healthy = checks(&world);
    assert!(!with_result(&healthy, "sandbox", "skipped").is_empty());
    assert!(!with_result(&healthy, "scripts", "note").is_empty());
    // Nothing uses `pi`, so its line is only a note.
    let _ = world.user(&["doctor"]).ok();
    let _ = world.user(&["doctor", "--json"]).ok();
    for category in CATEGORIES {
        let _ = world.user(&["doctor", category]).ok();
    }
    let of_pi = || {
        let checks = checks(&world);
        let agents = checks.iter().filter(|check| check["category"] == "agents");
        let mut results: Vec<String> = agents
            .filter(|check| {
                let text = check["text"].as_str().unwrap();
                text.split(|one: char| !one.is_alphanumeric())
                    .any(|word| word == "pi")
            })
            .map(|check| check["result"].as_str().unwrap().to_owned())
            .collect();
        results.dedup();
        results
    };
    assert_eq!(of_pi(), ["note"]);
    world.configure(&format!("{PLACES}[ranks.aide]\nagent = \"pi\"\n"));
    assert!(of_pi().contains(&"failed".to_owned()));
    let _ = world.user(&["doctor", "agents"]).ends_with(1);
    let _ = world.user(&["doctor"]).ends_with(1);
    let _ = world.user(&["doctor", "places"]).ok();

    // Only the configuration has a problem, then the service too.
    world.configure(&format!("{MISTAKE}{PLACES}"));
    for more in [&[][..], &["--json"], &["config"], &["config", "--json"]] {
        let words = [&["doctor"][..], more].concat();
        let _ = world.user(&words).ends_with(78);
    }
    let _ = world.user(&["doctor", "service"]).ok();
    world.service.stop();
    let _ = world.user(&["doctor"]).ends_with(1);
    let _ = world.user(&["doctor", "--json"]).ends_with(1);
    let _ = world.user(&["doctor", "service"]).ends_with(1);
    let _ = world.user(&["doctor", "config"]).ends_with(78);
    world.configure(PLACES);
    let _ = world.user(&["doctor", "config"]).ok();
    let _ = world.user(&["doctor"]).ends_with(1);
    world.start_service();
    let _ = world.user(&["doctor"]).ok();

    // A desktop with no notifications is a problem only for a user who wants them.
    let silent = World::new();
    assert!(!with_result(&checks(&silent), "service", "failed").is_empty());
    let _ = silent.user(&["doctor", "service"]).ends_with(1);
    silent.configure("[inbox]\nnotify = false\n");
    assert!(!with_result(&checks(&silent), "service", "note").is_empty());
    let _ = silent.user(&["doctor", "service"]).ok();
}
