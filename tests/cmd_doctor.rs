//! The commands `doctor config`, `doctor agents`, and `doctor service` of the real
//! binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;
use support::{AgentProfile, WIDE, World};

/// An entry of an agent, which a field can follow.
const ENTRY: &str = "[[agents.list]]\nid = \"claude\"\ncommand = [\"claude\"]\n";

const CONFIG: &str = "~/.config/agents-army/config.toml";
/// A key names the agent, so its problems are failures.
const CLAUDE: &str = "[agents]\ndefault = \"claude\"\n";
const NOTHING_NEW: &str = "Nothing new uses these values until the mistake is gone.";

/// A token whose parts stand apart, so that this file holds none.
fn token() -> String {
    ["ghp", "_", "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo"].concat()
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_mistake_about_a_desktop_is_named() {
    let world = World::new();
    world.configure("[places]\ndesktop = \"missing\"\n");
    let shown = world.user(&["doctor", "config"]).ends_with(78);
    let _ = shown.says("places.desktop").says("missing");
    world.configure("");
    let file = "~/.config/agents-army/desktops/swift.toml";
    world.write(file, "[actions]\nplace = 7\n");
    let shown = world.user(&["doctor", "config"]).ends_with(78);
    let _ = shown.says("swift.toml:2");
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_missing_profile_stops_what_needs_it() {
    // The check does the same with and without the service.
    for world in [World::new(), World::without_service()] {
        for (text, stops) in [
            ("[agents]\ndefault = \"robin\"\n", "agents.default"),
            ("[ranks.worker]\nagent = \"robin\"\n", "ranks.worker.agent"),
            ("[places]\nterminal = \"robin\"\n", "places.terminal"),
            ("[places]\ndesktop = \"robin\"\n", "places.desktop"),
        ] {
            world.configure(text);
            let json = world.user(&["doctor", "config", "--json"]);
            let json = json.ends_with(78).json();
            let problems = json["problems"].as_array().unwrap();
            assert_eq!(problems.len(), 1, "{text}");
            assert_eq!(problems[0]["line"], 2, "{text}");
            assert_eq!(problems[0]["stops"], stops, "{text}");

            let shown = world.user(&["doctor", "config"]).ends_with(78);
            let _ = shown.never_says(NOTHING_NEW);
        }
    }
}

// VERIFIES config:secret-is-no-value
#[test]
fn a_secret_shows_as_set_and_its_mistake_names_the_line() {
    // The check does the same with and without the service.
    for world in [World::new(), World::without_service()] {
        let token = token();
        let second = "\n[[agents.list]]\nid = \"two\"\ncommand = [\"claude\"]\n";
        world.configure(&format!("{ENTRY}{second}args = [\"--key={token}\"]\n"));
        let file = world.path(CONFIG).display().to_string();
        // The setting has the line of its first entry, and the mistake the one of the field.
        let place = format!("{file}:1");

        let shown = world.user(&["doctor", "config"]);
        let shown = shown.ends_with(78).never_says(&token);
        let value = format!("user\t{place}\tagents.list=<set>");
        assert!(shown.stdout.lines().any(|line| line == value), "{shown}");
        assert!(shown.stdout.lines().any(|line| line == NOTHING_NEW));
        let mistake = format!("config\tfailed\t{file}:8: ");
        let _ = shown.says(&mistake);

        let json = world.user(&["doctor", "config", "--json"]);
        let json = json.ends_with(78).never_says(&token).json();
        let settings = json["settings"].as_array().unwrap();
        let hidden = settings
            .iter()
            .find(|setting| setting["key"] == "agents.list")
            .unwrap();
        assert_eq!(hidden["secret"], true);
        assert!(hidden["value"].is_null());
        assert_eq!(hidden["line"], 1);
        assert_eq!(json["problems"][0]["line"], 8);
        assert_eq!(json["problems"][0]["stops"], "everything");
    }
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn one_run_shows_each_mistake_and_the_values_that_are_right() {
    let world = World::new();
    world.configure("[run]\njobs = 0\nwatch = [\"a\"]\nspeed = 1\n");
    let file = world.path(CONFIG).display().to_string();
    let shown = world.user(&["doctor", "config"]).ends_with(78);
    let _ = shown
        .says(&format!("failed\t{file}:2: "))
        .says(&format!("failed\t{file}:4: "))
        .says(&format!("user\t{file}:3\trun.watch=[\"a\"]"))
        .says("default\t-\trun.jobs=4");
}

#[test]
fn a_right_configuration_ends_with_0() {
    let world = World::new();
    let shop = world.project("shop");
    world.configure("[run]\njobs = 2\n");
    let shown = world.user_in(&shop.dir, &["doctor", "config"]).ok();
    let _ = shown
        .says(&format!("project {}", shop.dir.display()))
        .never_says(NOTHING_NEW);
}

// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
fn a_service_with_a_wrong_answer_does_not_stop_the_check() {
    let world = World::without_service();
    fs::create_dir_all(world.runtime_dir()).unwrap();
    let listener = UnixListener::bind(world.runtime_dir().join("user.sock")).unwrap();
    let broken = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = BufReader::new(&stream);
        request.read_line(&mut String::new()).unwrap();
        stream.write_all(b"what?\n").unwrap();
    });
    let _ = world.user(&["doctor", "config"]).ok();
    broken.join().unwrap();
}

// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
fn a_service_that_hangs_does_not_stop_the_check() {
    let world = World::new();
    world.configure("[run]\njobs = 0\n");
    let pid = Pid::from_raw(world.service.pid().unwrap()).unwrap();
    kill_process(pid, Signal::STOP).unwrap();
    let shown = world.user(&["doctor", "config"]);
    kill_process(pid, Signal::CONT).unwrap();
    let _ = shown.ends_with(78).says("run.jobs");
}

// VERIFIES config:secret-is-no-value
#[test]
fn the_value_of_a_secret_option_never_shows() {
    let world = World::new();
    for (text, secret) in [
        (
            "[places]\nfirst_tab = [\"deploy --token abcdef0123456789\"]",
            "abcdef0123456789",
        ),
        (&format!("{ENTRY}args = [\"--password=abc12\"]"), "abc12"),
        (
            &format!("{ENTRY}args = [\"--password\", \"abc12\"]"),
            "abc12",
        ),
    ] {
        world.configure(text);
        for words in [&["doctor", "config"][..], &["doctor", "config", "--json"]] {
            let _ = world.user(words).ends_with(78).never_says(secret);
        }
    }
}

#[test]
fn an_option_without_a_value_stops_nothing() {
    let world = World::new();
    for args in [
        r#"["--no-password", "mydb"]"#,
        r#"["psql --no-password mydb"]"#,
        r#"["--show-token", "x"]"#,
    ] {
        world.configure(&format!("{ENTRY}args = {args}\n"));
        let _ = world.user(&["doctor", "config"]).ok().says(args);
    }
}

/// The checks of the agents.
#[track_caller]
fn agents(world: &World) -> Vec<Value> {
    let result = world.user(&["doctor", "agents", "--json"]).json();
    assert_eq!(result["schema_version"], 1);
    result["checks"].as_array().unwrap().clone()
}

/// The name, the result, and the text of each check about an agent.
#[track_caller]
fn about(world: &World, agent: &str) -> Vec<(String, String, String)> {
    let start = format!("{agent}: ");
    agents(world)
        .iter()
        .map(|check| {
            ["check", "result", "text"].map(|field| check[field].as_str().unwrap().to_owned())
        })
        .map(Into::into)
        .filter(|(_, _, text)| text.starts_with(&start))
        .collect()
}

/// The text of the one check with this name and this result about an agent.
#[track_caller]
fn one(world: &World, agent: &str, name: &str, result: &str) -> String {
    let all = about(world, agent);
    let mut own = all.iter().filter(|(own, _, _)| own == name);
    let found = own.next().unwrap_or_else(|| panic!("no {name} in {all:?}"));
    assert_eq!(found.1, result, "{all:?}");
    assert_eq!(own.next(), None);
    found.2.clone()
}

// VERIFIES agents:gap-is-stated
#[test]
fn an_agent_in_use_has_its_checks_and_each_other_one_a_note() {
    let world = World::new();
    world.install_disabled_agent(&AgentProfile::new("robin").without("quiet"));
    let _ = world.user(&["doctor", "agents"]).ok();
    assert_eq!(about(&world, "robin").len(), 1);
    let unused = one(&world, "robin", "in-use", "note");
    assert!(unused.contains("no soldier"), "{unused}");
    for name in ["program", "version", "settings"] {
        let _ = one(&world, "claude", name, "ok");
    }

    // Its entry is enough, with no soldier and no other key.
    let shop = world.project("shop");
    world.enable_agent("robin", &["robin"], "robin");
    let _ = one(&world, "robin", "program", "ok");
    let words = ["agents-army", "open", "worker", "--agent", "robin"];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    world.agent_on(&terminal).wait_until_idle();
    let _ = one(&world, "robin", "program", "ok");
    let all = about(&world, "robin");
    let gaps: Vec<_> = all.iter().filter(|(name, _, _)| name == "gap").collect();
    let words = ["`quiet`", "`interrupted`", "`status`"];
    assert_eq!(gaps.len(), words.len(), "{gaps:?}");
    for ((_, result, gap), word) in gaps.into_iter().zip(words) {
        assert_eq!(result, "note");
        assert!(gap.contains(word), "{gap}");
    }
    drop(terminal);
}

// VERIFIES doctor:category-runs-alone
#[test]
fn an_entry_that_no_other_key_names_can_fail() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("quiet"));
    let _ = one(&world, "robin", "settings", "ok");
    fs::remove_file(world.path("~/.robin/hooks.json")).unwrap();
    let _ = one(&world, "robin", "settings", "failed");
    world.uninstall("robin");
    let _ = one(&world, "robin", "program", "failed");
    let _ = world.user(&["doctor", "agents"]).ends_with(1);
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_problem_of_an_agent_names_its_next_step() {
    let world = World::new();
    world.configure(CLAUDE);
    let file = "~/.config/agents-army/agents/claude.toml";
    let failed = |name: &str, next: &str| {
        let text = one(&world, "claude", name, "failed");
        let shown = world.user(&["doctor", "agents"]).ends_with(1);
        let line = format!("agents\tfailed\t{text}\t");
        let line = shown.stdout.lines().find(|own| own.starts_with(&line));
        assert!(line.is_some_and(|line| line.contains(next)), "{shown}");
        text
    };
    let right = AgentProfile::new("claude").toml();
    world.write(file, &right.replace("\"1.0.0\"", "\"99.2\""));
    let text = failed("version", "Install the version 99.2");
    assert!(text.contains("it needs 99.2"), "{text}");
    world.write(file, &right.replace("\"--version\"", "\"--nothing\""));
    let _ = failed("version", "Run `claude --nothing`");
    world.write(file, &right);

    let settings = "~/.claude/hooks.json";
    let own = world.read(settings);
    let next = "Run `agents-army agent settings claude`";
    world.write(settings, "{\"theme\": \"dark\"}");
    let _ = failed("settings", next);
    fs::remove_file(world.path(settings)).unwrap();
    assert!(failed("settings", next).contains("is missing"));
    let more = own.replacen('{', "{\"theme\": \"dark\",", 1);
    world.write(settings, &more);
    let _ = one(&world, "claude", "settings", "ok");
    let _ = world.user(&["doctor", "agents"]).ok();

    world.uninstall("claude");
    let _ = failed("program", "Install `claude`");
    let _ = one(&world, "claude", "version", "skipped");
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn the_check_of_a_version_shows_what_its_command_printed() {
    let world = World::new();
    world.configure(CLAUDE);
    let file = "~/.config/agents-army/agents/claude.toml";
    world.install_shell_program("robin-version", "exec sh ~/version.sh");
    let right = AgentProfile::new("claude").toml();
    world.enable_agent("claude", &["robin-version"], "claude");
    let with = |script: &str, result: &str| {
        world.write("~/version.sh", script);
        one(&world, "claude", "version", result)
    };
    for script in [
        "echo The clock is wrong.; echo Set it. >&2; exit 3",
        "echo The clock is wrong.; echo Set it. >&2",
    ] {
        let shown = with(script, "failed");
        assert!(shown.contains("The clock is wrong. Set it."), "{shown}");
    }
    assert!(with("exit 3", "failed").contains("It printed nothing"));
    // A number in an error does not make a version of a command that failed.
    assert!(with("echo 9.9; exit 1", "failed").contains("9.9"));
    let _ = with("test ! -t 0 && echo robin 1.0.0", "ok");
    // A version before a release is lower than the release.
    let early = with("echo robin 1.0.0-rc1", "failed");
    assert!(early.contains("its version is 1.0.0-rc1"), "{early}");
    let old = with("echo robin 0.9.9-rc1", "failed");
    assert!(old.contains("its version is 0.9.9"), "{old}");

    // No color and no other word is a version.
    world.write(file, &right.replace("\"1.0.0\"", "\"1.4.0\""));
    let old = with(r"printf '\033[32m1.3.9\033[0m\n'", "failed");
    assert!(old.contains("its version is 1.3.9"), "{old}");
    let new = with(r"printf '\033[1m1.5.0\033[0m\n'", "ok");
    assert!(new.contains("its version is 1.5.0"), "{new}");
    let none = with("echo claude build 3f2a9c", "failed");
    assert!(none.contains("printed no version"), "{none}");
    let old = with("echo claude 64bit, version 2.1rc1", "ok");
    assert!(old.contains("its version is 2.1,"), "{old}");
    let old = with("echo claude 64bit, version 1", "failed");
    assert!(old.contains("its version is 1,"), "{old}");

    // An older agent still opens.
    world.enable_agent("claude", &["claude"], "claude");
    world.write(file, &right.replace("\"1.0.0\"", "\"99.2\""));
    let _ = one(&world, "claude", "version", "failed");
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
}

// VERIFIES agents:broken-profile-stops-only-itself
#[test]
fn a_lowest_version_with_no_number_is_a_mistake() {
    let world = World::new();
    let shop = world.project("shop");
    world.enable_agent("robin", &["claude"], "robin");
    let right = AgentProfile::new("robin").toml();
    for wrong in ["", "new"] {
        let text = right.replace("\"1.0.0\"", &format!("\"{wrong}\""));
        assert_ne!(text, right);
        world.write("~/.config/agents-army/agents/robin.toml", &text);
        let doctor = world.user(&["doctor", "config"]).failed();
        assert!(doctor.text().contains("version.lowest"), "{doctor}");
        let dir = shop.dir.display().to_string();
        let words = ["open", "worker", &dir, "--agent", "robin"];
        let _ = world
            .user(&words)
            .ends_with(78)
            .error_says("agents/robin.toml")
            .error_says("lowest");
    }
    assert_eq!(world.soldier_names(), [] as [String; 0]);
}

// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
fn a_skipped_check_tells_its_cause() {
    let world = World::without_service();
    let skipped = |cause: &str, code: i32| {
        let shown = world.user(&["doctor", "agents"]).ends_with(code);
        let mut lines = shown.stdout.lines();
        let is_there = lines.any(|line| line.contains("\tskipped\t") && line.contains(cause));
        assert!(is_there, "no `{cause}` in {shown}");
    };
    // Each check that needs no service runs.
    skipped("the service does not run", 1);
    let _ = one(&world, "claude", "version", "ok");
    let unused = one(&world, "pi", "in-use", "note");
    assert!(!unused.contains("soldier"), "{unused}");
    let without = world.command(&["doctor", "agents"]);
    let without = without.without_env("XDG_RUNTIME_DIR").run().ends_with(1);
    let _ = without.says("XDG_RUNTIME_DIR").says("claude: its version");

    // Another cause beside the configuration decides the exit code.
    world.configure("[agents]\ndefault = \"claud\"\n");
    skipped("claud: the configuration", 1);
    world.start_service();
    skipped("claud: the configuration", 78);
    world.configure("");
    world.write("~/.config/agents-army/agents/claude.toml", "start = 1\n");
    skipped("claude: the configuration", 78);
    world.configure("[run\n");
    skipped("config.toml", 78);
    // Nobody can say which agent is not in use.
    assert_eq!(agents(&world).len(), 1);
    let config = world.path(CONFIG);
    fs::remove_file(&config).unwrap();
    fs::create_dir(&config).unwrap();
    skipped("config.toml", 78);
    assert_eq!(agents(&world).len(), 1);
}

// VERIFIES agents:gap-is-stated
#[test]
fn the_command_of_a_version_runs_without_the_marks_of_a_wrapper() {
    let world = World::new();
    world.install_shell_program(
        "robin-version",
        "test -z \"$CLAUDE_SESSION_REENTRY$CODEX_SESSION_REENTRY\" && echo robin 2.0",
    );
    let login = "~/.bash_profile";
    let marks = "export CLAUDE_SESSION_REENTRY=1 CODEX_SESSION_REENTRY=1";
    world.write(login, &format!("{}\n{marks}\n", world.read(login)));
    world.enable_agent("claude", &["robin-version"], "claude");
    let text = one(&world, "claude", "version", "ok");
    assert!(text.contains("its version is 2.0"), "{text}");
}

// VERIFIES agents:command-comes-only-from-the-list
#[test]
fn a_soldier_with_an_agent_that_left_the_list_has_a_next_step() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("robin"));
    let words = ["open", "worker", "--agent", "robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let _ = world.agent("worker-shop").wait_until_idle();
    world.disable_agent("robin");
    let checks = agents(&world);
    let own = |check: &&Value| check["text"].as_str().unwrap().starts_with("robin: ");
    let own: Vec<&Value> = checks.iter().filter(own).collect();
    assert_eq!(own.len(), 1, "{checks:?}");
    assert_eq!(own[0]["result"], "failed");
    assert!(own[0]["next"].as_str().unwrap().contains("`agents.list`"));
}

