//! The command `list` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use support::{AgentProfile, WIDE, Wait, World, never_within, wait_for};

// VERIFIES program:output-fits-its-reader
#[test]
fn each_reader_gets_its_form() {
    let world = World::new();
    let empty = world.user(&["list"]).ok();
    assert_eq!(empty.stdout, "");
    assert_eq!(world.soldiers(), [] as [serde_json::Value; 0]);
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
    let top = "captain-shop";
    assert_eq!(lines[0][..4], [top, "captain", "user", top]);
    assert_eq!(lines[1][..4], ["worker-login", "worker", top, top]);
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
    assert!(!has_color(&[("TERM", "")]));
    assert!(!has_color(&[("TERM", "dumb"), ("LC_ALL", "C")]));

    let worker = world.soldier("worker-login");
    assert_eq!(worker["chain"], "captain-shop");
    assert_eq!(worker["agent"], "claude");
    assert_eq!(worker["dir"], shop.dir.display().to_string());
    assert!(worker["scope"].is_null());
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn the_options_leave_soldiers_out() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let login = shop.worktree("login");
    let _ = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &blog.dir);
    two.end();
    world.wait_for_soldier("two", "state", "ended");
    let _ = world.user(&["list"]).ok().says("one").says("two");
    let _ = world
        .user(&["list", "--live"])
        .ok()
        .says("one")
        .never_says("two");
    // Each worktree of the project gives the same soldiers.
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

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn the_soldiers_of_one_chain_stand_together() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let two = world.open("two", "captain", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let name = world.unknown_soldier(&shop.dir);
    let _ = world.open_under(&two, "of-two", "worker", &shop.dir);
    let _ = world.open_under(&one, "of-one", "worker", &shop.dir);
    let names = ["one", "of-one", "two", "of-two", &name];
    assert_eq!(world.soldier_names(), names);

    assert_eq!(world.soldier("one")["conversation"], one.conversation());
    by_hand.start_turn("Look here.");
    world.wait_for_soldier(&name, "conversation", &by_hand.conversation());
}

/// A shorter context tells of no turn, so the state after it is the one from before.
// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn the_last_event_of_an_agent_by_hand_stays_over_a_start_of_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let name = world.unknown_soldier(&shop.dir);
    by_hand.start_turn("Count the shelves.");
    world.wait_for_soldier(&name, "state", "working");
    world.service.stop();
    world.start_service();
    let name = world.unknown_soldier(&shop.dir);
    assert_eq!(world.soldier(&name)["state"], "unknown");
    by_hand.compact();
    world.wait_for_soldier(&name, "state", "working");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn a_soldier_whose_agent_does_not_run_yet_is_not_live() {
    let world = World::new();
    let shop = world.project("shop");
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--name=late"];
    let call = world.command(&words).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    let soldier = world.soldier("late");
    assert_eq!(soldier["state"], "starting");
    assert!(soldier["conversation"].is_null());
    assert_eq!(world.user(&["list", "--live"]).ok().stdout, "");
    opening.go_on();
    let _ = call.wait().ok();
    world.wait_for_soldier("late", "state", "idle");
    let _ = world.user(&["list", "--live"]).ok().says("late");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn a_tab_that_is_no_agent_yet_is_not_live() {
    // The process of a tab runs the program until it becomes the agent. This one runs
    // the program for longer, because it waits for its stdin.
    let still_the_program = &["agents-army", "message", "one", "-"][..];
    for (becomes, is_live) in [(still_the_program, false), (&["sleep", "600"], true)] {
        let world = World::new();
        let shop = world.project("shop");
        let _opening = world.hold_the_next_opening(true);
        let words = ["open", "worker", "--name=late"];
        let _call = world.command(&words).dir(&shop.dir).start();
        let folder = world.state_dir().join("soldiers");
        let id = wait_for("the soldier", || {
            let own = fs::read_dir(&folder).ok()?.next()?.unwrap();
            own.file_name().into_string().ok()
        });
        let socket = world.runtime_dir().join("soldiers/late/sock");
        wait_for("its socket", || socket.exists().then_some(()));
        let words = [&["agents-army", "start", &id, "--"], becomes].concat();
        let own = [("AGENTS_ARMY_SOCKET", socket.to_str().unwrap())];
        let tab = world.in_terminal_with(&words, &shop.dir, WIDE, &own);
        // The service knows the process of the tab now.
        let record = folder.join(&id).join("soldier.json");
        wait_for("the process of the tab", || {
            let text = fs::read(&record).ok()?;
            let record: serde_json::Value = serde_json::from_slice(&text).ok()?;
            record["first"]["pid"].is_number().then_some(())
        });
        if is_live {
            wait_for("the program in the tab", || {
                let shown = world.user(&["list", "--live"]).ok().stdout;
                shown.contains("late").then_some(())
            });
        } else {
            assert_eq!(world.user(&["list", "--live"]).ok().stdout, "");
        }
        // The start succeeded with the command of the agent.
        let state = if is_live { "working" } else { "starting" };
        assert_eq!(world.soldier("late")["state"], state);
        assert_eq!(tab.end(), None, "{}", tab.screen());
    }
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
fn an_agent_of_the_user_shows_as_long_as_it_runs() {
    let world = World::new();
    let shop = world.project("shop");
    let tab = world.in_lark(&shop.dir, &["claude"]);
    let agent = world.agent_on(tab.main());
    // Before its first turn, two profiles fit the agent.
    agent.start_turn("Hello.");
    agent.end_turn();
    let name = world.unknown_soldier(&shop.dir);
    let soldier = world.soldier(&name);
    assert_eq!(soldier["superior"], "user");
    assert_eq!(soldier["agent"], "claude");
    assert_eq!(soldier["chain"], name);
    // Its events tell what it does, as in a soldier.
    agent.start_turn("Look at the cart.");
    world.wait_for_soldier(&name, "state", "working");
    agent.end_turn();
    world.wait_for_soldier(&name, "state", "idle");
    // After the end of a conversation, the process can start another one.
    let _ = agent.run(&["event", "ended"]).ok();
    world.wait_for_soldier(&name, "state", "unknown");
    let row = world.user(&["list", "--live"]).ok();
    assert!(
        row.stdout
            .starts_with(&format!("{name}\t-\tuser\t{name}\t")),
        "{row}"
    );

    // Another one of the project has another name.
    let second = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    wait_for("second agent", || {
        (world.soldiers().len() == 2).then_some(())
    });
    let mut names = world.soldier_names();
    names.dedup();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&name));
    second.end();
    second.wait_for_the_end();
    assert_eq!(world.soldier_names(), [name]);
    let blog = world.project("blog");
    let words = ["list", "--dir", &blog.dir.display().to_string()];
    assert_eq!(world.user(&words).ok().stdout, "");
    agent.end();
    agent.wait_for_the_end();
    assert_eq!(world.soldier_names(), [] as [String; 0]);
}

