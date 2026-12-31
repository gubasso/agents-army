//! The acceptance tests of `SPEC-refresh.md`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::closing::DRAFT;
use crate::support::{
    Agent, AgentProfile, BRIEF, Doing, Output, Way, World, marked, never_within, wait_for,
};

/// A story with every part that a refresh needs. The findings hold a mark.
fn story(mark: &str) -> String {
    format!(
        "## Goal\n\nThe shop works.\n\n## Done\n\nNone\n\n## Findings\n\n{mark}\n\n\
         ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n## Words of the user\n\nNone\n"
    )
}

/// Write the handoff for a refresh.
#[track_caller]
fn hand_off(agent: &Agent, story: &str) {
    let _ = agent.run(&["handoff", "new"]).ok();
    let _ = agent.run_with_stdin(&["handoff", "story", "-"], story).ok();
}

/// In one turn, write the handoff and get the refresh accepted. The turn goes on.
#[track_caller]
pub fn accept(agent: &Agent, mark: &str) {
    agent.start_turn("Go on in a fresh context.");
    hand_off(agent, &story(mark));
    let _ = agent.run(&["refresh"]).ok();
    assert!(agent.runs());
}

/// The idle agent of the next generation.
#[track_caller]
pub fn next_of(world: &World, soldier: &str, old: &Agent) -> Agent {
    let agent = wait_for("next generation", || {
        if old.runs() {
            return None;
        }
        world
            .agents()
            .into_iter()
            .find(|agent| agent.soldier() == Some(soldier) && agent.pid() != old.pid())
    });
    let _ = agent.wait_until_idle();
    agent
}

#[track_caller]
fn generation(world: &World, soldier: &str) -> u64 {
    world.soldier(soldier)["generation"].as_u64().unwrap()
}

#[track_caller]
fn wait_for_generation(world: &World, soldier: &str, number: u64) {
    wait_for("number of the generation", || {
        (generation(world, soldier) == number).then_some(())
    });
}

/// The same process and the same conversation go on.
#[track_caller]
fn goes_on(world: &World, soldier: &str, agent: &Agent, conversation: &str) {
    assert!(agent.runs());
    assert_eq!(world.agent(soldier).pid(), agent.pid());
    assert_eq!(agent.conversation(), conversation);
    assert_eq!(generation(world, soldier), 1);
}

/// Open a worker whose agent does not tell when it is idle.
#[track_caller]
fn open_silent(world: &World, superior: &Agent, name: &str, agent: &str, dir: &Path) -> Agent {
    let dir = dir.display().to_string();
    let words = [
        "open", "worker", &dir, "--new", "--name", name, "--agent", agent, "--brief", "-",
    ];
    let _ = superior.run_with_stdin(&words, BRIEF).ok();
    let agent = world.agent(name);
    let _ = agent.wait_until_idle();
    agent
}

/// Whether the context of an agent holds a text.
fn knows(agent: &Agent, text: &str) -> bool {
    agent
        .context()
        .iter()
        .any(|entry| entry.text.contains(text))
}

fn stuck_items(world: &World, soldier: &str) -> Vec<Value> {
    let mut items = world.pending();
    items.retain(|item| item["kind"] == "stuck" && item["soldier"] == soldier);
    items
}

// VERIFIES refresh:soldier-or-user-decides
#[test]
#[ignore = "The soldier or the user decides on a refresh: needs `agents-army handoff` and `agents-army refresh`"]
fn soldier_or_user_decides() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let other = world.open_under(&captain, "worker-cart", "worker", &shop.dir);
    worker.start_turn("Look for the cause.");
    let (conversation, known) = (worker.conversation(), worker.messages().len());
    for soldier in [&captain, &general, &other] {
        let _ = soldier.run(&["refresh", "worker-login"]).refused();
    }
    goes_on(&world, "worker-login", &worker, &conversation);
    assert_eq!(world.soldier("worker-login")["state"], "working");
    assert_eq!(worker.messages().len(), known);

    // A superior proposes it in a message.
    let text = "info: a refresh fits here.";
    let _ = captain.run(&["message", "worker-login", text]).ok();
    let _ = worker.wait_for_message("a refresh fits here.");

    // The user asks, and the soldier decides on the point.
    let _ = world.user(&["refresh", "worker-login"]).ok();
    accept(&worker, "The cause is the cache.");
    worker.end_turn();
    let _ = next_of(&world, "worker-login", &worker);
    wait_for_generation(&world, "worker-login", 2);

    // The user works with a captain, and its own refresh needs no
    // authorization either. Its name is allowed too.
    captain.start_turn("Go on in a fresh context.");
    hand_off(&captain, &story("The form is ready."));
    let _ = captain.run(&["refresh", "captain-shop"]).ok();
    captain.end_turn();
    let _ = next_of(&world, "captain-shop", &captain);
    assert!(world.pending().is_empty());
}

