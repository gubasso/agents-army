//! The rules of `docs/specs/SPEC-recovery.md`.

use std::fs;
use std::time::Duration;

use serde_json::Value;

use crate::dashboard::{self, holds_a_time};
use crate::handoff::{check, new, ready, refresh, story, write_story};
use crate::support::{Agent, AgentProfile, BRIEF, Output, World, never_within, wait_for};
use crate::tasks::file_with;

/// The time in which something that must not come has to stay away.
const A_MOMENT: Duration = Duration::from_millis(1000);

/// The first line of the goal of each story, which is the title of its item.
const GOAL: &str = "The screen shows the shop.";

/// Two sentences of each story that these tests write.
const STORY: [&str; 2] = [
    "The old driver breaks at the word heron.",
    "Only a start of the host loads the driver.",
];

/// Add a task that waits for these entries.
#[track_caller]
fn add_task(owner: &Agent, id: &str, waits_for: &[&str]) {
    let mut words = vec![
        "task",
        "add",
        id,
        "--summary",
        "A door.",
        "--order",
        "Build the door.",
        "--done-when",
        "It opens.",
    ];
    for entry in waits_for {
        words.extend(["--waits-for", entry]);
    }
    let _ = owner.run(&words).ok();
}

/// The item of a soldier in the tab for work after a reboot.
fn item(world: &World, soldier: &str) -> Option<Value> {
    let mut items = world.pending().into_iter();
    items.find(|item| item["kind"] == "reboot" && item["soldier"] == soldier)
}

/// Wait until the tab for work after a reboot offers a soldier.
#[track_caller]
fn offered(world: &World, soldier: &str) -> Value {
    wait_for(&format!("offer of {soldier}"), || {
        item(world, soldier).filter(|item| item["box"] == "inbox")
    })
}

/// The names of the soldiers whose agent runs, in the order of the alphabet.
fn running(world: &World) -> Vec<String> {
    let mut names: Vec<String> = world
        .agents()
        .iter()
        .filter_map(|agent| agent.soldier().map(str::to_owned))
        .collect();
    names.sort();
    names
}

/// Wait until exactly these soldiers run, and no other one follows.
#[track_caller]
fn only_these_run(world: &World, names: &[&str]) {
    for name in names {
        world.wait_for_soldier(name, "state", "idle");
    }
    never_within(A_MOMENT, "another soldier", || {
        let running = running(world);
        (running != names).then_some(running)
    });
}

/// The words of the line that starts with these words, with any space between.
#[track_caller]
fn line(output: &Output, start: &str) -> Vec<String> {
    let start: Vec<&str> = start.split(' ').collect();
    let lines = output.stdout.lines();
    let mut lines = lines.map(|line| {
        let words = line.split_whitespace();
        let words = words.map(|word| word.trim_end_matches([':', ',']).to_owned());
        words.collect::<Vec<_>>()
    });
    lines
        .find(|words| words.len() >= start.len() && words.iter().zip(&start).all(|(a, b)| a == b))
        .unwrap_or_else(|| panic!("no line `{start:?}` in {output}"))
}

