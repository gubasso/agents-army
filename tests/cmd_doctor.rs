//! The command `doctor config` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixListener;

use rustix::process::{Pid, Signal, kill_process};
use support::World;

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
        let agent = world.path("~/.config/agents-army/agents/robin.toml");
        let agent = agent.display().to_string();
        for (text, stops) in [
            ("[agents]\ndefault = \"robin\"\n", agent.as_str()),
            ("[ranks.worker]\nagent = \"robin\"\n", &agent),
            ("[places]\nterminal = \"robin\"\n", "everything"),
            ("[places]\ndesktop = \"robin\"\n", "everything"),
        ] {
            world.configure(text);
            let json = world.user(&["doctor", "config", "--json"]);
            let json = json.ends_with(78).json();
            let problems = json["problems"].as_array().unwrap();
            assert_eq!(problems.len(), 1, "{text}");
            assert_eq!(problems[0]["line"], 2, "{text}");
            assert_eq!(problems[0]["stops"], stops, "{text}");

            let shown = world.user(&["doctor", "config"]).ends_with(78);
            let says_it = shown.stdout.lines().any(|line| line == NOTHING_NEW);
            assert_eq!(says_it, stops == "everything", "{text}{shown}");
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
