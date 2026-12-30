//! The command `agent` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;

use rustix::fs::{CWD, FileType, Mode, mknodat};
use serde_json::{Value, json};
use support::{AgentProfile, World};

const SHIPPED: [&str; 5] = ["claude", "claude-session", "codex", "codex-session", "pi"];

/// The objects of one list: `agents`, or `profiles` with each profile that no entry
/// has.
fn all_of(world: &World, list: &str) -> Vec<Value> {
    let output = world.user(&["agent", "list", "--json"]).ok().json();
    output[list].as_array().unwrap().clone()
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn each_profile_has_one_line() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("resume"));
    let list = world.user(&["agent", "list"]).ok();
    let mut names: Vec<&str> = list
        .stdout
        .lines()
        .filter_map(|line| line.split('\t').next())
        .collect();
    let mut expected = [&SHIPPED[..], &["robin"]].concat();
    names.sort_unstable();
    expected.sort_unstable();
    assert_eq!(names, expected);
    assert!(!list.stdout.contains('\u{1b}'));

    let of = |list: &str, name: &str| {
        let mut all = all_of(&world, list).into_iter();
        all.find(|one| one["name"] == name)
    };
    let robin = of("agents", "robin").unwrap();
    let file = world.path("~/.config/agents-army/agents/robin.toml");
    let file = file.display().to_string();
    assert_eq!(robin["file"], file);
    assert_eq!(robin["cannot"], json!(["resume"]));
    let pi = of("profiles", "pi").unwrap();
    assert!(pi["file"].is_null());
    assert_eq!((of("agents", "pi"), of("profiles", "robin")), (None, None));

    world.install_disabled_agent(&AgentProfile::new("wren").without("resume"));
    let wren = of("profiles", "wren").unwrap();
    let file = file.replace("robin", "wren");
    let expected = json!({"name": "wren", "file": file, "cannot": ["resume"]});
    assert_eq!(wren, expected);
}

// VERIFIES agents:broken-profile-stops-only-itself
#[test]
fn a_broken_profile_shows_its_mistake_and_the_others_stay() {
    let world = World::new();
    let file = "~/.config/agents-army/agents/robin.toml";
    let right = AgentProfile::new("robin").toml();
    world.write(file, &format!("robin = 1\n{right}"));
    let list = world.user(&["agent", "list"]).ok();
    assert_eq!(list.stdout.lines().count(), 6, "{list}");
    let list = list.error_says("robin.toml:1").error_says("`robin`");
    let _ = list.error_says("start");
    let doctor = world.user(&["doctor", "config"]).failed();
    assert!(doctor.text().contains("robin.toml:1"), "{doctor}");
    // A value that a field does not take shows with the ones that it takes.
    let mut lines: Vec<&str> = right.lines().collect();
    let way = lines.iter().position(|line| line.starts_with("way = "));
    let way = way.unwrap();
    lines[way] = "way = \"never\"";
    world.write(file, &lines.join("\n"));
    let text = world.user(&["agent", "list"]).ok().stderr;
    let place = format!("robin.toml:{}: ", way + 1);
    let line = text.lines().find(|line| line.contains(&place));
    let line = line.unwrap_or_else(|| panic!("no `{place}` in {text}"));
    for part in ["message.way", "event", "command", "terminal"] {
        assert!(line.contains(part), "no `{part}` in {line}");
    }
    let shop = world.project("shop");
    let _ = world.open("worker-shop", "worker", &shop.dir);

    // The file is right again, and the running service sees it.
    world.write(file, &right);
    assert_eq!(world.user(&["agent", "list"]).ok().stderr, "");
}

// VERIFIES config:shown-value-is-the-used-value
#[test]
fn a_profile_that_does_not_exist_is_a_mistake_of_its_key() {
    let world = World::new();
    world.configure("[agents]\ndefault = \"claud\"\n\n[places]\nterminal = \"lrak\"\n");
    let doctor = world.user(&["doctor", "config"]).failed();
    for part in ["config.toml:2", "claud", "config.toml:5", "lrak"] {
        assert!(doctor.text().contains(part), "no `{part}` in {doctor}");
    }
    // No other command shows a value that nothing can use.
    let shop = world.project("shop");
    let section = "[projects.\"~/Projects/shop\"]\nagent = \"nest\"\n";
    for (text, key) in [
        (section, "agents.default"),
        ("[agents]\ndefault = \"nest\"\n", "agents.default"),
        ("[ranks.captain]\nagent = \"nest\"\n", "ranks.captain.agent"),
        ("[ranks.aide]\nagent = \"nest\"\n", "ranks.aide.agent"),
        ("[places]\nterminal = \"nest\"\n", "places.terminal"),
        ("[places]\ndesktop = \"nest\"\n", "places.desktop"),
    ] {
        world.configure(text);
        for words in [
            &["config", "list"][..],
            &["config", "get", "run.jobs"],
            &["config", "get", "agents.default"],
            &["config", "get", "agents.default", "--all-levels"],
        ] {
            let shown = world.user_in(&shop.dir, words).ends_with(78);
            let shown = shown.error_says("config.toml:2").error_says(key);
            let _ = shown.error_says("agents-army doctor config");
        }
        let doctor = world.user_in(&shop.dir, &["doctor", "config"]);
        let _ = doctor.ends_with(78).says("config.toml:2");
    }
    // The section of a project counts only there.
    world.configure(section);
    let _ = world.user(&["config", "list", "--general"]).ok();
    let _ = world.user(&["config", "options"]).ok();
}