// VERIFIES recovery:restart-is-detected
#[test]
#[ignore = "The program notices a restart of the host: needs `agents-army recover`, `agents-army handoff`, the item for work after a reboot, and the dashboard"]
fn restart_is_detected() {
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let nothing = world.user(&["recover", "--list"]).ok();
    assert_eq!(nothing.stdout, "");
    add_task(&captain, "try-the-kernel", &["reboot"]);
    let id = ready(&worker, "reboot");
    // This one lacks its story, so it passed no check.
    let open = new(&captain, "reboot");
    let _ = check(&captain, &open).refused();

    let ready_tasks = |world: &World| {
        let words = ["task", "ready", "--json", "--owner", "captain-shop"];
        world.user(&words).ok().json()["no_track"].clone()
    };
    // One line for each item: the id, the state, the soldier, and the title.
    let lists = |world: &World, state: &str| {
        let output = world.user(&["recover", "--list"]).ok();
        let lines: Vec<&str> = output.stdout.lines().collect();
        assert_eq!(lines.len(), 1, "{output}");
        let parts: Vec<&str> = lines[0].split('\t').collect();
        assert_eq!(parts, [&*id, state, "worker-shop", GOAL], "{output}");
        let item = item(world, "worker-shop").unwrap();
        assert_eq!(item["id"], *id);
        assert_eq!(item["title"], GOAL);
    };
    let waits = |world: &World| {
        assert_eq!(item(world, "worker-shop").unwrap()["box"], "sent");
        assert_eq!(ready_tasks(world), serde_json::json!([]));
        lists(world, "waiting");
    };
    waits(&world);
    // The service alone started again, and the host did not.
    world.service.crash();
    world.service.wait_until_ready();
    waits(&world);

    // The handoff stays ready after one more restart.
    for _ in 0..2 {
        world.restart_the_host();
        let _ = offered(&world, "worker-shop");
        assert_eq!(item(&world, "captain-shop"), None);
        assert_eq!(ready_tasks(&world), serde_json::json!(["try-the-kernel"]));
        lists(&world, "ready");
    }
    let inbox = dashboard::open(&world, &["--tab", "reboot"]);
    inbox.shows("worker-shop").shows(STORY[0]);
    dashboard::leave(&inbox);
}

// VERIFIES recovery:user-starts-the-recovery
#[test]
#[ignore = "Soldiers come back when the user says so: needs `agents-army resume`, `agents-army recover`, `agents-army handoff`, the item for work after a reboot, and the dashboard"]
fn user_starts_the_recovery() {
    let mut world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let other = world.open_under(&general, "captain-blog", "captain", &blog.dir);
    let _ = world.open_under(&other, "worker-blog", "worker", &blog.dir);
    let _ = ready(&worker, "reboot");
    let chain = ["captain-shop", "general", "worker-shop"];

    world.restart_the_host();
    only_these_run(&world, &[]);
    let _ = world.user(&["recover"]).ok();
    only_these_run(&world, &chain);

    // The same with one key.
    world.restart_the_host();
    let inbox = dashboard::open(&world, &["--tab", "reboot"]);
    inbox.shows("worker-shop");
    only_these_run(&world, &[]);
    inbox.keys("b");
    only_these_run(&world, &chain);
    dashboard::leave(&inbox);

    // Two handoffs are ready, and the user names one owner.
    let _ = world.user(&["resume", "captain-blog"]).ok();
    world.wait_for_soldier("captain-blog", "state", "idle");
    let _ = ready(&world.agent("captain-blog"), "reboot");
    world.restart_the_host();
    let _ = world.user(&["recover", "captain-blog"]).ok();
    only_these_run(&world, &["captain-blog", "general"]);
    assert!(item(&world, "worker-shop").is_some());
    // A soldier starts no recovery.
    let _ = world.agent("captain-blog").run(&["recover"]).refused();
    only_these_run(&world, &["captain-blog", "general"]);
}

// VERIFIES recovery:user-starts-the-recovery
#[test]
#[ignore = "Soldiers come back when the user says so: needs `agents-army prune`, `agents-army recover`, `agents-army handoff`, and the item for work after a reboot"]
fn archived_soldiers_come_back() {
    let mut world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let other = world.open_under(&captain, "worker-idle", "worker", &shop.dir);
    let _ = ready(&worker, "reboot");
    // The owner goes first, so that it keeps its superior.
    for (name, agent) in [
        ("worker-idle", &other),
        ("worker-shop", &worker),
        ("captain-shop", &captain),
    ] {
        agent.kill();
        world.wait_for_soldier(name, "state", "ended");
        let _ = world.user(&["prune"]).ok().says(name);
    }

    world.restart_the_host();
    let _ = offered(&world, "worker-shop");
    let _ = world.user(&["recover"]).ok();
    only_these_run(&world, &["captain-shop", "general", "worker-shop"]);
    let _ = world.agent("worker-shop").wait_for_message(STORY[0]);
    let soldier = world.soldier("worker-shop");
    assert_eq!(soldier["superior"], "captain-shop");
}