// VERIFIES agents:command-comes-only-from-the-list
#[test]
fn the_command_of_a_version_runs_in_one_new_empty_folder() {
    let world = World::new();
    let log = world.path("~/folder");
    let script = format!(
        "[ \"$(pwd -P)\" = \"$1\" ] && [ -z \"$(ls -A)\" ] && [ \"$1\" = \"$2\" ] &&\n\
         [ \"$1\" = \"$3\" ] && [ \"$1\" = \"$AGENTS_ARMY_SOCKET_DIR\" ] &&\n\
         [ \"$1\" = \"$AGENTS_ARMY_SCRATCH\" ] && [ \"$5\" = --version ] && [ -x \"$4\" ] &&\n\
         echo \"$1\" > '{}' && touch here && echo robin 2.0\n",
        log.display()
    );
    world.install_shell_program("around", &script);
    let words = ["around", "{dir}", "{socket_dir}", "{scratch}", "{program}"];
    world.enable_agent("claude", &words, "claude");
    let _ = one(&world, "claude", "version", "ok");
    let first = world.read("~/folder");
    assert!(!std::path::Path::new(first.trim()).exists());
    let _ = one(&world, "claude", "version", "ok");
    assert_ne!(world.read("~/folder"), first);
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn the_next_step_of_a_version_is_a_command_that_runs() {
    let world = World::new();
    world.configure(CLAUDE);
    world.install_shell_program("around", "exit 3\n");
    let next = || {
        let checks = agents(&world);
        let own = checks.iter().find(|one| one["check"] == "version").unwrap();
        assert_eq!(own["result"], "failed");
        own["next"].as_str().unwrap().to_owned()
    };
    world.enable_agent("claude", &["around", "a b", "claude"], "claude");
    assert_eq!(next(), "Run `around 'a b' claude --version` in a terminal.");
    // Nobody can type the folders of a soldier.
    world.enable_agent("claude", &["around", "--write={dir}", "claude"], "claude");
    let next = next();
    assert!(
        next.contains("the entry `claude`") && !next.contains('{'),
        "{next}"
    );
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn an_unknown_agent_of_a_project_has_the_place_of_its_key() {
    let world = World::new();
    let next = || {
        let checks = agents(&world);
        let mut own = checks.iter().filter(|check| {
            let text = check["text"].as_str().unwrap();
            text.starts_with("robin: ")
        });
        own.next().unwrap()["next"].as_str().unwrap().to_owned()
    };
    let section = "[projects.\"~/Projects/shop\"]\nagent = \"robin\"\n";
    world.configure(section);
    let place = "`projects.\"~/Projects/shop\".agent` in ";
    let found = next();
    assert!(
        found.contains(place) && found.contains("config.toml:2"),
        "{found}"
    );
    let _ = world.user(&["doctor", "agents"]).ends_with(78);
    // The check of the configuration shows this one everywhere.
    world.configure(&format!("[agents]\ndefault = \"robin\"\n{section}"));
    assert_eq!(next(), "Run `agents-army doctor config`.");

    // One mistake hides the whole list, so the entry of `robin` can be there.
    let entry = |id: &str| format!("[[agents.list]]\nid = \"{id}\"\ncommand = [\"claude\"]\n");
    let list = ["claude", "robin", "B_d"].map(entry).concat();
    world.configure(&format!("{list}{section}"));
    assert_eq!(next(), "Run `agents-army doctor config`.");
    let shown = world.user(&["doctor", "config"]).ends_with(78);
    let _ = shown.says("config.toml:8");
}

/// The check of the login shell.
#[track_caller]
fn login_shell(world: &World) -> [String; 3] {
    let shown = world.user(&DOCTOR).json();
    let mut own = part(&shown, "login-shell");
    assert_eq!(own.len(), 1, "{shown:#}");
    own.remove(0).into()
}

// VERIFIES doctor:category-runs-alone
#[test]
fn a_login_shell_must_find_the_program_of_the_service() {
    let world = World::new();
    let file = "~/.bash_profile";
    let whole = world.read(file);
    let login = |line: &str| world.write(file, &format!("{whole}\n{line}\n"));
    assert_eq!(login_shell(&world)[0], "ok");
    let of_the_agents = world.user(&["doctor", "agents", "--json"]).json();
    assert!(
        part(&of_the_agents, "login-shell").is_empty(),
        "{of_the_agents:#}"
    );
    let own = world
        .path("~")
        .with_file_name("bin/agents-army")
        .canonicalize()
        .unwrap();
    let own = own.display().to_string();

    login("export PATH=/nowhere");
    let [result, text, next] = login_shell(&world);
    assert_eq!(result, "failed", "{text}");
    assert!(next.contains("`PATH`"), "{next}");

    let other = world.path("~/other/agents-army");
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&own, &other).unwrap();
    login("export PATH=\"$HOME/other:$PATH\"");
    assert_eq!(login_shell(&world)[0], "ok");
    fs::remove_file(&other).unwrap();
    fs::write(&other, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&other, fs::Permissions::from_mode(0o755)).unwrap();
    let [result, _, next] = login_shell(&world);
    assert_eq!(result, "failed");
    assert!(
        next.contains(&other.display().to_string()) && next.contains(&own),
        "{next}"
    );
    let _ = world.user(&["doctor", "service"]).ends_with(1);

    // With no service, nobody knows its program.
    world.service.stop();
    assert_eq!(login_shell(&world)[0], "skipped");
}

// VERIFIES doctor:category-runs-alone
#[test]
fn a_look_that_takes_too_long_tells_nothing() {
    let world = World::new();
    world.configure(CLAUDE);
    world.install_shell_program("slow", "exec sleep 60");
    world.enable_agent("claude", &["slow"], "claude");
    let shown = world.user(&["doctor", "agents"]).ok();
    let _ = shown.says("within 10 seconds").error_says("waits for");
    let _ = one(&world, "claude", "version", "note");

    world.write("~/.bash_profile", "exec sleep 60\n");
    let shown = world.user(&["doctor", "agents"]).ok();
    let lines = shown.stdout.lines();
    let notes =
        lines.filter(|line| line.starts_with("agents\tnote\t") && line.contains("login shell"));
    assert_eq!(notes.count(), 1, "{shown}");
    assert_eq!(login_shell(&world)[0], "note");
}

// VERIFIES doctor:category-runs-alone
#[test]
fn an_agent_that_only_a_default_names_has_notes() {
    let world = World::new();
    let shop = world.project("shop");
    let settings = "~/.claude/hooks.json";
    let whole = world.read(settings);
    fs::remove_file(world.path(settings)).unwrap();
    let check = |result: &str| {
        let text = one(&world, "claude", "settings", result);
        assert!(text.contains("is missing"), "{text}");
        let shown = world.user(&["doctor", "agents"]);
        let _ = shown.says("Run `agents-army agent settings claude`");
    };
    check("note");
    let _ = world.user(&["doctor", "agents"]).ok();
    for text in [
        CLAUDE.to_owned(),
        "[ranks.aide]\nagent = \"claude\"\n".to_owned(),
        format!(
            "[projects.\"{}\"]\nagent = \"claude\"\n",
            shop.dir.display()
        ),
    ] {
        world.configure(&text);
        check("failed");
    }

    // A soldier that ended still has the agent.
    world.configure("");
    world.write(settings, &whole);
    let worker = world.open("one", "worker", &shop.dir);
    world.uninstall("claude");
    let _ = one(&world, "claude", "program", "failed");
    worker.end();
    let _ = one(&world, "claude", "program", "failed");
}

// VERIFIES doctor:category-runs-alone
#[test]
fn the_service_looks_for_a_soldier_too() {
    let world = World::new();
    world.configure(CLAUDE);
    let shop = world.project("shop");
    let worker = world.open("one", "worker", &shop.dir);
    let empty = world.path("~/empty");
    fs::create_dir(&empty).unwrap();
    // The soldier has another home and another login shell, as in a sandbox.
    let home = format!("HOME={}", empty.display());
    let env = ["env", &home, "SHELL=/bin/false", "agents-army"];
    let result = |category: &str, name: &str| {
        let words = [&env[..], &["doctor", category, "--json"]].concat();
        let shown = worker.run_program(&words).json();
        part(&shown, name)[0].0.clone()
    };
    let checks = || {
        [
            result("agents", "program"),
            result("agents", "settings"),
            result("service", "login-shell"),
        ]
    };
    assert_eq!(checks(), ["ok", "ok", "ok"]);
    // What a soldier itself does not find can be there.
    world.service.stop();
    assert_eq!(checks(), ["skipped", "skipped", "skipped"]);
}

/// The name and the result of each check of the service.
fn results(json: &Value) -> Vec<(&str, &str)> {
    let checks = json["checks"].as_array().unwrap().iter();
    let checks = checks.map(|check| {
        assert_eq!(check["category"], "service");
        let is_well = matches!(check["result"].as_str(), Some("ok" | "note"));
        assert!(is_well || check["next"].is_string(), "{check}");
        (
            check["check"].as_str().unwrap(),
            check["result"].as_str().unwrap(),
        )
    });
    checks.collect()
}

const DOCTOR: [&str; 3] = ["doctor", "service", "--json"];

// VERIFIES doctor:category-runs-alone
// VERIFIES doctor:doctor-changes-nothing
// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
fn each_part_of_the_service_has_a_check() {
    let world = World::new();
    world.configure("[inbox]\nnotify = false\n");
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let _ = robin.ask("Which way?");
    // git works after the answer, and then no version waits.
    let version = world.state_dir().join("item-versions/1.json");
    support::wait_for("history", || (!version.exists()).then_some(()));
    let state = || {
        let mut files = world.snapshot("~/.local/state/agents-army");
        files.retain(|path, _| !path.ends_with("service.log"));
        files
    };
    let before = state();
    let well = [
        ("unit", "ok"),
        ("sockets", "ok"),
        ("version", "ok"),
        ("files", "ok"),
        ("notifications", "note"),
        ("login-shell", "ok"),
    ];
    let shown = world.user(&DOCTOR).ok().json();
    assert_eq!(results(&shown), well);
    assert_eq!(results(&robin.run(&DOCTOR).ok().json()), well);
    let text = world.user(&["doctor", "service"]).ok();
    assert_eq!(text.stdout.lines().count(), 6, "{text}");
    assert_eq!(state(), before);

    world.service.stop();
    let shown = world.user(&DOCTOR).ends_with(1).json();
    let stopped = [
        ("unit", "ok"),
        ("sockets", "failed"),
        ("version", "skipped"),
        ("files", "ok"),
        ("notifications", "skipped"),
        ("login-shell", "skipped"),
    ];
    assert_eq!(results(&shown), stopped);
    let next = shown["checks"][1]["next"].as_str().unwrap();
    assert!(next.contains("agents-army service restart"), "{next}");
    // A soldier gets the files only from the service, and does not wait for it.
    let start = Instant::now();
    let shown = robin.run(&DOCTOR).ends_with(1).json();
    assert_eq!(results(&shown)[3], ("files", "skipped"));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(!world.runtime_dir().join("user.sock").exists());
    assert_eq!(state(), before);

    let none = World::before_setup();
    let shown = none.user(&DOCTOR).ends_with(1).json();
    assert_eq!(results(&shown)[0], ("unit", "failed"));
    assert!(!none.state_dir().exists());
    let without = none.command(&DOCTOR).without_env("XDG_RUNTIME_DIR");
    let shown = without.run().ends_with(1).json();
    assert_eq!(results(&shown)[1], ("sockets", "failed"));
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_file_is_named_with_and_without_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let question = captain.ask("Which way?");
    let _ = captain.run(&["message", "user", "info: it works"]);
    // The history of the items is there once git worked.
    let head = world.state_dir().join("items/.git/refs/heads/items");
    support::wait_for("history", || head.is_file().then_some(()));
    let soldiers = world.state_dir().join("soldiers");
    let folder = fs::read_dir(soldiers)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let damaged = [
        world.state_dir().join("sessions.json"),
        world.state_dir().join("failures.json"),
        world.state_dir().join("conversations.json"),
        world.state_dir().join("agents-by-hand.json"),
        folder.join("tasks.yaml"),
        folder.join("task-history.json"),
        folder.join("task-restarts.json"),
        head,
    ];
    for file in &damaged {
        fs::write(file, "version: [\n").unwrap();
    }
    let look = || {
        let shown = world.user(&DOCTOR).ends_with(1).json();
        let checks = shown["checks"].as_array().unwrap().clone();
        let files: Vec<Value> = checks
            .into_iter()
            .filter(|one| one["check"] == "files")
            .collect();
        assert_eq!(files.len(), damaged.len(), "{shown:#}");
        let has = |path: &str, word: &str| {
            let has =
                |one: &Value, field: &str, word: &str| one[field].as_str().unwrap().contains(word);
            let found = files
                .iter()
                .any(|one| has(one, "text", path) && has(one, "next", word));
            assert!(found, "{path}: {shown:#}");
        };
        for file in &damaged[..4] {
            has(&file.display().to_string(), "backup");
        }
        has("tasks.yaml:", "task validate --owner captain-shop");
        has("task-history.json:1`", "backup");
        has("task-restarts.json:1`", "backup");
        has("items/.git`", "backup");
        // The text of a file is private.
        assert!(!shown.to_string().contains("version: ["), "{shown:#}");
    };
    look();
    world.service.stop();
    look();
    world.start_service();
    for file in &damaged {
        assert_eq!(fs::read_to_string(file).unwrap(), "version: [\n");
    }
    let _ = world.user(&["answer", &question, "1"]).ok();
}

/// What `doctor service` says about one part of the service: the result, the text, and
/// the next step of each check.
#[track_caller]
fn part(shown: &Value, name: &str) -> Vec<(String, String, String)> {
    let checks = shown["checks"].as_array().unwrap().iter();
    let word = |check: &Value, field: &str| check[field].as_str().unwrap_or_default().to_owned();
    let own = checks.filter(|check| check["check"] == name);
    own.map(|check| {
        (
            word(check, "result"),
            word(check, "text"),
            word(check, "next"),
        )
    })
    .collect()
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_long_check_of_the_history_is_no_broken_service() {
    let world = World::new();
    world.configure("[inbox]\nnotify = false\n");
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let _ = robin.ask("Which way?");
    let version = world.state_dir().join("item-versions/1.json");
    support::wait_for("history", || (!version.exists()).then_some(()));
    let git = fs::canonicalize(world.path("~").with_file_name("bin").join("git")).unwrap();
    let gate = world.path("~/gate");
    let made = std::process::Command::new("mkfifo").arg(&gate).status();
    assert!(made.unwrap().success());
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in *fsck*) read -r word < '{}' ;; esac\nexec '{}' \"$@\"\n",
        gate.display(),
        git.display()
    );
    world.install_shell_program("git", &script);
    let hold = |runs: &mut dyn FnMut() -> bool| {
        support::never_within(Duration::from_secs(3), "the end of the check", || {
            (!runs()).then_some(())
        });
        // The service answers everybody else in this time.
        let _ = world.user(&["list"]).ok();
        fs::write(&gate, "go\n").unwrap();
    };
    let mut doctor = world.command(&DOCTOR).start();
    hold(&mut || doctor.runs());
    // The command of a soldier has only the look of the service.
    let of_a_soldier = robin.start(&DOCTOR, "");
    hold(&mut || !of_a_soldier.ended());
    for shown in [doctor.wait(), of_a_soldier.wait()] {
        let shown = shown.ok().error_says("the check of the files");
        assert_eq!(part(&shown.json(), "files")[0].0, "ok");
    }
}

