//! The command `list` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;

use support::{WIDE, World};

// VERIFIES program:output-fits-its-reader
#[test]
fn each_reader_gets_its_form() {
    let world = World::new();
    let empty = world.user(&["list"]).ok();
    assert_eq!(empty.stdout, "");
    assert_eq!(world.sessions(), [] as [serde_json::Value; 0]);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-login", "worker", &shop.dir);

    let list = world.user(&["list"]).ok();
    let lines: Vec<Vec<&str>> = list
        .stdout
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 2, "{list}");
    assert_eq!(lines[0][..3], ["captain-shop", "captain", "user"]);
    assert_eq!(lines[1][..3], ["worker-login", "worker", "captain-shop"]);
    assert!(!list.stdout.contains('\u{1b}'), "{list}");
    assert_eq!(list.stderr, "");

    let has_color = |variables: &[(&str, &str)]| {
        let words = ["agents-army", "list"];
        let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, variables);
        assert_eq!(terminal.wait_for_the_end(), 0);
        let _ = terminal.shows("captain-shop").shows("worker-login");
        terminal.has_color()
    };
    assert!(has_color(&[]));
    assert!(!has_color(&[("NO_COLOR", "1")]));

    let worker = world.session("worker-login");
    assert_eq!(worker["chain"], "captain-shop");
    assert_eq!(worker["agent"], "claude");
    assert_eq!(worker["dir"], shop.dir.display().to_string());
    assert!(worker["scope"].is_null());
}

// VERIFIES sessions:list-shows-the-real-state
#[test]
fn the_options_leave_sessions_out() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let login = shop.worktree("login");
    let _ = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &blog.dir);
    two.end();
    world.wait_for_session("two", "state", "ended");
    let _ = world.user(&["list"]).ok().says("one").says("two");
    let _ = world
        .user(&["list", "--live"])
        .ok()
        .says("one")
        .never_says("two");
    // Each worktree of the project gives the same sessions.
    for dir in [&shop.dir, &login] {
        let words = ["list", "--dir", &dir.display().to_string()];
        let _ = world.user(&words).ok().says("one").never_says("two");
    }
    let _ = world
        .user_in(&blog.dir, &["list", "--dir", "."])
        .ok()
        .says("two");
    let outside = world.path("~/Downloads");
    fs::create_dir_all(&outside).unwrap();
    let words = ["list", "--dir", &outside.display().to_string()];
    let _ = world.user(&words).refused().error_says("Downloads");
}

// VERIFIES service:missing-service-is-named
#[test]
fn each_command_names_a_missing_service() {
    let each = |world: &World, next: &str| {
        for words in [&["list"][..], &["open", "general"], &["agent", "list"]] {
            let output = world.user(words).failed();
            let _ = output.error_says("service").error_says(next);
        }
    };
    each(&World::before_setup(), "agents-army setup");
    let world = World::without_service();
    each(&world, "agents-army service run");

    // A service that ended by force leaves its socket.
    world.start_service();
    world.service.stop();
    each(&world, "agents-army service run");
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_socket_of_no_session_is_no_missing_service() {
    let world = World::new();
    let gone = world.runtime_dir().join("gone.sock").display().to_string();
    let run = world
        .command(&["list"])
        .env("AGENTS_ARMY_SOCKET", &gone)
        .run();
    let _ = run.failed().error_says("gone.sock").never_says("setup");
}