// VERIFIES recovery:superior-comes-first
#[test]
#[ignore = "A superior comes back before its subordinates: needs `agents-army recover` and `agents-army handoff`"]
fn superior_comes_first() {
    let mut world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let login = shop.worktree("login");
    let worker = world.open_under(&captain, "worker-shop", "worker", &login);
    let other = world.open_under(&general, "captain-blog", "captain", &blog.dir);
    let second = world.open_under(&other, "worker-blog", "worker", &blog.dir);
    let _ = ready(&worker, "reboot");
    let _ = ready(&second, "reboot");
    world.restart_the_host();
    fs::remove_dir_all(&shop.dir).unwrap();

    let output = world.user(&["recover"]).ends_with(1);
    let failed = line(&output, "failed captain-shop");
    assert!(failed.len() > 2, "no cause in {output}");
    let _ = line(&output, "skipped worker-shop");
    let _ = line(&output, "resumed captain-blog");
    let _ = line(&output, "resumed worker-blog");
    only_these_run(&world, &["captain-blog", "general", "worker-blog"]);

    // The agents stand in the order of their starts.
    let agents = world.agents();
    let order: Vec<&str> = agents.iter().filter_map(Agent::soldier).collect();
    assert_eq!(order, ["general", "captain-blog", "worker-blog"]);
    mistake_stops_only_what_needs_it();
}

/// Only a mistake that stops each opening stops the whole recovery.
#[track_caller]
fn mistake_stops_only_what_needs_it() {
    const RULE: &str = "~/.config/agents-army/rules/mine.toml";
    let mut world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    world.install_agent(&AgentProfile::new("robin"));
    world.configure("[ranks.worker]\nagent = \"robin\"\n");
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let other = world.open("captain-blog", "captain", &blog.dir);
    let _ = ready(&worker, "reboot");
    let _ = ready(&other, "reboot");
    world.restart_the_host();

    for mistake in [
        "[run]\njobs = \"many\"\n",
        "[places]\nterminal = \"nowhere\"\n",
        "[places]\ndesktop = \"nowhere\"\n",
    ] {
        world.configure(mistake);
        let _ = world.user(&["recover"]).ends_with(78);
        only_these_run(&world, &[]);
    }
    world.configure("");
    world.write(RULE, "[mine]\nrank = [\"worker\"]\ntext = \"Rest.\"\n");
    let _ = world.user(&["recover"]).ends_with(78);
    only_these_run(&world, &[]);
    world.write(RULE, "");

    // The entry of one soldier is gone.
    world.configure("");
    world.disable_agent("robin");
    let output = world.user(&["recover"]).ends_with(1);
    let failed = line(&output, "failed worker-shop");
    assert!(failed.len() > 2, "no cause in {output}");
    let _ = output.clone().says("robin").says("agents.list");
    let _ = line(&output, "resumed captain-shop");
    let _ = line(&output, "resumed captain-blog");
    only_these_run(&world, &["captain-blog", "captain-shop"]);

    world.enable_agent("robin", &["robin"], "robin");
    // Each soldier keeps its agent, so this key stops none of them.
    world.configure("[ranks.worker]\nagent = \"nowhere\"\n");
    let _ = world.user(&["recover"]).ok();
    only_these_run(&world, &["captain-blog", "captain-shop", "worker-shop"]);
    assert_eq!(world.agent("worker-shop").program(), "robin");
}