// VERIFIES service:damaged-file-stops-only-itself
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_history_that_nobody_can_read_is_damaged() {
    let world = World::new();
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let _ = robin.ask("Which way?");
    let version = world.state_dir().join("item-versions/1.json");
    support::wait_for("history", || (!version.exists()).then_some(()));
    let history = world.state_dir().join("items/.git");
    let set = |mode| fs::set_permissions(&history, fs::Permissions::from_mode(mode)).unwrap();
    for runs in [true, false] {
        if !runs {
            world.service.stop();
        }
        for mode in [0o000, 0o300] {
            set(mode);
            let shown = world.user(&DOCTOR);
            set(0o700);
            let files = part(&shown.ends_with(1).json(), "files");
            let [(result, text, next)] = &files[..] else {
                panic!("{mode:o}: {files:?}");
            };
            assert_eq!(result, "failed", "{mode:o}");
            assert!(text.contains(&history.display().to_string()), "{text}");
            assert!(next.contains("from a backup"), "{next}");
        }
        let shown = world.user(&DOCTOR).json();
        assert_eq!(part(&shown, "files")[0].0, "ok");
    }
}

// VERIFIES service:damaged-file-stops-only-itself
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_closed_folder_of_the_items_is_no_damaged_history() {
    let world = World::new();
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let _ = robin.ask("Which way?");
    let version = world.state_dir().join("item-versions/1.json");
    support::wait_for("history", || (!version.exists()).then_some(()));
    let items = world.state_dir().join("items");
    let history = items.join(".git");
    let set = |folder: &Path, mode| {
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    };
    let files = || {
        set(&items, 0o300);
        let shown = world.user(&DOCTOR);
        set(&items, 0o700);
        part(&shown.ends_with(1).json(), "files")
    };
    for runs in [true, false] {
        if !runs {
            world.service.stop();
        }
        let found = files();
        let [(result, text, _)] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!(result, "failed");
        assert!(text.contains(&format!("`{}`", items.display())), "{text}");
        // A history that is closed too has its own line.
        set(&history, 0o300);
        let found = files();
        set(&history, 0o700);
        assert_eq!(found.len(), 2, "{found:?}");
    }
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_host_with_no_git_has_no_damaged_history() {
    let world = World::new();
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let _ = robin.ask("Which way?");
    let version = world.state_dir().join("item-versions/1.json");
    support::wait_for("history", || (!version.exists()).then_some(()));
    world.uninstall("git");
    for runs in [true, false] {
        if !runs {
            world.service.stop();
        }
        let shown = world.user(&DOCTOR);
        let shown = shown.ends_with(i32::from(!runs)).json();
        let files = part(&shown, "files");
        let [(result, text, next)] = &files[..] else {
            panic!("{shown:#}");
        };
        assert_eq!(result, "note");
        assert!(text.contains("each other file"), "{text}");
        assert!(text.contains("`git` is missing"), "{text}");
        assert!(next.starts_with("Install `git`"), "{next}");
    }
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_file_in_the_place_of_a_folder_is_named() {
    for name in ["log", "items", "messages", "scratch", "soldiers/robin"] {
        let world = World::new();
        // Without its file, each last number is lost with the folder.
        support::wait_for("the last number of each letter", || {
            let mut all = ["questions", "messages", "waits"].into_iter();
            all.all(|kind| world.state_dir().join(kind).join("last-number").exists())
                .then_some(())
        });
        world.service.stop();
        let place = world.state_dir().join(name);
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::rename(&place, world.path("~/old")).unwrap_or_default();
        fs::write(&place, "").unwrap();
        let named = || {
            let shown = world.user(&DOCTOR).ends_with(1).json();
            let files = part(&shown, "files");
            // The folder of the messages holds the last number of their ids.
            let most = if name == "messages" { 2 } else { 1 };
            assert!((1..=most).contains(&files.len()), "{shown:#}");
            let path = place.display().to_string();
            for (result, text, _) in files {
                assert_eq!(result, "failed");
                assert!(text.contains(&path), "{shown:#}");
            }
        };
        named();
        world.start_service();
        named();
    }
}

// VERIFIES doctor:category-runs-alone
#[test]
fn a_soldier_with_no_open_socket_is_named() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("robin", "worker", &shop.dir);
    let _ = world.open("wren", "worker", &shop.dir);
    world.service.stop();
    let folder = world.runtime_dir().join("soldiers/robin");
    fs::remove_dir_all(&folder).unwrap();
    fs::write(&folder, "").unwrap();
    world.start_service();
    let shown = world.user(&DOCTOR).ends_with(1).json();
    let sockets = part(&shown, "sockets");
    assert_eq!(sockets.len(), 1, "{shown:#}");
    assert_eq!(sockets[0].0, "failed");
    assert!(sockets[0].1.contains("`robin`"), "{shown:#}");
}

// VERIFIES doctor:category-runs-alone
#[test]
fn a_running_service_of_notifications_is_found() {
    let world = World::without_service();
    let _desktop = world.notifications();
    world.start_service();
    let shown = world.user(&DOCTOR).ok().json();
    assert_eq!(part(&shown, "notifications")[0].0, "ok", "{shown:#}");
}

/// A session bus with no service of notifications, at the address of the world.
struct SilentBus(std::process::Child);

impl SilentBus {
    fn start(world: &World) -> Self {
        let socket = world.path("~").with_file_name("bus");
        let configuration = world.path("~/silent-bus.conf");
        let text = format!(
            "<busconfig>\n<type>soldier</type>\n<listen>unix:path={}</listen>\n\
             <policy context=\"default\"><allow send_destination=\"*\"/>\
             <allow receive_sender=\"*\"/><allow own=\"*\"/>\
             </policy>\n</busconfig>\n",
            socket.display()
        );
        fs::write(&configuration, text).unwrap();
        let daemon = std::process::Command::new("dbus-daemon")
            .arg("--nofork")
            .arg(format!("--config-file={}", configuration.display()))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .spawn();
        let bus = Self(daemon.unwrap());
        support::wait_for("session bus", || socket.exists().then_some(()));
        bus
    }
}

impl Drop for SilentBus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The check of the notifications, for the user.
fn notifications_of(world: &World) -> (String, String, String) {
    let shown = world.user(&DOCTOR).json();
    part(&shown, "notifications")[0].clone()
}

// VERIFIES doctor:category-runs-alone
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_desktop_with_no_notifications_is_a_problem_where_the_user_wants_them() {
    let world = World::new();
    let _bus = SilentBus::start(&world);
    let systemctl = [
        ("echo LANG=C; echo WAYLAND_DISPLAY=wayland-90", "failed"),
        ("echo LANG=C", "note"),
    ];
    for runs in [true, false] {
        if !runs {
            world.service.stop();
        }
        for (script, wanted) in systemctl {
            let script = format!("#!/bin/sh\n{script}\n");
            world.install_shell_program("systemctl", &script);
            for (text, result) in [
                ("", wanted),
                ("[inbox]\nnotify = true\n", wanted),
                ("[inbox]\nnotify = false\n", "note"),
            ] {
                world.configure(text);
                let (shown, why, next) = notifications_of(&world);
                assert_eq!(shown, result, "{runs} {text} {script} {why}");
                assert_eq!(next.contains("inbox.notify"), result == "failed", "{next}");
                assert_eq!(next.is_empty(), result == "note", "{next}");
            }
        }
    }
}

// VERIFIES doctor:category-runs-alone
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_session_bus_that_nobody_reaches_is_no_problem_of_the_desktop() {
    let world = World::new();
    let (shown, why, _) = notifications_of(&world);
    assert_eq!(shown, "note", "{why}");
    assert!(why.contains("session bus"), "{why}");
    world.service.stop();
    let (shown, why, next) = notifications_of(&world);
    assert_eq!(shown, "skipped", "{why}");
    assert!(why.contains("session bus"), "{why}");
    assert!(next.contains("agents-army service restart"), "{next}");
}

// VERIFIES doctor:category-runs-alone
#[test]
fn the_service_looks_for_the_notifications_and_not_the_command() {
    let world = World::without_service();
    let _desktop = world.notifications();
    world.start_service();
    let nowhere = "unix:path=/nowhere/bus";
    let look = || {
        let command = world.command(&DOCTOR);
        let shown = command.env("DBUS_SESSION_BUS_ADDRESS", nowhere).run();
        part(&shown.json(), "notifications")[0].0.clone()
    };
    assert_eq!(look(), "ok");
    world.service.stop();
    assert_eq!(look(), "skipped");
    assert_eq!(notifications_of(&world).0, "ok");
}

// VERIFIES doctor:category-runs-alone
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_service_with_no_answer_is_a_problem_and_the_command_looks_itself() {
    let world = World::without_service();
    let _desktop = world.notifications();
    world.start_service();
    let pid = Pid::from_raw(world.service.pid().unwrap()).unwrap();
    kill_process(pid, Signal::STOP).unwrap();
    let shown = world.user(&DOCTOR);
    kill_process(pid, Signal::CONT).unwrap();
    let shown = shown.ends_with(1).error_says("10 seconds").json();
    let (result, _, next) = part(&shown, "sockets")[0].clone();
    assert_eq!(result, "failed", "{shown:#}");
    let names = ["agents-army service restart --now", "`interrupted`"];
    assert!(names.iter().all(|name| next.contains(name)), "{next}");
    for (name, wanted) in [
        ("unit", "ok"),
        ("version", "skipped"),
        ("notifications", "ok"),
    ] {
        assert_eq!(part(&shown, name)[0].0, wanted, "{shown:#}");
    }
}

/// Stand between the command and the service, and give no answer to a request that holds
/// this word.
fn cut_the_answer_to(world: &World, socket: &Path, asks: &'static str) {
    stand_between(world, socket, move |request| {
        if request.contains(asks) {
            Share::NoAnswer
        } else {
            Share::All
        }
    });
}

/// Stand there, and hold a request with this word for ever.
fn confirm_all_but(world: &World, socket: &Path, asks: &'static str) {
    stand_between(world, socket, move |request| {
        if request.contains(asks) {
            Share::Nothing
        } else {
            Share::All
        }
    });
}

/// What the command gets of the service.
enum Share {
    All,
    /// The confirmation, and then the end of the connection.
    NoAnswer,
    /// Not the confirmation, and an open connection.
    Nothing,
}

fn stand_between(world: &World, socket: &Path, share: impl Fn(&str) -> Share + Send + 'static) {
    let real = world.path("~/real.sock");
    if !real.exists() {
        fs::rename(socket, &real).unwrap();
    }
    let _ = fs::remove_file(socket);
    let listener = UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut command = BufReader::new(stream.unwrap());
            let mut request = String::new();
            // A look for a listener sends nothing.
            if command.read_line(&mut request).unwrap() == 0 {
                continue;
            }
            let share = share(&request);
            if matches!(share, Share::Nothing) {
                // The connection stays open until the command goes away.
                std::thread::spawn(move || command.read_line(&mut String::new()));
                continue;
            }
            let mut service = BufReader::new(UnixStream::connect(&real).unwrap());
            // The confirmation goes one way, the release the other way, then the answer.
            service.get_mut().write_all(request.as_bytes()).unwrap();
            let mut line = String::new();
            service.read_line(&mut line).unwrap();
            command.get_mut().write_all(line.as_bytes()).unwrap();
            line.clear();
            command.read_line(&mut line).unwrap();
            service.get_mut().write_all(line.as_bytes()).unwrap();
            line.clear();
            service.read_line(&mut line).unwrap();
            if matches!(share, Share::All) {
                command.get_mut().write_all(line.as_bytes()).unwrap();
            }
        }
    });
}