// VERIFIES refresh:soldier-or-user-decides
#[test]
#[ignore = "The soldier or the user decides on a refresh: needs `agents-army handoff` and `agents-army refresh`"]
fn an_accepted_refresh_takes_no_second_request() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let ask = || world.user(&["refresh", "worker-login"]);
    // A request alone is no accepted refresh, so another one is no mistake.
    // A request that arrives late must not count as one after the refresh.
    for next in ["The door.", "The window."] {
        let words = ["refresh", "worker-login", "--next", next];
        let _ = world.user(&words).ok();
        let _ = worker.wait_for_message(next);
    }
    world.wait_for_soldier("worker-login", "state", "idle");
    worker.long_turns(true);
    accept(&worker, "The cause is the cache.");
    let known = worker.messages().len();
    for output in [ask(), worker.run(&["refresh"])] {
        let _ = output.refused().error_says("agents-army restart");
    }
    assert_eq!(worker.messages().len(), known);
    worker.long_turns(false);
    worker.end_turn();
    let next = next_of(&world, "worker-login", &worker);
    world.wait_for_soldier("worker-login", "state", "idle");

    // Now the refresh is over, so the user can ask again.
    let _ = ask().ok();
    world.wait_for_soldier("worker-login", "state", "idle");
    next.kill();
    world.wait_for_soldier("worker-login", "state", "ended");
    let _ = ask().refused().error_says("agents-army resume");
}

// VERIFIES refresh:soldier-or-user-decides
#[test]
#[ignore = "The soldier or the user decides on a refresh: needs `agents-army handoff` and `agents-army refresh`"]
fn a_second_request_keeps_the_count_of_the_failures() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let gap = story("The cause is the cache.").replace("## Goal\n\nThe shop works.\n\n", "");
    hand_off(&worker, &gap);
    for failures in 1..=3 {
        let next = format!("The door {failures}.");
        let words = ["refresh", "worker-login", "--next", &next];
        let _ = world.user(&words).ok();
        let _ = worker.wait_for_message(&next);
        world.wait_for_soldier("worker-login", "state", "idle");
        assert!(stuck_items(&world, "worker-login").is_empty());
        worker.start_turn("Go on in a fresh context.");
        let _ = worker.run(&["refresh"]).refused().says("## Goal");
        worker.end_turn();
        world.wait_for_soldier("worker-login", "state", "idle");
    }
    let _ = world.wait_for_item("stuck", Some("worker-login"));
}

// VERIFIES refresh:work-is-never-cut
#[test]
#[ignore = "A refresh never stops work in the middle: needs `agents-army handoff` and `agents-army refresh`"]
fn work_is_never_cut() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    worker.long_turns(true);
    worker.start_turn("Look for the cause of the error.");
    let conversation = worker.conversation();
    let known = worker.messages().len();
    let _ = world.user(&["refresh", "worker-login"]).ok();
    let request = wait_for("request for a refresh", || {
        worker.messages().get(known).cloned()
    });
    assert!(request.contains("refresh"), "{request}");
    goes_on(&world, "worker-login", &worker, &conversation);
    assert_eq!(world.soldier("worker-login")["state"], "working");

    // It finds the cause first, in this turn and in one more.
    worker.end_turn();
    world.wait_for_soldier("worker-login", "state", "idle");
    worker.start_turn("Go on.");
    world.wait_for_soldier("worker-login", "state", "working");
    worker.end_turn();
    world.wait_for_soldier("worker-login", "state", "idle");
    never_within(Duration::from_secs(1), "end of the conversation", || {
        (!worker.runs()).then_some(())
    });
    goes_on(&world, "worker-login", &worker, &conversation);
    assert_eq!(worker.messages().len(), known + 1, "one request");

    accept(&worker, "The cause is the cache.");
    goes_on(&world, "worker-login", &worker, &conversation);
    worker.end_turn();
    let next = next_of(&world, "worker-login", &worker);
    assert!(knows(&next, "The cause is the cache."));
}

// VERIFIES refresh:work-is-never-cut
#[test]
#[ignore = "A refresh never stops work in the middle: needs `agents-army refresh`"]
fn request_shows_the_next_scope() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let ask = |scope: &str| {
        let words = ["refresh", "worker-login", "--next", scope];
        let _ = world.user(&words).ok();
    };
    let with = |text: &str| {
        let mut texts = worker.messages();
        texts.retain(|message| message.contains(text));
        texts
    };
    for scope in ["The door.", "The window."] {
        ask(scope);
        let request = worker.wait_for_message(scope);
        assert!(request.contains("refresh"), "{request}");
        assert!(request.contains("## Next steps"), "{request}");
        world.wait_for_soldier("worker-login", "state", "idle");
    }
    // This request names no other scope.
    ask("The window.");
    let _ = world.user(&["refresh", "worker-login"]).ok();
    never_within(Duration::from_secs(1), "third text", || {
        (with("refresh").len() > 2).then_some(())
    });
    assert_eq!(with("The door.").len(), 1);
    assert_eq!(with("The window.").len(), 1);
    assert_eq!(world.soldier("worker-login")["scope"], Value::Null);
}

