//! The acceptance tests of `SPEC-refresh.md`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::support::{Agent, AgentProfile, BRIEF, Output, Way, World, never_within, wait_for};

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
fn accept(agent: &Agent, mark: &str) {
    agent.start_turn("Go on in a fresh context.");
    hand_off(agent, &story(mark));
    let _ = agent.run(&["refresh"]).ok();
    assert!(agent.runs());
}

/// The idle agent of the next generation.
#[track_caller]
fn next_of(world: &World, session: &str, old: &Agent) -> Agent {
    let agent = wait_for("next generation", || {
        if old.runs() {
            return None;
        }
        world
            .agents()
            .into_iter()
            .find(|agent| agent.session() == Some(session) && agent.pid() != old.pid())
    });
    let _ = agent.wait_until_idle();
    agent
}

#[track_caller]
fn generation(world: &World, session: &str) -> u64 {
    world.session(session)["generation"].as_u64().unwrap()
}

#[track_caller]
fn wait_for_generation(world: &World, session: &str, number: u64) {
    wait_for("number of the generation", || {
        (generation(world, session) == number).then_some(())
    });
}

/// The same process and the same conversation go on.
#[track_caller]
fn goes_on(world: &World, session: &str, agent: &Agent, conversation: &str) {
    assert!(agent.runs());
    assert_eq!(world.agent(session).pid(), agent.pid());
    assert_eq!(agent.conversation(), conversation);
    assert_eq!(generation(world, session), 1);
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

fn stuck_items(world: &World, session: &str) -> Vec<Value> {
    let mut items = world.pending();
    items.retain(|item| item["kind"] == "stuck" && item["session"] == session);
    items
}

// VERIFIES refresh:session-or-user-decides
#[test]
fn session_or_user_decides() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let other = world.open_under(&captain, "worker-cart", "worker", &shop.dir);
    worker.start_turn("Look for the cause.");
    let (conversation, known) = (worker.conversation(), worker.messages().len());
    for session in [&captain, &general, &other] {
        let _ = session.run(&["refresh", "worker-login"]).refused();
    }
    goes_on(&world, "worker-login", &worker, &conversation);
    assert_eq!(world.session("worker-login")["state"], "working");
    assert_eq!(worker.messages().len(), known);

    // A superior proposes it in a message.
    let text = "info: a refresh fits here.";
    let _ = captain.run(&["message", "worker-login", text]).ok();
    let _ = worker.wait_for_message("a refresh fits here.");

    // The user asks, and the session decides on the point.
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

// VERIFIES refresh:work-is-never-cut
#[test]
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
    assert_eq!(world.session("worker-login")["state"], "working");

    // It finds the cause first, in this turn and in one more.
    worker.end_turn();
    world.wait_for_session("worker-login", "state", "idle");
    worker.start_turn("Go on.");
    world.wait_for_session("worker-login", "state", "working");
    worker.end_turn();
    world.wait_for_session("worker-login", "state", "idle");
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

// VERIFIES refresh:size-gives-one-notice
#[test]
fn size_gives_one_notice() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("conversation"));
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let count = || [&general, &captain, &worker].map(|agent| agent.messages().len());
    let turn = |agent: &Agent, session: &str, tokens: u64| {
        agent.start_turn("Go on.");
        agent.set_context_tokens(tokens);
        agent.end_turn();
        world.wait_for_session(session, "state", "idle");
    };
    let of_captain = |tokens| {
        turn(&captain, "captain-shop", tokens);
        wait_for("size in the list", || {
            (world.session("captain-shop")["context_tokens"] == tokens).then_some(())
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
    world.wait_for_session("silent", "state", "idle");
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
    world.wait_for_session("worker-login", "state", "idle");
    write(&two_gaps);
    let _ = refused(&["## Goal", "## Next steps"]);
    world.wait_for_session("worker-login", "state", "idle");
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

// VERIFIES refresh:refresh-needs-the-end-of-a-turn
#[test]
fn refresh_needs_the_end_of_a_turn() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    world.install_agent(&AgentProfile::new("heron").without("turn_ended"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let robin = open_silent(&world, &captain, "worker-robin", "robin", &shop.dir);
    let conversation = robin.conversation();
    robin.start_turn("Go on in a fresh context.");
    hand_off(&robin, &story("The cause is the cache."));
    let _ = robin.run(&["handoff", "check"]).ok();
    let _ = robin
        .run(&["refresh"])
        .refused()
        .error_says("agents-army agent settings");
    robin.end_turn();
    never_within(Duration::from_secs(1), "end of the conversation", || {
        (!robin.runs()).then_some(())
    });
    goes_on(&world, "worker-robin", &robin, &conversation);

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
    world.wait_for_session("captain-shop", "state", "idle");

    let seat = || {
        let session = world.session("captain-shop");
        let mut items = world.pending();
        items.retain(|item| item["session"] == "captain-shop");
        (
            ["name", "rank", "superior", "agent", "dir", "scope"]
                .map(|field| session[field].clone()),
            items,
            world.terminal.tab_of("captain-shop").window,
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
    world.wait_for_session("captain-shop", "state", "idle");
    wait_for_generation(&world, "captain-shop", 2);
    assert_ne!(next.conversation(), captain.conversation());
    assert_eq!(seat(), before);
    for name in workers {
        assert_eq!(world.session(name)["superior"], "captain-shop");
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

// VERIFIES refresh:stopped-refresh-waits
#[test]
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
    assert_eq!(item["title"], "draft: please also check");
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

// VERIFIES refresh:compaction-gives-the-story-back
#[test]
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
    let name = task["task"]["session"].as_str().unwrap().to_owned();
    world.wait_for_session(&name, "state", "idle");
    let first = world.agent(&name);
    accept(&first, "The cause is the cache.");
    first.end_turn();
    let worker = next_of(&world, &name, &first);
    world.wait_for_session(&name, "state", "idle");

    worker.compact();
    worker.start_turn("Go on.");
    let known = worker.context();
    let text = known
        .iter()
        .find(|entry| entry.text.contains("The cause is the cache."));
    let text = &text.expect("no story after the compaction").text;
    // The name of the session holds its rank and its task.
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

// VERIFIES refresh:earlier-generations-stay
#[test]
fn earlier_generations_stay() {
    let world = World::new();
    let shop = world.project("shop");
    let mut captain = world.open("captain-shop", "captain", &shop.dir);
    let list = |agent: &Agent| -> Vec<(u64, String)> {
        let list = agent.run(&["handoff", "list", "--json"]).ok().json();
        let entries = list["handoffs"].as_array().unwrap().iter();
        let mut entries: Vec<(u64, String)> = entries
            .map(|entry| {
                assert_eq!(entry["session"], "captain-shop");
                assert_eq!(entry["state"], "closed", "{entry}");
                let id = entry["id"].as_str().unwrap().to_owned();
                (entry["generation"].as_u64().unwrap(), id)
            })
            .collect();
        entries.sort_unstable();
        entries
    };
    let mut second = None;
    for part in 2..=5_u64 {
        accept(&captain, &format!("The mark is {part}."));
        captain.end_turn();
        captain = next_of(&world, "captain-shop", &captain);
        world.wait_for_session("captain-shop", "state", "idle");
        wait_for_generation(&world, "captain-shop", part);
        if part == 2 {
            second = list(&captain).pop();
        }
    }
    let kept = wait_for("three handoffs", || {
        Some(list(&captain)).filter(|kept| kept.len() == 3)
    });
    let numbers: Vec<u64> = kept.iter().map(|(number, _)| *number).collect();
    assert_eq!(numbers, [3, 4, 5]);
    let (number, deleted) = second.unwrap();
    assert_eq!(number, 2);
    let _ = captain.run(&["handoff", "show", &deleted]).refused();
    let text = captain.run(&["handoff", "list"]).ok();
    for (number, id) in kept {
        assert!(text.stdout.contains(&id), "no `{id}` in {text}");
        let _ = captain
            .run(&["handoff", "show", &id])
            .ok()
            .says(&format!("The mark is {number}."));
    }
}