// VERIFIES doctor:doctor-runs-on-a-broken-host
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_service_that_ends_during_a_look_is_a_problem() {
    let world = World::new();
    world.configure("[inbox]\nnotify = false\n");
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let of_the_user = world.runtime_dir().join("user.sock");
    let well = part(&world.user(&DOCTOR).ok().json(), "sockets");
    for word in ["\"health\"", "\"host\"", "\"files\"", "\"login_shell\""] {
        cut_the_answer_to(&world, &of_the_user, word);
        let shown = world.user(&DOCTOR).ends_with(1).json();
        let sockets = part(&shown, "sockets");
        let (result, text, next) = &sockets[0];
        assert_eq!(result, "failed", "{word}: {shown:#}");
        assert!(text.contains("cannot know the result"), "{word}: {text}");
        assert!(!next.is_empty(), "{word}: {shown:#}");
        assert!(!sockets.contains(&well[0]), "{word}: {shown:#}");
        // The command of the user looks itself.
        for name in ["unit", "files", "login-shell"] {
            assert_ne!(part(&shown, name)[0].0, "failed", "{word}: {shown:#}");
        }
        assert_eq!(part(&shown, "files")[0].0, "ok", "{word}: {shown:#}");
    }
    // This category has no check of the service.
    cut_the_answer_to(&world, &of_the_user, "\"look\"");
    let shown = world.user(&["doctor", "agents", "--json"]).json();
    assert_ne!(shown["checks"].as_array().unwrap().len(), 0, "{shown:#}");

    fs::remove_file(world.path("~/real.sock")).unwrap();
    let own = world.runtime_dir().join("soldiers/robin/sock");
    cut_the_answer_to(&world, &own, "\"files\"");
    let shown = robin.run(&DOCTOR).ends_with(1).json();
    assert_eq!(part(&shown, "sockets")[0].0, "failed", "{shown:#}");
    assert_eq!(part(&shown, "files")[0].0, "skipped", "{shown:#}");
}