// VERIFIES refresh:size-gives-one-notice
#[test]
#[ignore = "A large context gives one notice: needs the value of `context_tokens` in `agents-army list` and the notice by `refresh.notice_at`"]
fn size_gives_one_notice() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("conversation"));
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let count = || [&general, &captain, &worker].map(|agent| agent.messages().len());
    let turn = |agent: &Agent, soldier: &str, tokens: u64| {
        agent.start_turn("Go on.");
        agent.set_context_tokens(tokens);
        agent.end_turn();
        world.wait_for_soldier(soldier, "state", "idle");
    };
    let of_captain = |tokens| {
        turn(&captain, "captain-shop", tokens);
        wait_for("size in the list", || {
            (world.soldier("captain-shop")["context_tokens"] == tokens).then_some(())
        });
    };

    // The default size is 200000.
    let before = count();
    of_captain(199_000);
    never_within(Duration::from_secs(1), "notice below the size", || {
        (count() != before).then(count)
    });
    of_captain(199_900);
    of_captain(201_000);
    let one = [before[0], before[1] + 1, before[2]];
    wait_for("notice", || (count() == one).then_some(()));
    let notice = captain.messages().pop().unwrap().to_lowercase();
    assert!(notice.contains("context"), "{notice}");
    of_captain(202_000);
    of_captain(230_000);
    never_within(Duration::from_secs(1), "second notice", || {
        (count() != one).then(count)
    });
    assert!(captain.runs());
    assert_eq!(generation(&world, "captain-shop"), 1);
    assert!(world.pending().is_empty());

    // Another size, and an agent that cannot tell its own.
    world.configure("[refresh]\nnotice_at = 1000\n");
    let dir = shop.dir.display().to_string();
    let words = [
        "open", "worker", &dir, "--new", "--name", "silent", "--agent", "robin",
    ];
    let _ = world.user(&words).ok();
    world.wait_for_soldier("silent", "state", "idle");
    let silent = world.agent("silent");
    let known = silent.messages().len();
    turn(&silent, "silent", 5000);
    turn(&worker, "worker-login", 1001);
    let two = [one[0], one[1], one[2] + 1];
    wait_for("notice of the other size", || {
        (count() == two).then_some(())
    });
    turn(&silent, "silent", 6000);
    assert_eq!(silent.messages().len(), known);
    let doctor = world.user(&["doctor", "agents"]);
    let says_so = |line: &str| line.contains("robin") && line.contains("notice");
    assert!(doctor.stdout.lines().any(says_so), "{doctor}");

    world.configure("[refresh]\nnotice_at = 0\n");
    let last = world.open("worker-cart", "worker", &shop.dir);
    let known = last.messages().len();
    turn(&last, "worker-cart", 900_000);
    never_within(Duration::from_secs(1), "notice with the size 0", || {
        (last.messages().len() != known).then_some(())
    });
}

// VERIFIES refresh:refresh-needs-a-passed-handoff
#[test]
#[ignore = "A refresh starts only from a passed handoff: needs `agents-army handoff` and `agents-army refresh`"]
fn refresh_needs_a_passed_handoff() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let conversation = worker.conversation();
    let refused = |parts: &[&str]| -> Output {
        worker.start_turn("Go on in a fresh context.");
        let mut output = worker.run(&["refresh"]).refused();
        for part in parts {
            output = output.says(part);
        }
        worker.end_turn();
        goes_on(&world, "worker-login", &worker, &conversation);
        output
    };

    let complete = story("The cause is the cache.");
    let no_steps = complete.replace(
        "\
    ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n",
        "",
    );
    let two_gaps = no_steps.replace("## Goal\n\nThe shop works.\n\n", "");
    let write = |story: &str| {
        let _ = worker
            .run_with_stdin(&["handoff", "story", "-"], story)
            .ok();
    };
    hand_off(&worker, &no_steps);
    let _ = refused(&["## Next steps"]).never_says("## Goal");
    world.wait_for_soldier("worker-login", "state", "idle");
    // These checks count for nothing.
    for _ in 0..3 {
        let _ = worker.run(&["handoff", "check"]).refused();
    }
    write(&two_gaps);
    let _ = refused(&["## Goal", "## Next steps"]);
    world.wait_for_soldier("worker-login", "state", "idle");
    assert!(stuck_items(&world, "worker-login").is_empty());

    // The third failure in a row calls the user.
    write(&no_steps);
    let _ = refused(&["## Next steps"]);
    let item = world.wait_for_item("stuck", Some("worker-login"));
    let title = item["title"].as_str().unwrap();
    assert!(title.starts_with("handoff: "), "{item}");
    assert!(title.contains("Next steps"), "{item}");

    write(&complete);
    worker.start_turn("Go on in a fresh context.");
    let _ = worker.run(&["refresh"]).ok();
    worker.end_turn();
    let next = next_of(&world, "worker-login", &worker);
    assert!(knows(&next, "The cause is the cache."));
    assert_ne!(next.conversation(), conversation);
}