// VERIFIES soldiers:soldier-has-its-own-name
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
        assert_eq!(world.unknown_soldier(dir), name);
    }
}

// VERIFIES chain:unknown-soldier-stands-under-user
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
    let name = world.unknown_soldier(&shop.dir);
    assert_eq!(world.soldier(&name)["agent"], "heron");
    assert_eq!(world.soldier_names(), [name]);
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

    let agent = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let name = world.unknown_soldier(&shop.dir);
    agent.start_turn("Hello.");
    agent.end_turn();
    world.wait_for_soldier(&name, "agent", "heron");
    // Two of them find it, and the default agent chooses none.
    world.configure("[agents]\ndefault = \"finch\"\n");
    world.write("~/.config/agents-army/agents/ibis.toml", &text);
    assert_eq!(world.soldier(&name)["agent"], "unknown");
    world.install_agent(&ibis);
    assert_eq!(world.soldier(&name)["agent"], "heron");
    fs::remove_dir_all(world.path("~/.heron/sessions")).unwrap();
    assert_eq!(world.soldier(&name)["agent"], "unknown");
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn an_agent_stays_known_until_its_process_ends() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("heron"));
    let agent = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let name = world.unknown_soldier(&shop.dir);
    let agent_of = |name: &str| world.soldier(name)["agent"].clone();
    assert_eq!(agent_of(&name), "heron");
    fs::remove_file(world.path("~/.config/agents-army/agents/heron.toml")).unwrap();
    assert_eq!(agent_of(&name), "heron");
    world.service.crash();
    let list = || world.user(&["list", "--json"]);
    wait_for("the service", || (list().code == 0).then_some(()));
    assert_eq!(agent_of(&name), "heron");
    // Another one of the same program is nobody that the service saw.
    let other = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    assert_eq!(world.soldier_names(), [name]);
    other.end();
    agent.end();
    agent.wait_for_the_end();
    assert_eq!(world.soldier_names(), [] as [String; 0]);
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_soldier_stops_only_itself() {
    let world = World::new();
    let shop = world.project("shop");
    for name in ["one", "two", "three"] {
        let _ = world.open(name, "worker", &shop.dir);
    }
    world.service.stop();
    let folder = world.state_dir().join("soldiers");
    let mut damaged = Vec::new();
    for record in fs::read_dir(folder).unwrap() {
        let file = record.unwrap().path().join("soldier.json");
        let text = fs::read(&file).unwrap();
        let mut record: serde_json::Value = serde_json::from_slice(&text).unwrap();
        let name = record["name"].as_str().unwrap().to_owned();
        match &*name {
            "one" => assert!(record.as_object_mut().unwrap().remove("profile").is_some()),
            "two" => record["name"] = "two--2".into(),
            _ => continue,
        }
        fs::write(&file, record.to_string()).unwrap();
        damaged.push((file, record.to_string()));
    }
    assert_eq!(damaged.len(), 2);
    world.start_service();
    let soldiers = world.soldiers();
    let ranked = soldiers.iter().filter(|one| !one["rank"].is_null());
    let names: Vec<_> = ranked.map(|one| &one["name"]).collect();
    assert_eq!(names, ["three"]);
    let log = fs::read_to_string(world.state_dir().join("log/service.log")).unwrap();
    for (file, text) in damaged {
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        let place = file.strip_prefix(world.state_dir()).unwrap();
        assert!(log.contains(&place.display().to_string()), "{log}");
    }
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_list_of_the_agents_stays_as_it_is() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("heron"));
    let _agent = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let name = world.unknown_soldier(&shop.dir);
    let file = world.state_dir().join("agents.json");
    let text = fs::read_to_string(&file).unwrap();
    let damaged = &text[..text.len() / 2];
    world.service.stop();
    fs::write(&file, damaged).unwrap();
    world.start_service();
    assert_eq!(world.soldier(&name)["agent"], "heron");
    assert_eq!(fs::read_to_string(&file).unwrap(), damaged);
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_conversation_behind_a_link_does_not_count() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_agent(&AgentProfile::new("heron"));
    world.install_agent(&AgentProfile::new("finch").process(&["heron"]));
    world.configure("[agents]\ndefault = \"finch\"\n");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let name = world.unknown_soldier(&shop.dir);
    agent.start_turn("Hello.");
    agent.end_turn();
    world.wait_for_soldier(&name, "agent", "heron");
    let file = format!("~/.heron/sessions/{}.jsonl", agent.conversation());
    let (file, real) = (world.path(&file), world.path("~/real.jsonl"));
    fs::rename(&file, &real).unwrap();
    std::os::unix::fs::symlink(&real, &file).unwrap();
    // Neither of the two finds it now.
    assert_eq!(world.soldier(&name)["agent"], "unknown");
    fs::rename(&real, &file).unwrap();
    assert_eq!(world.soldier(&name)["agent"], "heron");
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn an_agent_of_the_user_has_the_id_of_the_one_entry_with_its_profile() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    agent.wait_until_idle();
    // Before its first turn, two profiles fit the agent.
    let name = world.unknown_soldier(&shop.dir);
    assert_eq!(world.soldier(&name)["agent"], "unknown");
    agent.start_turn("Hello.");
    agent.end_turn();
    let text = |entries: &[&str], default: &str| {
        let entries = entries.iter().map(|id| {
            format!("[[agents.list]]\nid = \"{id}\"\ncommand = [\"env\", \"claude\"]\nprofile = \"claude\"\n")
        });
        format!(
            "[agents]\ndefault = \"{default}\"\n{}",
            entries.collect::<String>()
        )
    };
    let pi = "[[agents.list]]\nid = \"pi\"\ncommand = [\"pi\"]\n";
    for (text, id) in [
        (text(&["one"], "one"), "one"),
        (text(&["one"], "pi") + pi, "one"),
        // Nothing tells which of the two started it, the default agent included.
        (text(&["one", "two"], "two"), "claude"),
        // No entry has the profile.
        (text(&[], "pi") + pi, "claude"),
    ] {
        world.write("~/.config/agents-army/config.toml", &text);
        assert_eq!(world.soldier(&name)["agent"], id, "{text}");
    }
}

