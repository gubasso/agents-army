//! The commands `doctor config` and `doctor agents` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixListener;

use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;
use support::{AgentProfile, WIDE, World};

const CONFIG: &str = "~/.config/agents-army/config.toml";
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
        world.configure(&format!("[ranks.worker]\nargs = [\"--key={token}\"]\n"));
        let place = format!("{}:2", world.path(CONFIG).display());

        let shown = world.user(&["doctor", "config"]);
        let shown = shown.ends_with(78).never_says(&token);
        let value = format!("user\t{place}\tranks.worker.args=<set>");
        assert!(shown.stdout.lines().any(|line| line == value), "{shown}");
        assert!(shown.stdout.lines().any(|line| line == NOTHING_NEW));
        let mistake = format!("config\tfailed\t{place}: ");
        let _ = shown.says(&mistake);

        let json = world.user(&["doctor", "config", "--json"]);
        let json = json.ends_with(78).never_says(&token).json();
        let settings = json["settings"].as_array().unwrap();
        let hidden = settings
            .iter()
            .find(|setting| setting["key"] == "ranks.worker.args")
            .unwrap();
        assert_eq!(hidden["secret"], true);
        assert!(hidden["value"].is_null());
        assert_eq!(json["problems"][0]["line"], 2);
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
        let mut request = String::new();
        stream.read_to_string(&mut request).unwrap();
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
        ("[ranks.worker]\nargs = [\"--password=abc12\"]", "abc12"),
        (
            "[ranks.worker]\nargs = [\"--password\", \"abc12\"]",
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
        world.configure(&format!("[ranks.worker]\nargs = {args}\n"));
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
    world.install_agent(&AgentProfile::new("robin").without("quiet"));
    let _ = world.user(&["doctor", "agents"]).ok();
    assert_eq!(about(&world, "robin").len(), 1);
    let unused = one(&world, "robin", "in-use", "note");
    assert!(unused.contains("no live session"), "{unused}");
    for name in ["program", "version", "settings"] {
        let _ = one(&world, "claude", name, "ok");
    }

    // The section of a project names it, and later only a live session has it.
    let shop = world.project("shop");
    let section = format!("[projects.\"{}\"]\nagent = \"robin\"\n", shop.dir.display());
    world.configure(&section);
    let _ = one(&world, "robin", "program", "ok");
    world.configure("");
    let words = ["agents-army", "open", "worker", "--agent", "robin"];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    world.agent_on(&terminal).wait_until_idle();
    let _ = one(&world, "robin", "program", "ok");
    let all = about(&world, "robin");
    let gaps: Vec<_> = all.iter().filter(|(name, _, _)| name == "gap").collect();
    let words = ["`quiet`", "`status`"];
    assert_eq!(gaps.len(), words.len(), "{gaps:?}");
    for ((_, result, gap), word) in gaps.into_iter().zip(words) {
        assert_eq!(result, "note");
        assert!(gap.contains(word), "{gap}");
    }
    drop(terminal);
}

// VERIFIES doctor:each-problem-has-a-next-step
#[test]
fn a_problem_of_an_agent_names_its_next_step() {
    let world = World::new();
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
    assert_eq!(world.session_names(), [] as [String; 0]);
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
    assert!(!unused.contains("session"), "{unused}");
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
fn a_session_with_an_agent_that_left_the_list_has_a_next_step() {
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
    world.install_shell_program("around", "exit 3\n");
    let next = || {
        let checks = agents(&world);
        let own = checks.iter().find(|one| one["check"] == "version").unwrap();
        assert_eq!(own["result"], "failed");
        own["next"].as_str().unwrap().to_owned()
    };
    world.enable_agent("claude", &["around", "a b", "claude"], "claude");
    assert_eq!(next(), "Run `around 'a b' claude --version` in a terminal.");
    // Nobody can type the folders of a session.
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
