//! The command `list` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;

use support::{AgentProfile, WIDE, World, wait_for};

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

// VERIFIES chain:unknown-session-stands-under-user
#[test]
fn an_agent_of_the_user_shows_as_long_as_it_runs() {
    let world = World::new();
    let shop = world.project("shop");
    let tab = world.in_lark(&shop.dir, &["claude"]);
    let agent = world.agent_on(tab.main());
    let name = world.unknown_session(&shop.dir);
    let session = world.session(&name);
    assert_eq!(session["superior"], "user");
    assert_eq!(session["agent"], "claude");
    assert_eq!(session["chain"], name);
    // Its events tell what it does, as in a session.
    agent.start_turn("Look at the cart.");
    world.wait_for_session(&name, "state", "working");
    agent.end_turn();
    world.wait_for_session(&name, "state", "idle");
    // After the end of a conversation, the process can start another one.
    let _ = agent.run(&["event", "ended"]).ok();
    world.wait_for_session(&name, "state", "unknown");
    let row = world.user(&["list", "--live"]).ok();
    assert!(
        row.stdout.starts_with(&format!("{name}\t-\tuser\t")),
        "{row}"
    );

    // Another one of the project has another name.
    let second = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    wait_for("second agent", || {
        (world.sessions().len() == 2).then_some(())
    });
    let mut names = world.session_names();
    names.dedup();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&name));
    second.end();
    second.wait_for_the_end();
    assert_eq!(world.session_names(), [name]);
    let blog = world.project("blog");
    let words = ["list", "--dir", &blog.dir.display().to_string()];
    assert_eq!(world.user(&words).ok().stdout, "");
    agent.end();
    agent.wait_for_the_end();
    assert_eq!(world.session_names(), [] as [String; 0]);
}

// VERIFIES sessions:session-has-its-own-name
#[test]
fn an_agent_of_the_user_has_the_name_of_its_folder() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    // The files of git stand apart from this checkout.
    let apart = world.path("~/Projects/apart");
    let git = format!("--separate-git-dir={}", world.path("~/vault.git").display());
    let folder = apart.display().to_string();
    shop.git(&["clone", "--quiet", &git, ".", &folder]);
    let outside = world.path("~/Downloads");
    fs::create_dir_all(&outside).unwrap();
    for (dir, name) in [
        (&login, "agent-shop"),
        (&shop.dir, "agent-shop-2"),
        (&apart, "agent-apart"),
        (&outside, "agent-downloads"),
    ] {
        let _ = world.agent_on(world.in_lark(dir, &["claude"]).main());
        assert_eq!(world.unknown_session(dir), name);
    }
}

// VERIFIES chain:unknown-session-stands-under-user
#[test]
fn of_two_agents_one_inside_the_other_only_the_outer_one_shows() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = AgentProfile::new("robin").without_its_settings();
    world.install_agent(&agent);
    let outer = AgentProfile::new("heron").without_its_settings();
    world.install_agent(&outer);
    // The outer program is a script, and the inner agent is its child.
    world.install_shell_program("heron", "robin\ntrue\n");
    let tab = world.in_lark(&shop.dir, &["heron"]);
    let inner = world.agent_on(tab.main());
    assert_eq!(inner.program(), "robin");
    let name = world.unknown_session(&shop.dir);
    assert_eq!(world.session(&name)["agent"], "heron");
    assert_eq!(world.session_names(), [name]);
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn the_conversation_tells_which_profile_an_agent_has() {
    let world = World::new();
    let shop = world.project("shop");
    let heron = AgentProfile::new("heron");
    world.install_agent(&heron);
    let finch = AgentProfile::new("finch").process(&["heron"]);
    world.install_agent(&finch);
    // `ibis` finds each conversation of `heron` too.
    let ibis = AgentProfile::new("ibis").process(&["heron"]);
    world.install_agent(&ibis);
    let files = |name: &str| format!("~/.{name}/sessions/{{conversation}}.jsonl");
    let text = ibis.toml().replace(&files("ibis"), &files("heron"));
    assert_ne!(text, ibis.toml());
    world.write("~/.config/agents-army/agents/ibis.toml", &text);
    world.configure("[agents]\ndefault = \"finch\"\n");

    let agent = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let name = world.unknown_session(&shop.dir);
    agent.start_turn("Hello.");
    agent.end_turn();
    world.wait_for_session(&name, "agent", "heron");
    // Of the two that find it, the default one counts.
    world.configure("[agents]\ndefault = \"ibis\"\n");
    assert_eq!(world.session(&name)["agent"], "ibis");
    fs::remove_dir_all(world.path("~/.heron/sessions")).unwrap();
    world.configure("[agents]\ndefault = \"finch\"\n");
    assert_eq!(world.session(&name)["agent"], "finch");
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