// VERIFIES service:missing-service-is-named
#[test]
fn each_command_names_a_missing_service() {
    // This limit finds two waits, with 18 seconds, and leaves room for a busy computer.
    // The line of the command names its wait, and not the time of the whole command. The
    // tests in `tests/acceptance/service.rs` hold the promise of ten seconds more closely.
    const LONGEST: Duration = Duration::from_secs(17);
    // Each one waits for the service, so they run side by side.
    let all = |cases: &[(&World, &str)]| {
        let start = Instant::now();
        let mut runs = Vec::new();
        for (world, next) in cases {
            for words in [&["list"][..], &["open", "general"], &["agent", "list"]] {
                runs.push((world.command(words).start(), *next));
            }
        }
        for (run, next) in runs {
            let output = run.wait().ends_with(1);
            assert!(start.elapsed() < LONGEST, "{output}");
            assert!(output.longest_wait() < 10, "{output}");
            let _ = output.error_says("service does not run").error_says(next);
        }
    };
    let [new, alone, stopped] = [
        World::before_setup(),
        World::without_service(),
        World::without_service(),
    ];
    alone.without_systemd();
    // A service that ended by force leaves its socket.
    stopped.start_service();
    stopped.service.stop();
    all(&[
        (&new, "agents-army setup"),
        (&alone, "agents-army service run"),
        (&stopped, "agents-army service restart"),
    ]);
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_call_with_the_socket_of_no_soldier_is_one_of_the_user() {
    let world = World::new();
    let gone = world.runtime_dir().join("gone.sock").display().to_string();
    let run = world
        .command(&["list"])
        .env("AGENTS_ARMY_SOCKET", &gone)
        .run();
    assert_eq!(run.ok().stdout, "");
}

/// The soldier leaves the records, and its agent runs on.
fn lose_the_only_record(world: &World) {
    let folder = world.state_dir().join("soldiers");
    let all: Vec<_> = fs::read_dir(folder).unwrap().collect();
    let [Ok(record)] = &all[..] else {
        panic!("not one record: {all:?}");
    };
    fs::remove_dir_all(record.path()).unwrap();
}

fn has_an_unknown_soldier(world: &World, dir: &Path) -> bool {
    let all = world.soldiers();
    let mut own = all
        .iter()
        .filter(|one| one["dir"] == *dir.to_string_lossy());
    own.any(|one| one["rank"].is_null())
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
fn an_agent_that_outlives_its_soldier_stands_under_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    assert!(!has_an_unknown_soldier(&world, &shop.dir));
    lose_the_only_record(&world);
    let is_there = |when: &str| {
        let all = world.soldiers();
        assert_eq!(all.len(), 1, "{when}: {all:?}");
        assert_eq!(all[0]["name"], "agent-shop", "{when}");
        assert_eq!(all[0]["rank"], serde_json::Value::Null, "{when}");
        assert_eq!(all[0]["superior"], "user", "{when}");
    };
    is_there("after the loss");
    let own = agent.run(&["list", "--json"]).ok().json();
    assert_eq!(own["soldiers"][0]["name"], "agent-shop");
    world.service.crash();
    world.service.wait_until_ready();
    is_there("after a start of the service");
    // It works on as each other agent with no rank.
    agent.start_turn("Go on.");
    world.wait_for_soldier("agent-shop", "state", "working");
    agent.wait_for_the_user(Wait::Permission);
    let _ = world.wait_for_item("stuck", Some("agent-shop"));
    agent.end();
    agent.wait_for_the_end();
    assert_eq!(world.soldiers(), [] as [serde_json::Value; 0]);
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
fn an_agent_of_another_service_stands_under_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    let other = world.path("~/other/soldiers/far/sock");
    let socket = format!("AGENTS_ARMY_SOCKET={}", other.display());
    let tab = world.in_lark(&shop.dir, &["env", &socket, "claude"]);
    let agent = world.agent_on(tab.main());
    let name = world.unknown_soldier(&shop.dir);
    assert_eq!(world.soldier(&name)["superior"], "user");
    // It works as each other agent with no rank.
    let words = ["env", "-u", "AGENTS_ARMY_SOCKET", "agents-army"];
    let event = ["event", "needs_user"];
    let _ = agent.run_program(&[&words[..], &event].concat()).ok();
    let _ = world.wait_for_item("stuck", Some(&name));
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
fn a_soldier_that_opens_is_never_an_unknown_one() {
    let world = World::new();
    let shop = world.project("shop");
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--new", "--name", "late"];
    let mut call = world.command(&words).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    assert!(!has_an_unknown_soldier(&world, &shop.dir));
    opening.go_on();
    while call.runs() {
        assert!(!has_an_unknown_soldier(&world, &shop.dir));
    }
    let _ = call.wait().ok();
    assert!(!has_an_unknown_soldier(&world, &shop.dir));
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
fn a_soldier_whose_agent_lost_its_variable_stays_the_soldier() {
    let world = World::new();
    // The program that starts the agent takes the variable away from it.
    world.install_shell_program("bare", "env -u AGENTS_ARMY_SOCKET claude \"$@\"\n");
    world.enable_agent("claude", &["bare"], "claude");
    let shop = world.project("shop");
    let words = ["open", "worker", "--new", "--name", "one"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let agent = wait_for("the agent", || world.agents().pop());
    assert_eq!(agent.env("AGENTS_ARMY_SOCKET"), None);
    assert_eq!(world.soldier_names(), ["one"]);
    let id = agent.run(&["ask", "Which?", "--context", "Any.", "--open"]);
    let _ = id.ok();
    let all = world.pending();
    let item = all.iter().find(|item| item["kind"] == "decision").unwrap();
    assert_eq!(item["soldier"], "one");
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
fn an_agent_belongs_to_a_soldier_as_long_as_its_parent_runs() {
    let world = World::new();
    let shop = world.project("shop");
    // It ends with the test, also after a failure.
    let work = "touch ~/runs; until [ -e ~/end ] || [ ! -d ~ ]; do sleep 0.05; done\n";
    world.install_shell_program("codex", work);
    let agent = world.open("one", "worker", &shop.dir);
    let start = "(trap '' HUP; codex >/dev/null 2>&1 </dev/null & \
                 until [ -e apart ]; do sleep 0.05; done)";
    let call = agent.start_program(&["sh", "-c", start]);
    wait_for("the second agent", || {
        world.path("~/runs").exists().then_some(())
    });
    assert_eq!(world.soldier_names(), ["one"]);
    // It keeps the variable of the soldier, and has no way up to its agent.
    world.write(&shop.dir.join("apart").display().to_string(), "");
    let _ = call.wait().ok();
    let name = world.unknown_soldier(&shop.dir);
    assert_eq!(world.soldier(&name)["superior"], "user");
    world.write("~/end", "");
    wait_for("its end", || {
        (world.soldier_names() == ["one"]).then_some(())
    });
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_agent_with_no_event_belongs_to_the_soldier_that_started_it() {
    let world = World::new();
    // The agent stands below another program, has no variable, and reports nothing.
    world.install_shell_program("bare", "env -u AGENTS_ARMY_SOCKET claude\n");
    let work = "touch ~/runs; until [ -e ~/end ] || [ ! -d ~ ]; do sleep 0.05; done\n";
    world.install_shell_program("claude", work);
    world.enable_agent("claude", &["bare"], "claude");
    let shop = world.project("shop");
    let words = ["open", "worker", "--new", "--name", "one"];
    let _ = world.user_in(&shop.dir, &words).ok();
    wait_for("the agent", || world.path("~/runs").exists().then_some(()));
    assert_eq!(world.soldier_names(), ["one"]);
    assert_eq!(world.soldier("one")["state"], "working");
    let _ = world.user(&["list", "--live"]).ok().says("one");
    // Nobody saw the agent, so the end of the command that the program started counts.
    world.write("~/end", "");
    world.wait_for_soldier("one", "state", "ended");
    assert_eq!(world.user(&["list", "--live"]).ok().stdout, "");
    assert_eq!(world.soldier_names(), ["one"]);
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_agent_that_nobody_saw_runs_until_its_command_ends() {
    let world = World::new();
    // The agent has none of the names in its profile, and its command goes on after it.
    world.install_agent(&AgentProfile::new("robin").process(&["wren"]));
    world.install_command("tidy-up");
    world.install_shell_program("wrap", "robin \"$@\"\ntidy-up\n");
    world.enable_agent_with("robin", &["wrap"], "robin", &[]);
    let shop = world.project("shop");
    let words = [
        "open", "worker", "--new", "--name", "one", "--agent", "robin",
    ];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("one", "state", "idle");
    world.agent("one").kill();
    let rest = world.running_command("tidy-up");
    never_within(Duration::from_secs(2), "end of the soldier", || {
        (world.soldier("one")["state"] == "ended").then_some(())
    });
    rest.end(0);
    world.wait_for_soldier("one", "state", "ended");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_agent_that_is_killed_ends_its_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let idle = world.open("one", "worker", &shop.dir);
    let busy = world.open("two", "worker", &shop.dir);
    let _other = world.open("three", "worker", &shop.dir);
    busy.start_turn("Go on.");
    world.wait_for_soldier("two", "state", "working");
    idle.kill();
    busy.kill();
    for name in ["one", "two"] {
        world.wait_for_soldier(name, "state", "ended");
    }
    assert_eq!(world.soldier("three")["state"], "idle");
}