/// The program refuses the refresh after a passed handoff, and names the
/// settings. The same conversation goes on.
#[track_caller]
fn refuses_the_refresh(world: &World, soldier: &str, agent: &Agent) {
    let conversation = agent.conversation();
    agent.start_turn("Go on in a fresh context.");
    hand_off(agent, &story("The cause is the cache."));
    let _ = agent.run(&["handoff", "check"]).ok();
    let _ = agent
        .run(&["refresh"])
        .refused()
        .error_says("agents-army agent settings");
    agent.end_turn();
    never_within(Duration::from_secs(1), "end of the conversation", || {
        (!agent.runs()).then_some(())
    });
    goes_on(world, soldier, agent, &conversation);
}

// VERIFIES refresh:refresh-needs-the-end-of-a-turn
#[test]
#[ignore = "A refresh needs a known end of the turn: needs `agents-army restart`, `agents-army handoff`, and `agents-army refresh`"]
fn an_event_of_an_earlier_process_ends_no_turn() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let earlier = open_silent(&world, &captain, "worker-robin", "robin", &shop.dir);
    world.wait_for_soldier("worker-robin", "state", "idle");
    std::fs::remove_file(world.path("~/.robin/hooks.json")).unwrap();
    let _ = world.user(&["restart", "worker-robin"]).refused();
    let robin = world.agent("worker-robin");
    assert_ne!(robin.pid(), earlier.pid());
    let _ = robin.wait_until_idle();
    refuses_the_refresh(&world, "worker-robin", &robin);
}

// VERIFIES refresh:refresh-needs-the-end-of-a-turn
#[test]
#[ignore = "A refresh needs a known end of the turn: needs `agents-army handoff` and `agents-army refresh`"]
fn refresh_needs_the_end_of_a_turn() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    world.install_agent(&AgentProfile::new("heron").without("turn_ended"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = ["open", "worker", &dir, "--new", "--name", "worker-robin"];
    let words = [&words[..], &["--agent", "robin", "--brief", "-"]].concat();
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let robin = world.agent("worker-robin");
    let _ = robin.wait_until_idle();
    refuses_the_refresh(&world, "worker-robin", &robin);

    // This agent cannot report the end, so the command is the end.
    let heron = open_silent(&world, &captain, "worker-heron", "heron", &shop.dir);
    heron.start_turn("Go on in a fresh context.");
    hand_off(&heron, &story("The form is ready."));
    let _ = heron.start(&["refresh"], "");
    let next = next_of(&world, "worker-heron", &heron);
    wait_for_generation(&world, "worker-heron", 2);
    assert!(knows(&next, "The form is ready."));
}

// VERIFIES refresh:next-generation-takes-over
#[test]
#[ignore = "The next generation takes over the same seat: needs `agents-army handoff`, `agents-army refresh`, and `agents-army script`"]
fn next_generation_takes_over() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let workers = ["worker-one", "worker-two", "worker-three"];
    for name in workers {
        let _ = world.open_under(&captain, name, "worker", &shop.dir);
    }
    let question = captain.ask("Which way?");
    captain.send_script("push-it", &["true"]);
    let words = [
        "task",
        "add",
        "add-login",
        "--summary",
        "The login.",
        "--order",
        "Add it.",
        "--done-when",
        "It works.",
    ];
    let _ = captain.run(&words).ok();
    let scratch = captain.env("AGENTS_ARMY_SCRATCH").unwrap().to_owned();
    fs::write(Path::new(&scratch).join("notes"), "The notes.").unwrap();
    captain.start_turn("The word is heron.");
    captain.end_turn();
    world.wait_for_soldier("captain-shop", "state", "idle");

    let seat = || {
        let soldier = world.soldier("captain-shop");
        let mut items = world.pending();
        items.retain(|item| item["soldier"] == "captain-shop");
        (
            ["name", "rank", "superior", "agent", "dir", "scope"]
                .map(|field| soldier[field].clone()),
            items,
            world.terminal.tab_of("captain-shop").session,
            world.terminal.titles_beside("captain-shop"),
        )
    };
    let before = seat();
    assert_eq!(before.1.len(), 2, "the question and the script");

    // The turn goes on after the accepted refresh.
    accept(&captain, "The form is ready.");
    never_within(Duration::from_secs(1), "end before the turn", || {
        (!captain.runs()).then_some(())
    });
    assert_eq!(generation(&world, "captain-shop"), 1);
    captain.end_turn();
    let next = next_of(&world, "captain-shop", &captain);
    world.wait_for_soldier("captain-shop", "state", "idle");
    wait_for_generation(&world, "captain-shop", 2);
    assert_ne!(next.conversation(), captain.conversation());
    assert_eq!(seat(), before);
    for name in workers {
        assert_eq!(world.soldier(name)["superior"], "captain-shop");
        assert!(world.agent(name).runs());
    }
    let list = next.run(&["task", "list", "--json"]).ok().json();
    assert_eq!(list["tasks"][0]["id"], "add-login");
    assert_eq!(next.env("AGENTS_ARMY_SCRATCH"), Some(scratch.as_str()));
    let notes = fs::read_to_string(Path::new(&scratch).join("notes"));
    assert_eq!(notes.unwrap(), "The notes.");

    // The context holds the handoff and no earlier message.
    assert!(next.first_message().contains("The form is ready."));
    assert!(!knows(&next, "The word is heron."));
    assert!(!knows(&next, "Do the work."));
    let _ = world.user(&["answer", &question, "2"]).ok();
    let _ = next.wait_for_message("the second way");
}