/// The next step fits a host with no systemd, and a check has no result to look at.
// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_lost_answer_names_a_step_that_the_host_can_do() {
    let world = World::new();
    world.configure("[inbox]\nnotify = false\n");
    world.without_systemd();
    cut_the_answer_to(&world, &world.runtime_dir().join("user.sock"), "\"health\"");
    let shown = world.user(&DOCTOR).ends_with(1).json();
    // This test listens in the place of the service.
    let step = format!("`kill {}`", std::process::id());
    for (name, result) in [("sockets", "failed"), ("version", "skipped")] {
        let own = &part(&shown, name)[0];
        assert_eq!(own.0, result, "{shown:#}");
        assert!(own.2.contains(&step), "{name}: {}", own.2);
        assert!(!own.2.contains("service restart"), "{name}: {}", own.2);
    }
}

/// The service answers first, and then it hangs. The limit of the look is much longer.
// VERIFIES doctor:each-problem-has-a-next-step
// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
fn a_service_that_hangs_at_a_later_look_is_a_problem() {
    let world = World::new();
    world.configure("[inbox]\nnotify = false\n");
    let socket = world.runtime_dir().join("user.sock");
    confirm_all_but(&world, &socket, "\"files\"");
    let start = Instant::now();
    let shown = world.user(&DOCTOR).ends_with(1).json();
    // A look has 10 seconds. This limit finds a program that waits twice, with 20.
    assert!(start.elapsed() < Duration::from_secs(19), "{shown:#}");
    let (result, text, next) = part(&shown, "sockets")[0].clone();
    assert_eq!(result, "failed", "{shown:#}");
    assert!(text.contains("hangs"), "{text}");
    assert!(next.contains("agents-army service restart --now"), "{next}");
    assert_eq!(part(&shown, "files")[0].0, "ok", "{shown:#}");
    let (result, _, next) = part(&shown, "login-shell")[0].clone();
    assert_eq!(result, "skipped", "{shown:#}");
    assert!(!next.contains("Start the service"), "{next}");
}