/// The service reads the profiles, so no file of them can hold it up.
// VERIFIES agents:broken-profile-stops-only-itself
#[test]
fn a_profile_that_is_no_text_file_stops_nothing_else() {
    let world = World::new();
    let folder = world.path("~/.config/agents-army/agents");
    let pipe = folder.join("pipe.toml");
    mknodat(CWD, &pipe, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
    let large = fs::File::create(folder.join("large.toml")).unwrap();
    large.set_len(1 << 40).unwrap();
    std::os::unix::fs::symlink("/dev/zero", folder.join("zero.toml")).unwrap();
    let list = world.user(&["agent", "list"]).ok();
    for name in ["pipe", "large", "zero"] {
        assert!(list.stdout.lines().any(|line| line.starts_with(name)));
        assert!(list.stderr.contains(&format!("{name}.toml")), "{list}");
    }
    let shop = world.project("shop");
    world.enable_agent("pipe", &["claude"], "pipe");
    let words = ["open", "worker", "--agent=pipe"];
    let _ = world.user_in(&shop.dir, &words).ends_with(78);
    let _ = world.open("worker-shop", "worker", &shop.dir);
}

// VERIFIES agents:settings-are-only-printed
#[test]
fn the_settings_come_from_the_profile() {
    let world = World::new();
    let shipped = include_str!("../assets/agents/pi.toml");
    let shipped: toml::Table = shipped.parse().unwrap();
    let settings = &shipped["settings"];
    let (file, text) = (&settings["file"], settings["text"].as_str().unwrap());
    let shown = world.user(&["agent", "settings", "pi"]).ok().stdout;
    assert_eq!(shown, format!("file: {}\n\n{text}", file.as_str().unwrap()));

    let _ = world
        .user(&["agent", "settings", "cladue"])
        .refused()
        .error_says("`claude`");
    let _ = world.user(&["agent", "settings", "../agents/pi"]).refused();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let _ = world
        .user(&["agent", "settings", "robin"])
        .refused()
        .error_says("`settings`");
    world.write("~/.config/agents-army/agents/robin.toml", "start = 1\n");
    let _ = world
        .user(&["agent", "settings", "robin"])
        .refused()
        .error_says("robin.toml:1");
}

// VERIFIES agents:command-comes-only-from-the-list
#[test]
fn the_list_shows_the_command_and_the_profile_of_each_entry() {
    let world = World::new();
    let args = ["--model=blue", "{dir}"];
    world.enable_agent_with("safe", &["env", "SAFE=a b", "codex"], "codex", &args);
    let all = all_of(&world, "agents");
    let of = |one: &Value| ["name", "command", "profile", "args"].map(|field| one[field].clone());
    let shown: Vec<[Value; 4]> = all.iter().map(of).collect();
    let expected = [
        [
            "claude".into(),
            json!(["claude"]),
            "claude".into(),
            json!([]),
        ],
        [
            "safe".into(),
            json!(["env", "SAFE=a b", "codex"]),
            "codex".into(),
            json!(args),
        ],
    ];
    assert_eq!(shown, expected);
    let unused = all_of(&world, "profiles");
    let unused: Vec<&Value> = unused.iter().map(|one| &one["name"]).collect();
    assert_eq!(unused, ["claude-session", "codex-session", "pi"]);
    let list = world.user(&["agent", "list"]).ok();
    let line = |name: &str| {
        let mut rows = list.stdout.lines().map(|line| line.split('\t').collect());
        let row: Vec<&str> = rows.find(|row: &Vec<&str>| row[0] == name).unwrap();
        [row[1], row[2]]
    };
    assert_eq!(line("safe"), ["env 'SAFE=a b' codex", "codex"]);
    assert_eq!(line("pi"), ["-", "pi"]);
}

// VERIFIES agents:settings-are-only-printed
#[test]
fn the_settings_of_an_entry_are_the_ones_of_its_profile() {
    let world = World::new();
    world.enable_agent("safe", &["cage", "codex"], "codex");
    // The id counts before the profile with the same name.
    world.enable_agent("pi", &["cage", "codex"], "codex");
    let shown = |name: &str| world.user(&["agent", "settings", name]).ok().stdout;
    let of_the_profile = shown("codex");
    assert_eq!(shown("safe"), of_the_profile);
    assert_eq!(shown("pi"), of_the_profile);
    assert_ne!(shown("codex-session"), of_the_profile);
}

/// Another entry has the id of the session now, so only the session itself still
/// knows its profile.
// VERIFIES agents:command-comes-only-from-the-list
#[test]
fn a_profile_with_no_entry_is_in_use_as_long_as_a_session_has_it() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_disabled_agent(&AgentProfile::new("robin"));
    world.enable_agent("mine", &["robin"], "robin");
    let words = ["open", "worker", "--agent", "mine"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let worker = world.agent("worker-shop");
    let _ = worker.wait_until_idle();
    let is_in_use = |name: &str| {
        let list = world.user(&["agent", "list"]).ok();
        let mut rows = list.stdout.lines().map(|line| line.split('\t'));
        let mut row = rows.find(|row| row.clone().next() == Some(name)).unwrap();
        row.nth(4) == Some("in use")
    };
    let has_a_note = || {
        let doctor = world.user(&["doctor", "agents"]);
        doctor.stdout.contains("robin: no key and no session")
    };
    world.enable_agent("mine", &["claude"], "claude");
    assert!(is_in_use("mine") && is_in_use("robin") && !is_in_use("pi"));
    assert!(!has_a_note());
    worker.end();
    worker.wait_for_the_end();
    world.wait_for_session("worker-shop", "state", "ended");
    assert!(!is_in_use("mine") && !is_in_use("robin"));
    // The session is there after its end too, and it can start again.
    assert!(!has_a_note());
}