// VERIFIES refresh:messages-wait-for-the-next-generation
#[test]
#[ignore = "A message during a refresh is not lost: needs `agents-army handoff` and `agents-army refresh`"]
fn messages_wait_for_the_next_generation() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").way(Way::Event));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let question = captain.ask("Which way?");
    accept(&captain, "The form is ready.");
    let early = "info: the form is red.";
    let _ = worker.run(&["message", "captain-shop", early]).ok();
    captain.end_turn();
    wait_for("end of the old conversation", || {
        (!captain.runs()).then_some(())
    });
    let _ = world.user(&["answer", &question, "1"]).ok();
    let text = "info: the button is blue.";
    let _ = worker.run(&["message", "captain-shop", text]).ok();
    let next = next_of(&world, "captain-shop", &captain);
    let _ = next.wait_for_message("the first way");
    let _ = next.wait_for_message("the button is blue.");
    let _ = next.wait_for_message("the form is red.");
    let texts = next.messages();
    for part in ["the button is blue.", "the form is red."] {
        let once = texts.iter().filter(|text| text.contains(part));
        assert_eq!(once.count(), 1, "`{part}` in {texts:?}");
    }

    // This agent gets a text only at an event. The one that comes after the
    // accepted refresh waits for the next process.
    let blog = world.project("blog");
    world.configure("[ranks.captain]\nagent = \"robin\"\n");
    let robin = world.open("captain-blog", "captain", &blog.dir);
    let question = robin.ask("Which color?");
    accept(&robin, "The page is ready.");
    let _ = world.user(&["answer", &question, "2"]).ok();
    let text = "info: the page is green.";
    let _ = worker.run(&["message", "captain-blog", text]).ok();
    robin.end_turn();
    let next = next_of(&world, "captain-blog", &robin);
    // Where the start brings no text, the next event does.
    next.start_turn("Go on.");
    next.end_turn();
    for text in ["the second way", "the page is green."] {
        wait_for("text in the next generation", || {
            knows(&next, text).then_some(())
        });
        assert!(!knows(&robin, text), "the old conversation got `{text}`");
    }
}

/// How often the program asked for the story again, after a text of the user.
fn requests(agent: &Agent, after: &str) -> usize {
    let known = agent.context();
    let place = known.iter().rposition(|entry| entry.text.contains(after));
    let later = known
        .into_iter()
        .skip(place.map_or(usize::MAX, |at| at + 1));
    let texts = later.filter(|entry| entry.role == "message");
    texts.filter(|entry| entry.text.contains("story")).count()
}

#[track_caller]
fn asks_for_the_story(agent: &Agent, after: &str) {
    wait_for("request for the story", || {
        (requests(agent, after) > 0).then_some(())
    });
}

// VERIFIES refresh:superior-sees-the-generation
#[test]
#[ignore = "The superior sees a refresh without a turn: needs `agents-army handoff` and `agents-army refresh`"]
fn superior_sees_the_generation() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let mut worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let headings = |text: &str| {
        let _ = worker.run(&["message", "captain-shop", text]).ok();
        let message = captain.wait_for_message(text);
        message.lines().next().unwrap().to_owned()
    };
    let first = headings("info: the login is red");
    assert!(first.ends_with(" from worker-login, worker]"), "{first}");
    let _ = captain.wait_until_idle();

    for (number, text) in [(2, "done: the login works"), (3, "done: the door works")] {
        let (messages, turns) = (captain.messages(), captain.turns());
        accept(&worker, "The cause is the cache.");
        worker.end_turn();
        worker = next_of(&world, "worker-login", &worker);
        wait_for_generation(&world, "worker-login", number);
        world.wait_for_soldier("worker-login", "state", "idle");
        never_within(
            Duration::from_secs(1),
            "a message about the refresh",
            || (captain.messages() != messages || captain.turns() != turns).then_some(()),
        );
        let _ = worker.run(&["message", "captain-shop", text]).ok();
        let message = captain.wait_for_message(text);
        let first = message.lines().next().unwrap();
        let sender = format!(" from worker-login, generation {number}, worker]");
        assert!(first.ends_with(&sender), "{first}");
        let _ = captain.wait_until_idle();
    }
}