// VERIFIES doctor:category-runs-alone
#[test]
fn the_service_tells_a_soldier_what_the_soldier_cannot_find() {
    let world = World::new();
    let _bus = SilentBus::start(&world);
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let unit = world.path("~/.config/systemd/user/agents-army.service");
    fs::remove_file(unit).unwrap();
    let results = |shown: &Value| {
        let of = |name| part(shown, name)[0].0.clone();
        [of("unit"), of("notifications")]
    };
    let shown = robin.run(&DOCTOR).ends_with(1).json();
    assert_eq!(results(&shown), ["failed", "failed"], "{shown:#}");
    world.service.stop();
    let shown = robin.run(&DOCTOR).ends_with(1).json();
    assert_eq!(results(&shown), ["skipped", "skipped"], "{shown:#}");
    let shown = world.user(&DOCTOR).ends_with(1).json();
    assert_eq!(results(&shown), ["failed", "failed"], "{shown:#}");
}

// VERIFIES doctor:doctor-runs-on-a-broken-host
#[test]
fn a_mistake_that_hides_the_wish_for_notifications_is_a_note() {
    let world = World::new();
    let _bus = SilentBus::start(&world);
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    for runs in [true, false] {
        if !runs {
            world.service.stop();
        }
        for (text, result) in [
            ("[inbox\n", "note"),
            ("[inbox]\nnotify = \"no\"\n", "note"),
            ("inbox = 3\n", "note"),
            ("[inbox]\nprefix = 3\n", "failed"),
            ("[run]\njobs = \"many\"\n[inbox]\nnotify = false\n", "note"),
        ] {
            world.configure(text);
            let config = world.path("~/.config/agents-army/config.toml");
            let shown = world
                .user(&DOCTOR)
                .ends_with(i32::from(!runs || result == "failed"));
            let own = part(&shown.json(), "notifications")[0].clone();
            assert_eq!(own.0, result, "{runs} {text}: {own:?}");
            let is_hidden = !text.contains("notify = false") && result == "note";
            let place = format!("{}:", config.display());
            assert_eq!(own.1.contains(&place), is_hidden, "{own:?}");
            assert_eq!(own.2.contains("doctor config"), is_hidden, "{own:?}");
            // Without the service, a soldier cannot tell what its sandbox hides.
            let of_a_soldier = part(&robin.run(&DOCTOR).json(), "notifications")[0].clone();
            let wanted = if runs { result } else { "skipped" };
            assert_eq!(of_a_soldier.0, wanted, "{of_a_soldier:?}");
        }
    }
}