// VERIFIES recovery:owner-continues-from-the-handoff
#[test]
#[ignore = "The owner continues from its handoff: needs `agents-army handoff` and `agents-army recover`"]
fn owner_continues_from_the_handoff() {
    let mut world = World::new();
    world.install_command_that_ends("try-the-driver", 0);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = new(&captain, "reboot");
    let check_part = "Run `try-the-driver --screen`. It ends with 0.";
    let text = story("reboot", &[("## Check", Some(check_part))]);
    let _ = write_story(&captain, &id, &text).ok();
    shop.commit("early.rs", "fn early() {}\n");
    let _ = check(&captain, &id).ok();
    shop.commit("late.rs", "fn late() {}\n");
    let commit = shop.git(&["rev-parse", "--short=7", "HEAD"]);
    let before = captain.messages().len();

    world.restart_the_host();
    let _ = world.user(&["recover"]).ok();
    let owner = world.agent("captain-shop");
    // The conversation also holds the messages from before the restart.
    let first = wait_for("the handoff", || owner.messages().get(before).cloned());
    for part in [STORY[0], STORY[1], check_part] {
        assert!(first.contains(part), "no `{part}` in {first}");
    }
    let shown = owner.run(&["handoff", "show"]).ok().stdout;
    for text in [&first, &shown] {
        let named = text.contains(&commit) || text.contains("Change late.rs");
        assert!(named, "no `{commit}` in {text}");
        assert!(!text.contains("Change early.rs"), "{text}");
    }

    // The program leaves the check to the owner.
    world.wait_for_soldier("captain-shop", "state", "idle");
    never_within(A_MOMENT, "a check by the program", || {
        (!world.command_starts("try-the-driver").is_empty()).then_some(())
    });
    let _ = owner.run_program(&["try-the-driver", "--screen"]).ok();
    let words = ["handoff", "log", "--id", &id, "The driver works."];
    let _ = owner.run(&words).ok();
    let _ = owner
        .run(&["handoff", "show", &id, "--file", "log.md"])
        .ok()
        .says("The driver works.");
}

// VERIFIES recovery:owner-continues-from-the-handoff
#[test]
#[ignore = "The owner continues from its handoff: needs `agents-army refresh`, `agents-army recover`, and `agents-army handoff`"]
fn an_owner_that_refreshes_keeps_its_handoff() {
    const PAGE: &str = "The page is green.";
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = ready(&captain, "reboot");
    world.restart_the_host();
    let _ = world.user(&["recover"]).ok();
    let owner = world.agent("captain-shop");
    let _ = owner.wait_for_message(STORY[1]);
    world.wait_for_soldier("captain-shop", "state", "idle");

    owner.start_turn("Go on in a fresh context.");
    let id = new(&owner, "refresh");
    let text = story("refresh", &[("## Findings", Some(PAGE))]);
    let _ = write_story(&owner, &id, &text).ok();
    let next = refresh(&world, "captain-shop", &owner);
    let first = next.first_message();
    let place = |text: &str| {
        let place = first.find(text);
        place.unwrap_or_else(|| panic!("no `{text}` in {first}"))
    };
    assert!(place(PAGE) < place(STORY[1]), "{first}");
}