// VERIFIES refresh:stopped-refresh-waits
#[test]
#[ignore = "A refresh that cannot finish waits: needs `agents-army handoff` and `agents-army refresh`"]
fn a_sent_text_makes_the_story_old() {
    const WISH: &str = "use the blue design";
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let conversation = captain.conversation();
    accept(&captain, "The form is ready.");
    let tab = world.terminal.tab_of("captain-shop");
    tab.main().keys(WISH);
    let _ = tab.main().shows(WISH);
    captain.end_turn();
    let _ = world.wait_for_item("stuck", Some("captain-shop"));

    // The soldier answers first, and then it writes the story again.
    captain.long_turns(true);
    tab.main().keys("\r");
    let _ = captain.wait_until(Doing::Working);
    captain.says_to_the_user("The design is blue now.");
    goes_on(&world, "captain-shop", &captain, &conversation);
    captain.end_turn();
    asks_for_the_story(&captain, WISH);
    let _ = captain.wait_until(Doing::Working);
    goes_on(&world, "captain-shop", &captain, &conversation);
    let text = story("The button is blue.");
    let _ = captain
        .run_with_stdin(&["handoff", "story", "-"], &text)
        .ok();
    let _ = captain.run(&["handoff", "check"]).ok();
    captain.end_turn();
    let next = next_of(&world, "captain-shop", &captain);
    assert_eq!(requests(&captain, WISH), 1);
    let first = next.first_message();
    for part in ["The button is blue.", WISH] {
        assert!(first.contains(part), "no `{part}` in {first}");
    }
    assert!(!first.contains("The form is ready."), "{first}");
    wait_for_generation(&world, "captain-shop", 2);
}

// VERIFIES refresh:stopped-refresh-waits
#[test]
#[ignore = "A refresh that cannot finish waits: needs `agents-army restart`, `agents-army resume`, `agents-army handoff`, `agents-army refresh`, and the failure of an opening whose agent ends at once"]
fn stopped_refresh_waits() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let conversation = captain.conversation();
    accept(&captain, "The form is ready.");
    let tab = world.terminal.tab_of("captain-shop");
    tab.main().keys("please also check");
    let _ = tab.main().shows("please also check");
    captain.end_turn();
    let item = world.wait_for_item("stuck", Some("captain-shop"));
    assert_eq!(item["title"], DRAFT);
    goes_on(&world, "captain-shop", &captain, &conversation);

    // The program goes on by itself when the line is empty.
    tab.main().keys("\x15");
    let next = next_of(&world, "captain-shop", &captain);
    assert!(knows(&next, "The form is ready."));
    wait_for_generation(&world, "captain-shop", 2);
    wait_for("end of the stuck item", || {
        stuck_items(&world, "captain-shop").is_empty().then_some(())
    });

    // The next generation does not start.
    accept(&next, "The button is blue.");
    world.program_fails("claude", "Please log in");
    next.end_turn();
    let item = world.wait_for_item("stuck", Some("captain-shop"));
    let title = item["title"].as_str().unwrap();
    assert!(title.starts_with("failure: "), "{item}");
    assert!(title.contains("Please log in"), "{item}");

    // A resume by its superior needs no authorization.
    world.program_works("claude");
    let _ = general.run(&["resume", "captain-shop"]).ok();
    let last = next_of(&world, "captain-shop", &next);
    assert!(knows(&last, "The button is blue."));
    assert!(!knows(&last, "The form is ready."));
    wait_for_generation(&world, "captain-shop", 3);
    wait_for("end of the stuck item", || {
        stuck_items(&world, "captain-shop").is_empty().then_some(())
    });

    // A restart finishes it too, and needs no authorization here either.
    accept(&last, "The page is green.");
    world.program_fails("claude", "Please log in");
    last.end_turn();
    let _ = world.wait_for_item("stuck", Some("captain-shop"));
    world.program_works("claude");
    let _ = general.run(&["restart", "captain-shop"]).ok();
    let end = next_of(&world, "captain-shop", &last);
    assert!(knows(&end, "The page is green."));
    wait_for_generation(&world, "captain-shop", 4);
}

// VERIFIES agents:own-sandbox-is-tested
#[test]
#[ignore = "An agent starts only when its commands reach the service: needs the field `sandbox.args`, `agents-army restart`, `agents-army handoff`, and `agents-army refresh`"]
fn a_refresh_waits_for_a_correct_entry() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").with_own_sandbox());
    let set = |args: &[&str]| world.enable_agent_with("robin", &["robin"], "robin", args);
    set(&["--net"]);
    let shop = world.project("shop");
    let dir = shop.dir.display().to_string();
    let words = [
        "open", "captain", &dir, "--new", "--agent", "robin", "--tab",
    ];
    let _ = world.user(&words).ok();
    let captain = world.agent("captain-shop");
    world.wait_for_soldier("captain-shop", "state", "idle");
    let conversation = captain.conversation();
    accept(&captain, "The form is ready.");
    set(&[]);
    captain.end_turn();
    let _ = world.wait_for_item("stuck", Some("captain-shop"));
    goes_on(&world, "captain-shop", &captain, &conversation);

    // Each message still arrives, and the story is then older than this one.
    let wish = "use the blue design";
    let _ = world.user(&["message", "captain-shop", wish]).ok();
    let _ = captain.wait_for_message(wish);
    asks_for_the_story(&captain, wish);
    let _ = captain.wait_until_idle();
    captain.start_turn("Write the story again.");
    let text = story("The button is blue.");
    let _ = captain
        .run_with_stdin(&["handoff", "story", "-"], &text)
        .ok();
    let _ = captain.run(&["handoff", "check"]).ok();
    captain.end_turn();
    never_within(Duration::from_millis(500), "next generation", || {
        (!captain.runs()).then_some(())
    });
    assert_eq!(requests(&captain, wish), 1);
    goes_on(&world, "captain-shop", &captain, &conversation);

    set(&["--net"]);
    let _ = world.user(&["restart", "captain-shop"]).ok();
    let next = next_of(&world, "captain-shop", &captain);
    wait_for_generation(&world, "captain-shop", 2);
    assert!(knows(&next, "The button is blue."), "{:#?}", next.context());
    assert!(!knows(&next, "The form is ready."));
    wait_for("end of the stuck item", || {
        stuck_items(&world, "captain-shop").is_empty().then_some(())
    });
}

