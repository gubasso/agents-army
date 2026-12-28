//! The command `agent` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;

use rustix::fs::{CWD, FileType, Mode, mknodat};
use serde_json::Value;
use support::{AgentProfile, World};

const SHIPPED: [&str; 5] = ["claude", "claude-session", "codex", "codex-session", "pi"];

fn entries(world: &World) -> Vec<Value> {
    let list = world.user(&["agent", "list", "--json"]).ok().json();
    list["agents"].as_array().unwrap().clone()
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

    let all = entries(&world);
    let one = |name: &str| all.iter().find(|one| one["name"] == name).unwrap();
    assert!(one("pi")["file"].is_null());
    let file = world.path("~/.config/agents-army/agents/robin.toml");
    assert_eq!(one("robin")["file"], file.display().to_string());
    assert_eq!(one("robin")["cannot"], serde_json::json!(["resume"]));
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