// VERIFIES recovery:owner-continues-from-the-handoff
#[test]
#[ignore = "The owner continues from its handoff: needs `agents-army recover` and `agents-army handoff`"]
fn an_owner_with_no_known_conversation_continues() {
    let mut world = World::new();
    // This agent never gives the id of its conversation.
    world.install_agent(&AgentProfile::new("robin").without("fields.conversation"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = ["open", "worker", &dir, "--new", "--name", "worker-robin"];
    let words = [&words[..], &["--agent", "robin", "--brief", "-"]].concat();
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let worker = world.agent("worker-robin");
    worker.wait_until_idle();
    assert_eq!(world.soldier("worker-robin")["conversation"], Value::Null);
    let text = story("reboot", &[]);
    let id = new(&worker, "reboot");
    let _ = write_story(&worker, &id, &text).ok();
    let _ = check(&worker, &id).ok();
    let earlier = worker.conversation();

    world.restart_the_host();
    let _ = world.user(&["recover"]).ok();
    let owner = world.agent("worker-robin");
    let first = owner.first_message();
    for part in STORY {
        assert!(first.contains(part), "no `{part}` in {first}");
    }
    assert_ne!(owner.conversation(), earlier);
}

// VERIFIES recovery:superior-learns-only-its-part
#[test]
#[ignore = "A superior learns only who comes back below it: needs `agents-army recover` and `agents-army handoff`"]
fn superior_learns_only_its_part() {
    let mut world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = world.open_under(&general, "captain-blog", "captain", &blog.dir);
    let _ = ready(&worker, "reboot");
    let before = [&general, &captain].map(|agent| agent.messages().len());

    world.restart_the_host();
    let _ = world.user(&["recover"]).ok();
    for (name, before) in ["general", "captain-shop"].into_iter().zip(before) {
        let agent = world.agent(name);
        let first = wait_for("news of the recovery", || {
            agent.messages().get(before).cloned()
        });
        assert!(first.contains("worker-shop"), "{first}");
        world.wait_for_soldier(name, "state", "idle");
        let all = agent.messages().split_off(before).join("\n");
        assert!(!all.contains("captain-blog"), "{all}");
        if name == "general" {
            // The captain comes back below it, too.
            assert!(first.contains("captain-shop"), "{first}");
        }
        for sentence in STORY {
            assert!(!all.contains(sentence), "{all}");
        }
    }
}

// VERIFIES recovery:running-owner-gets-a-message
#[test]
#[ignore = "An owner that runs already gets a message: needs `agents-army resume`, `agents-army recover`, and `agents-army handoff`"]
fn running_owner_gets_a_message() {
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let conversation = captain.conversation();
    let _ = ready(&captain, "reboot");

    world.restart_the_host();
    let _ = world.user(&["resume", "captain-shop"]).ok();
    world.wait_for_soldier("captain-shop", "state", "idle");
    let owner = world.agent("captain-shop");
    let count = || owner.messages().join("\n").matches(STORY[0]).count();
    // The resume gave it the handoff, so the recovery gives no second one.
    let _ = owner.wait_for_message(STORY[0]);
    assert_eq!(count(), 1);
    let output = world.user(&["recover"]).ok();
    let _ = line(&output, "running captain-shop");
    never_within(A_MOMENT, "another start or message", || {
        (world.agents().len() != 1 || count() != 1).then_some(())
    });
    assert_eq!(world.agent("captain-shop").pid(), owner.pid());
    assert_eq!(owner.conversation(), conversation);
}

// VERIFIES recovery:unplanned-restart-is-offered
#[test]
#[ignore = "Work without a handoff is offered too: needs `agents-army task start`, `agents-army task report`, and the item for work after a reboot"]
fn a_damaged_task_file_hides_no_work() {
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for task in ["add-login", "add-cart"] {
        add_task(&captain, task, &[]);
        let dir = shop.worktree(task).display().to_string();
        let _ = captain.run(&["task", "start", task, "--dir", &dir]).ok();
        world.wait_for_soldier(&format!("worker-{task}"), "state", "idle");
    }
    // The history says that this task is done.
    let report = ["task", "report", "--result", "It opens."];
    let _ = world.agent("worker-add-cart").run(&report).ok();
    let _ = captain.run(&["task", "close", "add-cart"]).ok();
    let file = file_with(&world, "add-login");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text + "\ttasks: [\n").unwrap();

    world.restart_the_host();
    let item = offered(&world, "worker-add-login");
    let title = item["title"].as_str().unwrap();
    assert!(title.starts_with("add-login: "), "{item}");
    assert!(title.contains("tasks.yaml"), "{item}");
    never_within(A_MOMENT, "an offer of a closed task", || {
        self::item(&world, "worker-add-cart")
    });
}

// VERIFIES recovery:unplanned-restart-is-offered
#[test]
#[ignore = "Work without a handoff is offered too: needs `agents-army task start`, `agents-army task report`, `agents-army recover`, the item for work after a reboot, and the dashboard"]
fn unplanned_restart_is_offered() {
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-idle", "worker", &shop.dir);
    let mut conversations = Vec::new();
    for task in ["add-login", "add-cart"] {
        add_task(&captain, task, &[]);
        let dir = shop.worktree(task).display().to_string();
        let _ = captain.run(&["task", "start", task, "--dir", &dir]).ok();
        let name = format!("worker-{task}");
        world.wait_for_soldier(&name, "state", "idle");
        conversations.push((name.clone(), world.agent(&name).conversation()));
    }
    // The task of the second worker is in `review`.
    let words = ["task", "report", "--result", "It opens."];
    let _ = world.agent("worker-add-cart").run(&words).ok();
    assert_eq!(item(&world, "worker-add-login"), None);

    let chain = ["captain-shop", "worker-add-cart", "worker-add-login"];
    let mut ids = Vec::new();
    for with_the_key in [true, false] {
        let file = format!("news-{with_the_key}.rs");
        world.restart_the_host();
        shop.commit(&file, "fn news() {}\n");
        let commit = shop.git(&["rev-parse", "--short=7", "HEAD"]);
        for task in ["add-login", "add-cart"] {
            let item = offered(&world, &format!("worker-{task}"));
            assert_eq!(item["title"], format!("{task}: A door."));
            // The number of an item that ended names no later one.
            assert!(!ids.contains(&item["id"]), "{item} after {ids:?}");
            ids.push(item["id"].clone());
            let inbox = dashboard::open(&world, &[item["id"].as_str().unwrap()]);
            // The name of the soldier holds the name of the task.
            inbox.wait_until(&format!("task {task}"), |screen| {
                screen.replace(&format!("worker-{task}"), "").contains(task)
            });
            assert!(holds_a_time(&inbox.screen()), "{}", inbox.screen());
            dashboard::leave(&inbox);
        }
        let output = world.user(&["recover", "--list"]).ok();
        let mut lines: Vec<Vec<&str>> = output
            .stdout
            .lines()
            .map(|line| line.split('\t').skip(1).collect())
            .collect();
        lines.sort();
        assert_eq!(
            lines,
            [
                ["unplanned", "worker-add-cart", "add-cart: A door."],
                ["unplanned", "worker-add-login", "add-login: A door."],
            ]
        );
        for soldier in ["captain-shop", "worker-idle"] {
            assert_eq!(item(&world, soldier), None);
        }

        if with_the_key {
            let inbox = dashboard::open(&world, &["--tab", "reboot"]);
            inbox.shows("worker-add-login").shows("worker-add-cart");
            only_these_run(&world, &[]);
            inbox.keys("b");
            only_these_run(&world, &chain);
            dashboard::leave(&inbox);
        } else {
            // Without the option, only a handoff brings a soldier back.
            let _ = world.user(&["recover"]);
            only_these_run(&world, &[]);
            let _ = world.user(&["recover", "--unplanned"]).ok();
            only_these_run(&world, &chain);
        }
        for (name, conversation) in &conversations {
            world.wait_for_soldier(name, "state", "idle");
            let worker = world.agent(name);
            assert_eq!(&worker.conversation(), conversation);
            let news = wait_for("news of the restart", || {
                let messages = worker.messages().into_iter();
                let mut news = messages.filter(|text| text.to_lowercase().contains("restart"));
                news.find(|text| text.contains(&commit) || text.contains(&file))
            });
            worker.start_turn("Go on.");
            worker.end_turn();
            world.wait_for_soldier(name, "state", "idle");
            // The worker knows the change before its last work already.
            assert!(with_the_key || !news.contains("news-true.rs"), "{news}");
        }
        for (name, _) in &conversations {
            wait_for("end of the offer", || {
                item(&world, name).is_none().then_some(())
            });
        }
    }
}