// VERIFIES refresh:compaction-gives-the-story-back
#[test]
#[ignore = "A compaction by the agent gives the story back: needs `agents-army task start`, `agents-army task show`, `agents-army handoff`, and `agents-army refresh`"]
fn compaction_gives_the_story_back() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("compacted"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = [
        "task",
        "add",
        "add-login",
        "--summary",
        "The login.",
        "--order",
        "Add it.",
        "--done-when",
        "It works.",
    ];
    let _ = captain.run(&words).ok();
    let _ = captain.run(&["task", "start", "add-login"]).ok();
    let task = captain.run(&["task", "show", "add-login", "--json"]).ok();
    let task = task.json();
    let name = task["task"]["soldier"].as_str().unwrap().to_owned();
    world.wait_for_soldier(&name, "state", "idle");
    let first = world.agent(&name);
    accept(&first, "The cause is the cache.");
    first.end_turn();
    let worker = next_of(&world, &name, &first);
    world.wait_for_soldier(&name, "state", "idle");

    worker.compact();
    worker.start_turn("Go on.");
    let known = worker.context();
    let text = known
        .iter()
        .find(|entry| entry.text.contains("The cause is the cache."));
    let text = &text.expect("no story after the compaction").text;
    // The name of the soldier holds its rank and its task.
    let names_all = |text: &str| {
        let rest = text.replace(&name, "");
        for part in ["worker", "captain-shop", "add-login"] {
            assert!(rest.contains(part), "no `{part}` in {text}");
        }
    };
    names_all(text);
    let own = known.iter().position(|entry| entry.text == "Go on.");
    let again = known.iter().position(|entry| &entry.text == text);
    assert!(again < own, "the text comes before the turn: {known:?}");
    let whoami = worker.run(&["whoami"]).ok();
    names_all(&whoami.stdout);
    let _ = whoami.says("The cause is the cache.");
    worker.end_turn();

    // This agent does not report it, and the command gives the same text.
    let silent = open_silent(&world, &captain, "worker-robin", "robin", &shop.dir);
    accept(&silent, "The form is ready.");
    silent.end_turn();
    let silent = next_of(&world, "worker-robin", &silent);
    silent.compact();
    silent.start_turn("Go on.");
    assert!(!knows(&silent, "The form is ready."));
    let _ = silent
        .run(&["whoami"])
        .ok()
        .says("worker-robin")
        .says("captain-shop")
        .says("The form is ready.");
}

/// The text that the agent got after it shortened its context.
#[track_caller]
fn text_after_the_compaction(agent: &Agent, part: &str) -> String {
    agent.compact();
    wait_for("text after the compaction", || {
        let mut known = agent.context().into_iter();
        known.find(|entry| entry.text.contains(part))
    })
    .text
}

// VERIFIES refresh:compaction-gives-the-story-back
#[test]
#[ignore = "A compaction by the agent gives the story back: needs `agents-army handoff` and `agents-army refresh`"]
fn words_after_the_handoff_come_back_too() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    accept(&captain, "The form is ready.");
    captain.end_turn();
    let next = next_of(&world, "captain-shop", &captain);
    world.wait_for_soldier("captain-shop", "state", "idle");
    next.start_turn("use the blue design");
    next.end_turn();
    let text = text_after_the_compaction(&next, "The form is ready.");
    assert!(text.contains("use the blue design"), "{text}");
}

// VERIFIES refresh:compaction-gives-the-story-back
#[test]
#[ignore = "A compaction by the agent gives the story back: needs `agents-army handoff` and `agents-army refresh`"]
fn rules_from_a_hook_are_read_again() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").with_rules_from_its_hook());
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let first = open_silent(&world, &captain, "worker-robin", "robin", &shop.dir);
    accept(&first, "The cause is the cache.");
    first.end_turn();
    let worker = next_of(&world, "worker-robin", &first);
    world.wait_for_soldier("worker-robin", "state", "idle");
    let request = "agents-army whoami --rules";
    let text = text_after_the_compaction(&worker, request);
    let start = text.lines().find(|line| !line.trim().is_empty());
    assert!(start.unwrap().contains(request), "{text}");
    let story = text.find("The cause is the cache.");
    assert!(text.find(request) < story, "{text}");
}

// VERIFIES refresh:compaction-gives-the-story-back
#[test]
#[ignore = "A compaction by the agent gives the story back: needs `agents-army handoff` and `agents-army refresh`"]
fn a_missing_part_comes_before_the_request() {
    const LONGEST: u32 = 40_000;
    let world = World::new();
    let robin = AgentProfile::new("robin").with_rules_from_its_hook();
    world.install_agent(&robin.with_a_longest_text(LONGEST));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let first = open_silent(&world, &captain, "worker-robin", "robin", &shop.dir);
    accept(&first, "The cause is the cache.");
    first.end_turn();
    let worker = next_of(&world, "worker-robin", &first);
    world.wait_for_soldier("worker-robin", "state", "idle");

    let long = "Look at each door. ".repeat(3_000);
    worker.start_turn(&long);
    worker.end_turn();
    world.wait_for_soldier("worker-robin", "state", "idle");
    let text = text_after_the_compaction(&worker, "agents-army whoami --rules");
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    for part in ["agents-army whoami --words", "agents-army handoff show"] {
        assert!(lines[0].contains(part), "no `{part}` in {}", lines[0]);
    }
    assert!(lines[0].contains(|letter: char| letter.is_ascii_digit()));
    assert!(
        lines[1].contains("agents-army whoami --rules"),
        "{}",
        lines[1]
    );
    let length = text.len();
    assert!(
        length <= usize::try_from(LONGEST).unwrap(),
        "{length} bytes"
    );
    // The two commands of the first line give the parts whole.
    let words = worker.run(&["whoami", "--words"]).ok();
    let whole = marked(long.trim_end());
    let holds_it = words.stdout.lines().any(|line| line.trim_end() == whole);
    assert!(holds_it, "{} bytes", words.stdout.len());
    let _ = worker
        .run(&["handoff", "show"])
        .ok()
        .says("The cause is the cache.");
}

// VERIFIES refresh:earlier-generations-stay
#[test]
#[ignore = "The earlier handoffs stay: needs `agents-army handoff` and `agents-army refresh`"]
fn earlier_generations_stay() {
    let world = World::new();
    let shop = world.project("shop");
    let mut captain = world.open("captain-shop", "captain", &shop.dir);
    let list = |agent: &Agent| -> Vec<(u64, String)> {
        let list = agent.run(&["handoff", "list", "--json"]).ok().json();
        let entries = list["handoffs"].as_array().unwrap().iter();
        let mut entries: Vec<(u64, String)> = entries
            .map(|entry| {
                assert_eq!(entry["soldier"], "captain-shop");
                assert_eq!(entry["state"], "closed", "{entry}");
                let id = entry["id"].as_str().unwrap().to_owned();
                (entry["generation"].as_u64().unwrap(), id)
            })
            .collect();
        entries.sort_unstable();
        entries
    };
    world.write("~/tmp/build.log", "The heron stops the build.\n");
    let log = world.path("~/tmp/build.log").display().to_string();
    for part in 2..=6_u64 {
        captain.start_turn(&format!("Look at part {part}."));
        hand_off(&captain, &story(&format!("The mark is {part}.")));
        if part == 2 {
            let words = ["handoff", "add", &log, "--shows", "Why it stops."];
            let _ = captain.run(&words).ok();
            let _ = captain.run(&["handoff", "log", "The first line."]).ok();
        }
        let _ = captain.run(&["refresh"]).ok();
        captain.end_turn();
        captain = next_of(&world, "captain-shop", &captain);
        world.wait_for_soldier("captain-shop", "state", "idle");
        wait_for_generation(&world, "captain-shop", part);
    }

    let kept = list(&captain);
    let numbers: Vec<u64> = kept.iter().map(|(number, _)| *number).collect();
    assert_eq!(numbers, [2, 3, 4, 5, 6]);
    let text = captain.run(&["handoff", "list"]).ok();
    let file_of = |id: &str, file: &str| captain.run(&["handoff", "show", id, "--file", file]);
    for (number, id) in &kept {
        assert!(text.stdout.contains(id), "no `{id}` in {text}");
        let _ = captain
            .run(&["handoff", "show", id])
            .ok()
            .says(&format!("The mark is {number}."));
        let own = format!("Look at part {number}.");
        let _ = file_of(id, "user-words.md").ok().says(&own);
        let _ = file_of(id, "state.json").ok();
        // Only the copies of the last three conversations stay.
        if *number < 4 {
            wait_for("end of an old copy", || {
                (file_of(id, "conversation").code != 0).then_some(())
            });
        } else {
            let _ = file_of(id, "conversation").ok().says(&own);
        }
    }
    let _ = file_of(&kept[0].1, "build.log")
        .ok()
        .says("The heron stops");
    let _ = file_of(&kept[0].1, "log.md").ok().says("The first line.");
}
