//! The rules of `docs/specs/SPEC-inbox.md`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use serde_json::{Value, json};

use crate::closing::{self, DRAFT, HARBOR};
use crate::dashboard::{
    self, BOXES, answer, change, changes_with, confirm, edit, end, escape, filter, go_to_box,
    holds_a_time, id_of, last_line, leave, new_part, open, open_item, script, script_item,
    see_the_summary, times_in, wait_for_the_prompt, wait_for_the_script, without_the_keys,
};
use crate::handoff::{self, ready};
use crate::support::{
    Agent, AgentProfile, BROWSER, Output, Project, Pty, WIDE, Wait, Way, World, look_until,
    never_within, wait_for, wait_up_to,
};
use crate::{messages, times};

/// The time in which something that must not come has to stay away.
const A_MOMENT: Duration = Duration::from_millis(500);
const ONE_SECOND: Duration = Duration::from_secs(1);

/// Ask a question with a context of its own, and give the id.
#[track_caller]
fn ask(agent: &Agent, question: &str, context: &str) -> String {
    let words = [
        "ask",
        question,
        "--context",
        "-",
        "--option",
        "the first way",
        "--option",
        "the second way",
    ];
    let output = agent.run_with_stdin(&words, context).ok();
    let id = output.stdout.trim().strip_prefix("id=");
    id.unwrap_or_else(|| panic!("no line `id=` in {output}"))
        .to_owned()
}

/// An item that waits, by its id.
fn item(world: &World, id: &str) -> Option<Value> {
    world.pending().into_iter().find(|item| item["id"] == id)
}

#[track_caller]
fn box_of(world: &World, id: &str) -> Value {
    item(world, id).map_or(Value::Null, |item| item["box"].clone())
}

/// Wait until an item is in a box. A message can arrive before its item moves.
#[track_caller]
fn wait_for_the_box(world: &World, id: &str, name: &str) {
    wait_for(&format!("{id} in the box {name}"), || {
        (box_of(world, id) == name).then_some(())
    });
}

/// The screen shows this within one second.
#[track_caller]
fn shows_at_once(inbox: &Pty, what: &str, fits: impl Fn(&str) -> bool) {
    wait_up_to(ONE_SECOND, what, || fits(&inbox.screen()).then_some(()));
}

/// The number that follows the name of a tab.
fn count_of(screen: &str, tab: &str) -> Option<usize> {
    let text = screen.to_lowercase();
    let (_, after) = text.split_once(tab)?;
    let digits: String = after
        .trim_start_matches(|letter: char| !letter.is_ascii_digit())
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// The place of the first line that holds a text, counted from 0.
fn row_of(inbox: &Pty, text: &str) -> usize {
    wait_for(&format!("line with `{text}`"), || {
        inbox.lines().iter().position(|line| line.contains(text))
    })
}

/// The user starts a script, and the dashboard closes.
#[track_caller]
fn start(world: &World, slug: &str) {
    let inbox = open_item(world, id_of(&script_item(world, slug)), slug);
    inbox.keys("r");
    wait_for("start of the script", || {
        (script(world, slug)["state"] != "waiting").then_some(())
    });
    end(&inbox);
}

/// Whether a value is a date and a time in UTC, such as `2026-12-28T09:12:00Z`.
fn is_a_time(value: &Value) -> bool {
    let text = value.as_str().unwrap_or_default();
    let form = "0000-00-00T00:00:00Z";
    let number = |from: usize| text[from..from + 2].parse().unwrap_or(99);
    text.len() == form.len()
        && text
            .bytes()
            .zip(form.bytes())
            .all(|(byte, form)| match form {
                b'0' => byte.is_ascii_digit(),
                other => byte == other,
            })
        && (1..=12).contains(&number(5))
        && (1..=31).contains(&number(8))
        && number(11) < 24
        && number(14) < 60
        && number(17) <= 60
}

// VERIFIES inbox:one-place-for-everything
#[test]
#[ignore = "Everything that waits is in one place: needs `agents-army close`, `agents-army script`, `agents-army message user`, and the dashboard"]
fn one_place_for_everything() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let first = ask(&captain, "Which door?", "The house has a red wall.");
    let second = ask(&captain, "Which roof?", "The house has a flat top.");

    // Without an id, the oldest item is selected.
    let inbox = open(&world, &[]);
    inbox
        .shows("Which door?")
        .shows("The house has a red wall.");
    leave(&inbox);
    let inbox = open(&world, &[&second]);
    inbox
        .shows("The house has a flat top.")
        .shows("Which door?");

    let _ = ask(&worker, "Which lamp?", "The house has no light.");
    shows_at_once(&inbox, "third item", |screen| {
        screen.contains("Which lamp?")
    });
    worker.send_script("push-it", &["push"]);
    shows_at_once(&inbox, "script", |screen| screen.contains("push-it"));
    let _ = captain.run(&["message", "user", "info: it works"]).ok();
    shows_at_once(&inbox, "message", |screen| screen.contains("it works"));
    worker.wait_for_the_user(Wait::Permission);
    let _ = world.wait_for_item("stuck", Some("worker-shop"));
    shows_at_once(&inbox, "stuck soldier", |screen| {
        count_of(screen, "stuck") == Some(1)
    });

    // The machine output holds the same items.
    let pending = world.user(&["pending", "--json"]).ok().json();
    assert_eq!(pending["schema_version"], 1);
    let items = pending["items"].as_array().unwrap();
    assert_eq!(items.len(), 6, "{pending:#}");
    for (kind, letter, soldier, title) in [
        ("decision", 'd', "captain-shop", "Which door?"),
        ("decision", 'd', "captain-shop", "Which roof?"),
        ("decision", 'd', "worker-shop", "Which lamp?"),
        ("script", 's', "worker-shop", "push-it: The test."),
        ("message", 'm', "captain-shop", "info: it works"),
        ("stuck", 'w', "worker-shop", "permission: worker-shop"),
    ] {
        let mut found = items.iter().filter(|item| item["title"] == title);
        let item = found
            .next()
            .unwrap_or_else(|| panic!("no `{title}` in {pending:#}"));
        assert_eq!(item["kind"], kind);
        assert_eq!(item["box"], "inbox");
        assert_eq!(item["soldier"], soldier);
        assert_eq!(item.get("mark"), Some(&Value::Null), "{item:#}");
        assert!(is_a_time(&item["since"]), "{item:#}");
        // Only a failure can come again.
        assert_eq!(item.get("last"), Some(&Value::Null), "{item:#}");
        let number = id_of(item).strip_prefix(letter).unwrap_or_default();
        assert!(number.parse::<u32>().is_ok(), "{item:#}");
    }

    let _ = world.user(&["answer", &first, "1"]).ok();
    shows_at_once(&inbox, "list without the answered item", |screen| {
        !screen.contains("Which door?")
    });

    // The selected item stayed the same.
    inbox.shows("The house has a flat top.");
    let screen = inbox.screen();
    assert!(!screen.contains("The house has a red wall."), "{screen}");
    assert!(!screen.contains("The house has no light."), "{screen}");
    a_number_is_used_once();
}

fn number_of(id: &str, letter: char) -> u32 {
    let number = id.strip_prefix(letter).and_then(|text| text.parse().ok());
    number.unwrap_or_else(|| panic!("`{id}` is no `{letter}<number>`"))
}

/// The item with the highest number is gone, and the service starts again. The
/// next item of the letter still gets a higher number.
#[track_caller]
fn a_number_is_used_once() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let gone = |id: &str| {
        wait_for(&format!("end of the item `{id}`"), || {
            item(&world, id).is_none().then_some(())
        });
    };
    let message = || {
        let _ = captain.run(&["message", "user", "info: it works"]).ok();
        let item = world.wait_for_item("message", Some("captain-shop"));
        id_of(&item).to_owned()
    };
    let stuck = || {
        captain.wait_for_the_user(Wait::Permission);
        let item = world.wait_for_item("stuck", Some("captain-shop"));
        id_of(&item).to_owned()
    };
    let mut last = [0; 4];
    for round in 0..3 {
        let m = message();
        let inbox = open(&world, &["--tab", "messages"]);
        let _ = inbox.shows("it works");
        inbox.keys("x");
        gone(&m);
        inbox.close();
        let w = stuck();
        world.terminal.tab_of("captain-shop").main().keys("y");
        gone(&w);
        let d = captain.ask("Which door?");
        let _ = captain
            .run(&["close", &d, "--result", "The left one."])
            .ok();
        gone(&d);
        let s = captain.send_script("push-it", &["true"]);
        for verb in ["withdraw", "done"] {
            let _ = captain.run(&["script", verb, "push-it"]).ok();
        }
        gone(&s);
        let new = [
            number_of(&m, 'm'),
            number_of(&w, 'w'),
            number_of(&d, 'd'),
            number_of(&s, 's'),
        ];
        for (new, last) in new.iter().zip(&last) {
            assert!(new > last, "{new} after {last} in round {round}");
        }
        last = new;
        if round == 0 {
            world.service.stop();
            world.start_service();
        } else {
            world.service.crash();
        }
    }
}

// VERIFIES inbox:one-place-for-everything
#[test]
fn a_number_of_a_stuck_item_never_comes_back() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let mut last = 0;
    for _ in 0..3 {
        captain.wait_for_the_user(Wait::Permission);
        let stuck = world.wait_for_item("stuck", Some("captain-shop"));
        world.terminal.tab_of("captain-shop").main().keys("y");
        let id = id_of(&stuck);
        wait_for("end of the item", || {
            item(&world, id).is_none().then_some(())
        });
        let number = number_of(id, 'w');
        assert!(number > last, "{number} after {last}");
        last = number;
        world.service.stop();
        world.start_service();
    }
    // The program makes the item of a failure itself.
    let _ = captain.run_with_stdin(&["event", "swim"], "{}").ok();
    let failure = world.wait_for_item("stuck", Some("captain-shop"));
    let number = number_of(id_of(&failure), 'w');
    assert!(number > last, "{number} after {last}");
}

// VERIFIES inbox:one-place-for-everything
#[test]
#[ignore = "Everything that waits is in one place: needs the dashboard"]
fn a_named_item_is_open_at_the_start() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let items = [
        ("Which door?", "The house has a red wall."),
        ("Which roof?", "Both are dry."),
        ("Which lamp?", "The hall is dark."),
    ];
    let ids = items.map(|(question, context)| ask(&captain, question, context));
    let shows_only = |words: &[&str], number: usize| {
        let inbox = open(&world, words);
        inbox.shows(items[number].1);
        for (question, context) in items {
            inbox.shows(question);
            if context != items[number].1 {
                inbox.hides(context);
            }
        }
        leave(&inbox);
    };
    for (number, id) in ids.iter().enumerate() {
        shows_only(&[id], number);
    }
    // With no id, it is the oldest one.
    shows_only(&[], 0);
}

/// The dashboard with these words shows each of the first titles, and none of
/// the others.
#[track_caller]
fn shows_only(world: &World, words: &[&str], shown: &[&str], hidden: &[&str]) {
    let inbox = open(world, words);
    for title in shown {
        inbox.shows(title);
    }
    for title in hidden {
        inbox.hides(title);
    }
    leave(&inbox);
}

// VERIFIES inbox:one-place-for-everything
#[test]
#[ignore = "Everything that waits is in one place: needs `agents-army close`, the dashboard, and `agents-army script`"]
fn a_named_item_opens_its_box_and_its_tab() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let [open_one, sent, closed] = [
        ("Which open one?", "The door is red."),
        ("Which sent one?", "The roof is flat."),
        ("Which closed one?", "The lamp is dark."),
    ]
    .map(|(question, context)| ask(&captain, question, context));
    let _ = world.user(&["answer", &sent, "1"]).ok();
    let words = ["close", &closed, "--result", "It is over."];
    let _ = captain.run(&words).ok();
    worker.send_script("push-it", &["push"]);
    let all = ["Which open one?", "push-it", "The door is red."];
    let others = ["Which sent one?", "Which closed one?"];
    shows_only(&world, &[&open_one], &all, &others);
    let open_ones = ["Which open one?", "push-it"];
    let shown = ["Which sent one?", "The roof is flat."];
    shows_only(&world, &[&sent], &shown, &open_ones);
    let shown = ["Which closed one?", "The lamp is dark."];
    shows_only(&world, &[&closed], &shown, &open_ones);

    // The tab of the kind opens, and in place of another one the tab `all`.
    let own = ["Which open one?", "The door is red."];
    let decisions = [&open_one, "--tab", "decisions"];
    shows_only(&world, &decisions, &own, &["push-it"]);
    let scripts = [&open_one, "--tab", "scripts"];
    shows_only(&world, &scripts, &all, &others);
}

// VERIFIES inbox:one-place-for-everything
#[test]
#[ignore = "Everything that waits is in one place: needs `agents-army handoff` and the dashboard"]
fn an_id_of_no_item_opens_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = captain.ask("Which door?");
    let line = "info: The door is red.";
    let _ = captain.run(&["message", "worker-shop", line]).ok();
    let message = messages::entry_with(&captain, line);
    let message = id_of(&message);
    let handoff = handoff::new(&captain, "refresh");
    for (id, command) in [
        ("d99", None),
        (message, Some("agents-army message show")),
        (&handoff, Some("agents-army handoff show")),
    ] {
        let output = world.user(&["inbox", id]).refused().error_says(id);
        assert_eq!(output.stderr.trim().lines().count(), 1, "{output}");
        if let Some(command) = command {
            let _ = output.error_says(&format!("{command} {id}"));
        }
        let terminal = world.in_terminal(&["agents-army", "inbox", id]);
        assert_eq!(terminal.wait_for_the_end(), 1, "for {id}");
        let screen = terminal.screen();
        assert!(!screen.contains("Which door?"), "{screen}");
    }
    for id in ["roof", "7", "d", "z3", "d3x"] {
        let _ = world.user(&["inbox", id]).ends_with(2);
    }
}

// VERIFIES inbox:one-place-for-everything
#[test]
#[ignore = "Everything that waits is in one place: needs the dashboard"]
fn a_named_draft_opens_its_box() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = ask(&captain, "Which open one?", "The door is red.");
    let draft = ask(&captain, "Which draft?", "The roof is flat.");
    let inbox = open_item(&world, &draft, "Which draft?");
    inbox.keys("e");
    change(&world, |text| {
        text.replace("the first way", "the third way")
    });
    wait_for_the_box(&world, &draft, "drafts");
    end(&inbox);
    let shown = ["Which draft?", "the third way"];
    shows_only(&world, &[&draft], &shown, &["Which open one?"]);
}

// VERIFIES inbox:one-place-for-everything
#[test]
#[ignore = "Everything that waits is in one place: needs the dashboard and `agents-army script`"]
fn a_named_script_opens_its_box() {
    let world = World::new();
    world.install_command("build");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = captain.ask("Which open one?");
    captain.send_script("build-it", &["build"]);
    let item = script_item(&world, "build-it");
    start(&world, "build-it");
    wait_for_the_script(&world, "build-it", "running");
    let command = world.running_command("build");
    let inbox = open(&world, &[id_of(&item)]);
    inbox.shows("build-it").hides("Which open one?");
    end(&inbox);
    command.end(0);
}

// VERIFIES inbox:tabs-split-the-kinds
#[test]
#[ignore = "A tab shows one kind of item: needs `agents-army script`, `agents-army message user`, and the dashboard"]
fn tabs_split_the_kinds() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    for number in 1..=12 {
        worker.send_script(&format!("push-{number}"), &["push"]);
    }
    let _ = captain.ask("Which door?");
    let _ = captain.run(&["message", "user", "info: it works"]).ok();
    let other = world.open_under(&captain, "worker-two", "worker", &shop.dir);
    other.wait_for_the_user(Wait::Menu);
    let _ = world.wait_for_item("stuck", Some("worker-two"));

    let tabs = [
        ("all", 15, "Which door?"),
        ("decisions", 1, "Which door?"),
        ("scripts", 12, "push-7"),
        ("stuck", 1, "worker-two"),
        ("reboot", 0, ""),
        ("messages", 1, "it works"),
    ];
    let titles = ["Which door?", "push-7", "worker-two", "it works"];
    let is_open = |inbox: &Pty, number: usize| {
        let (_, _, own) = tabs[number];
        for title in titles {
            if number == 0 || title == own {
                inbox.shows(title);
            } else {
                inbox.hides(title);
            }
        }
    };
    for (number, (tab, ..)) in tabs.iter().enumerate() {
        let inbox = open(&world, &["--tab", tab]);
        for (tab, count, _) in tabs {
            inbox.wait_until(&format!("{count} for {tab}"), |screen| {
                count_of(screen, tab) == Some(count)
            });
        }
        is_open(&inbox, number);
        leave(&inbox);
    }
    let _ = world.user(&["inbox", "--tab", "birds"]).ends_with(2);

    let inbox = open(&world, &[]);
    is_open(&inbox, 0);
    for number in [2, 3, 6, 5, 4, 1] {
        inbox.keys(&number.to_string());
        is_open(&inbox, number - 1);
    }
    for number in [1, 2, 3] {
        inbox.keys("\t");
        is_open(&inbox, number);
    }
    for number in [2, 1] {
        inbox.keys("\x1b[Z");
        is_open(&inbox, number);
    }
}

/// Bring items into each box. Give the closed question, and the box and the name
/// of each item.
#[track_caller]
fn fill_the_boxes(
    world: &World,
    captain: &Agent,
    worker: &Agent,
    stuck: &Agent,
) -> (String, Vec<(&'static str, String)>) {
    // `Done`: a closed question, an ended script, and a blocked one.
    let closed = captain.ask("Which closed one?");
    let words = ["close", &closed, "--result", "It is over."];
    let _ = captain.run(&words).ok();
    worker.send_script("fail-it", &["fail"]);
    let steps = "version: 1\nreason: \"The test.\"\nsteps:\n  - run: [build]\n";
    let words = ["script", "new", "blocked-it", "-", "--needs", "fail-it"];
    let _ = worker.run_with_stdin(&words, steps).ok();
    start(world, "fail-it");
    start(world, "blocked-it");
    world.running_command("fail").end(1);
    wait_for_the_script(world, "blocked-it", "blocked");
    see_the_summary(world, "blocked-it");
    // `Queue`: two scripts that run, and one that waits for its turn. They keep
    // the queue busy, so no summary comes.
    for slug in ["running-it", "second-it", "queued-it"] {
        worker.send_script(slug, &["build"]);
    }
    start(world, "running-it");
    // `Sent`: an answered question, a held script, and a handoff that waits.
    let sent = captain.ask("Which sent one?");
    let _ = world.user(&["answer", &sent, "1"]).ok();
    // The check of this one gets stricter after the script arrived.
    world.configure("[run]\njobs = 2\n\n[scripts.checks]\n\"command/left-behind\" = \"off\"\n");
    let push = steps.replace("[build]", "[setsid, build]");
    let _ = worker
        .run_with_stdin(&["script", "new", "held-it", "-"], &push)
        .ok();
    world.configure("[run]\njobs = 2\n");
    start(world, "held-it");
    wait_for_the_script(world, "held-it", "held");
    let _ = ready(captain, "reboot");
    start(world, "second-it");
    start(world, "queued-it");
    // `Drafts`: an edit that nobody submitted.
    let draft = captain.ask("Which draft?");
    let inbox = open_item(world, &draft, "Which draft?");
    inbox.keys("e");
    change(world, |text| text.replace("the first way", "the third way"));
    wait_for_the_box(world, &draft, "drafts");
    inbox.close();
    // `Inbox`: what waits for the user.
    let _ = captain.ask("Which open one?");
    worker.send_script("waiting-it", &["build"]);
    let _ = captain.run(&["message", "user", "info: it works"]).ok();
    stuck.wait_for_the_user(Wait::Dialog);
    let _ = world.wait_for_item("stuck", Some("worker-stuck"));

    let known = [
        ("Inbox", "Which open one?"),
        ("Inbox", "waiting-it"),
        ("Inbox", "info: it works"),
        ("Inbox", "worker-stuck"),
        ("Drafts", "Which draft?"),
        ("Queue", "running-it"),
        ("Queue", "second-it"),
        ("Queue", "queued-it"),
        ("Sent", "Which sent one?"),
        ("Sent", "held-it"),
        // The title of a handoff is the first line of its goal.
        ("Sent", "The screen shows the shop."),
        ("Done", "Which closed one?"),
        ("Done", "fail-it"),
        ("Done", "blocked-it"),
    ]
    .map(|(place, name)| (place, name.to_owned()));
    (closed, known.to_vec())
}

// VERIFIES inbox:boxes-follow-the-state
#[test]
#[ignore = "An item is in one of five boxes: needs `agents-army close`, `agents-army reply`, `agents-army script`, `agents-army message user`, `agents-army handoff`, the item for work after a reboot, and the dashboard"]
fn boxes_follow_the_state() {
    let world = World::new();
    for command in ["build", "fail"] {
        world.install_command(command);
    }
    world.configure("[run]\njobs = 2\n");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let stuck = world.open_under(&captain, "worker-stuck", "worker", &shop.dir);

    let (closed, known) = fill_the_boxes(&world, &captain, &worker, &stuck);
    for name in BOXES {
        let inbox = open(&world, &[]);
        go_to_box(&inbox, name);
        for (_, text) in known.iter().filter(|(place, _)| *place == name) {
            inbox.shows(text);
        }
        let mut others = known.iter().filter(|(place, _)| *place != name);
        let screen = inbox.screen();
        let other = others.find(|(_, text)| screen.contains(text));
        assert_eq!(other, None, "in {name}:\n{screen}");
        inbox.close();
    }
    let items = world.pending();
    for (place, text) in &known {
        let titles = [
            text.clone(),
            format!("{text}: The test."),
            format!("dialog: {text}"),
        ];
        let is_it = |item: &&Value| titles.iter().any(|title| item["title"] == **title);
        let found: Vec<&Value> = items.iter().filter(is_it).collect();
        if *place == "Done" {
            assert!(found.is_empty(), "{found:#?}");
        } else {
            assert_eq!(found.len(), 1, "for `{text}`: {items:#?}");
            assert_eq!(found[0]["box"], place.to_lowercase(), "for `{text}`");
        }
    }

    // A closed item keeps its history.
    let inbox = open(&world, &["--tab", "decisions"]);
    go_to_box(&inbox, "Done");
    inbox.shows("Which closed one?").hides("Which sent one?");
    let before = inbox.screen();
    inbox.keys("h");
    inbox.wait_until("history of the closed question", |screen| {
        let new = new_part(&before, screen);
        new.contains("captain-shop") && holds_a_time(&new)
    });
    inbox.close();
    assert_eq!(item(&world, &closed), None);

    // A reply of the soldier brings an item back.
    let question = captain.ask("What does it cost?");
    dashboard::send_a_message(
        &world,
        &question,
        "What does it cost?",
        "In coins?",
        &captain,
    );
    wait_for_the_box(&world, &question, "sent");
    let _ = captain.run(&["reply", &question, "Five coins."]).ok();
    assert_eq!(box_of(&world, &question), "inbox");
    let inbox = open_item(&world, &question, "What does it cost?");
    inbox.shows("Five coins.");
    assert!(row_of(&inbox, "In coins?") < row_of(&inbox, "Five coins."));
    inbox.close();

    // The user ends a message.
    let message = world.wait_for_item("message", Some("captain-shop"));
    let inbox = open(&world, &["--tab", "messages"]);
    inbox.shows("it works");
    inbox.keys("x");
    inbox.hides("it works");
    wait_for("list without the message", || {
        item(&world, id_of(&message)).is_none().then_some(())
    });
    // The tab of the messages shows no script.
    go_to_box(&inbox, "Done");
    inbox.shows("it works");
}

// VERIFIES inbox:item-opens-beside-the-list
#[test]
#[ignore = "The selected item shows in full: needs `agents-army reply` and the dashboard"]
fn item_opens_beside_the_list() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let door = ask(&captain, "Which door?", "The house has a red wall.");
    let _ = captain.run(&["reply", &door, "It opens to the lake."]).ok();
    let lines: Vec<String> = (1..=40).map(|line| format!("Part {line}.")).collect();
    let long = ask(&captain, "Which roof?", &lines.join("\n\n"));

    let inbox = open(&world, &[]);
    inbox
        .shows("The house has a red wall.")
        .shows("Which roof?");
    for text in [
        "the first way",
        "the second way",
        "Notes",
        "It opens to the lake.",
    ] {
        inbox.shows(text);
    }
    inbox.keys("j");
    inbox.shows("Part 1.").hides("The house has a red wall.");
    // The list stays beside the text.
    let beside = |inbox: &Pty| {
        let lines = inbox.lines();
        let mut starts = lines.iter().filter_map(|line| line.find("Part "));
        starts.all(|start| start > 10) && inbox.screen().contains("Which door?")
    };
    assert!(beside(&inbox), "{}", inbox.screen());

    let scroll_down = |inbox: &Pty, step: &str| {
        inbox.hides("the second way");
        wait_for("end of the item", || {
            if !inbox.screen().contains("the second way") {
                inbox.keys(step);
            }
            let screen = inbox.screen();
            (screen.contains("the second way") && !screen.contains("Part 1.")).then_some(())
        });
        assert!(inbox.screen().contains("Which door?"));
    };
    scroll_down(&inbox, "\x04");
    wait_for("start of the item", || {
        inbox.keys("\x15");
        inbox.screen().contains("Part 1.").then_some(())
    });
    inbox.close();
    // The wheel does the same.
    let inbox = open_item(&world, &long, "Which roof?");
    inbox.shows("Part 1.");
    scroll_down(&inbox, "\x1b[<65;120;20M");
    inbox.close();

    // The arrows and a click select too.
    let inbox = open(&world, &[]);
    inbox.shows("The house has a red wall.");
    inbox.keys("\x1b[B");
    inbox.shows("Part 1.");
    inbox.keys("\x1b[A");
    inbox.shows("The house has a red wall.");
    let row = row_of(&inbox, "Which roof?") + 1;
    inbox.keys(&format!("\x1b[<0;12;{row}M\x1b[<0;12;{row}m"));
    inbox.shows("Part 1.");
    inbox.keys("k");
    inbox.shows("The house has a red wall.");
}

// VERIFIES inbox:filter-narrows-the-list
#[test]
#[ignore = "A filter narrows the list: needs the dashboard"]
fn filter_narrows_the_list() {
    let world = World::new();
    let shop = world.project("shop");
    let mut ids = Vec::new();
    for number in 1..=6 {
        let name = if number == 1 {
            "captain-shop".to_owned()
        } else {
            format!("captain-{number}")
        };
        let dir = match number {
            1 => shop.dir.clone(),
            _ => world.project(&format!("house{number}")).dir,
        };
        let captain = world.open(&name, "captain", &dir);
        for title in ["door", "lamp", "roof"] {
            ids.push(captain.ask(&format!("Which {title} of {number}?")));
        }
        if number > 4 {
            ids.push(captain.ask(&format!("Is the shop open on day {number}?")));
        }
    }
    assert_eq!(ids.len(), 20);

    let inbox = open(&world, &[]);
    inbox.shows("Which lamp of 2?");
    inbox.keys("/shop");
    let narrow = |inbox: &Pty| {
        inbox.hides("Which lamp of 2?").hides("captain-3");
        for title in ["door of 1?", "lamp of 1?", "roof of 1?"] {
            inbox.shows(title);
        }
        for day in ["on day 5?", "on day 6?"] {
            inbox.shows(day);
        }
        inbox.hides("Which roof of 6?").hides("Which roof of 5?");
    };
    narrow(&inbox);
    // The keys of the list work again, and the filter stays.
    inbox.keys("\r");
    narrow(&inbox);
    inbox.keys("]");
    inbox.hides("door of 1?");
    inbox.keys("[");
    narrow(&inbox);
    changes_with(&inbox, "/");
    escape(&inbox);
    inbox.shows("Which lamp of 2?");
    // `esc` in the list clears a filter that stayed, too.
    filter(&inbox, "shop");
    narrow(&inbox);
    escape(&inbox);
    inbox.shows("Which lamp of 2?");
    leave(&inbox);

    // The id and the title count too.
    let inbox = open(&world, &[]);
    filter(&inbox, "lamp of 4");
    inbox
        .shows("Which lamp of 4?")
        .hides("Which door of 4?")
        .hides("Which lamp of 3?");
    leave(&inbox);
    let inbox = open(&world, &[]);
    filter(&inbox, &ids[19]);
    inbox.shows("on day 6?").hides("on day 5?");
}

/// Whether a program has a connection to a socket now.
fn has_a_connection(socket: &Path) -> bool {
    let socket = socket.to_string_lossy();
    let all = fs::read_to_string("/proc/net/unix").unwrap();
    all.lines().any(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        words.get(5) == Some(&"03") && words.get(7) == Some(&&*socket)
    })
}

// VERIFIES inbox:item-opens-in-the-editor
#[test]
#[ignore = "An item opens in the editor of the user: needs `agents-army reply` and the dashboard"]
fn item_opens_in_the_editor() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = ask(&captain, "Which roof?", "The house has a flat top.");
    // Each of these editors tells its name, and then it is `quill`.
    for name in ["pen", "brush", "vi"] {
        let used = world.path("~/used").display().to_string();
        let text = format!("echo {name} >> '{used}'\nexec quill \"$@\"\n");
        world.install_shell_program(name, &text);
    }
    let cases: [(&[&str], &str); 3] = [
        (&["env", "VISUAL=pen", "EDITOR=brush"], "pen"),
        (&["env", "-u", "VISUAL", "EDITOR=brush"], "brush"),
        (&["env", "-u", "VISUAL", "-u", "EDITOR"], "vi"),
    ];
    for (words, name) in cases {
        let inbox = world.in_terminal(&[words, &["agents-army", "inbox", &id]].concat());
        dashboard::is_open(&inbox);
        inbox.shows("The house has a flat top.");
        inbox.keys("e");
        let editor = world.editor();
        let file = editor.file();
        assert_eq!(
            file.file_name().unwrap().to_str(),
            Some(&*format!("{id}.md"))
        );
        let text = editor.read();
        let mut rest = text.as_str();
        for part in [
            &*format!("# {id}: Which roof?"),
            "## Context",
            "The house has a flat top.",
            "## Options",
            "the first way",
            "the second way",
            "## Notes",
            "## Messages",
        ] {
            let place = rest.find(part);
            rest = &rest[place.unwrap_or_else(|| panic!("no `{part}` in its place in {text}"))..];
        }
        assert_eq!(world.read("~/used").lines().last(), Some(name));
        // A change shows when the dashboard is back.
        let mine = format!("The user came with {name}.");
        editor.save(&text.replace("## Messages", &format!("{mine}\n\n## Messages")));
        editor.close();
        inbox.shows(&mine);
        leave(&inbox);
    }

    // A reply during the edit waits for its end.
    let id = ask(&captain, "Which door?", "The house has no door.");
    let inbox = open_item(&world, &id, "Which door?");
    inbox.keys("e");
    let editor = world.editor();
    let mine = editor
        .read()
        .replace("## Messages", "I like a round one.\n\n## Messages");
    editor.save(&mine);
    let reply = captain.start(&["reply", &id, "A round one costs more."], "");
    let socket = world.runtime_dir().join("soldiers/captain-shop/sock");
    thread::scope(|scope| {
        let reply = scope.spawn(|| reply.wait().ok());
        wait_for("reply at the service", || {
            (reply.is_finished() || has_a_connection(&socket)).then_some(())
        });
        never_within(A_MOMENT, "a change of the open file", || {
            let text = editor.read();
            (text != mine).then_some(text)
        });
        editor.close();
    });
    inbox.shows("I like a round one.");
    inbox.close();
    let inbox = open_item(&world, &id, "Which door?");
    let mut shown = String::new();
    wait_for("reply", || {
        shown += &inbox.screen();
        inbox.keys("\x04");
        shown.contains("A round one costs more.").then_some(())
    });
    let place = |text| shown.find(text);
    let mine = place("I like a round one.").expect("the text of the user");
    assert!(Some(mine) < place("A round one costs more."), "{shown}");
    inbox.keys("e");
    let editor = world.editor();
    assert!(editor.read().contains("I like a round one."));
    editor.close();
}

/// The user edits the selected item: one more text stands in its context.
#[track_caller]
fn adds_a_text(world: &World, inbox: &Pty, after: &str, text: &str) {
    inbox.keys("e");
    change(world, |item| {
        item.replace(after, &format!("{after}\n\n{text}"))
    });
    dashboard::is_open(inbox);
    inbox.shows(text);
}

// VERIFIES inbox:item-opens-in-the-editor
#[test]
#[ignore = "An item opens in the editor of the user: needs the dashboard and `agents-army script`"]
fn the_next_key_after_an_edit_counts_for_the_item() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let door = ask(&captain, "Which door?", "The house has a red wall.");
    let roof = ask(&captain, "Which roof?", "Both are dry.");
    captain.send_script("push-it", &["push"]);
    let _ = script_item(&world, "push-it");
    let inbox = open(&world, &[&door, "--tab", "decisions"]);
    inbox.shows("The house has a red wall.");

    // An edit that changes nothing moves nothing.
    inbox.keys("e");
    world.editor().close();
    dashboard::is_open(&inbox);
    inbox
        .shows("The house has a red wall.")
        .shows("Which roof?");
    assert_eq!(box_of(&world, &door), "inbox");

    // The item is in `Drafts` now, and the dashboard goes there with it.
    adds_a_text(&world, &inbox, "a red wall.", "Mend the bell first.");
    assert_eq!(box_of(&world, &door), "drafts");
    inbox.hides("Which roof?");
    let before = inbox.screen();
    changes_with(&inbox, "s");
    let question = new_part(&before, &inbox.screen());
    assert!(question.contains("Mend the bell first."), "{question}");
    confirm(&inbox);
    let _ = captain.wait_for_message("Mend the bell first.");
    wait_for_the_box(&world, &door, "sent");
    assert_eq!(box_of(&world, &roof), "inbox");

    // The tab is still the one of the decisions.
    changes_with(&inbox, "[");
    inbox.shows("Which roof?").hides("push-it");
    leave(&inbox);
}

// VERIFIES inbox:item-opens-in-the-editor
#[test]
#[ignore = "An item opens in the editor of the user: needs the dashboard"]
fn an_edited_item_stays_open_under_a_filter() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = ask(&captain, "Which roof?", "Both are dry.");
    let door = ask(&captain, "Which door?", "The house has a red wall.");
    let inbox = open(&world, &[]);
    inbox.shows("Which roof?");
    filter(&inbox, "door");
    inbox
        .hides("Which roof?")
        .shows("The house has a red wall.");

    // The new title has no `door`.
    inbox.keys("e");
    change(&world, |item| item.replace("Which door?", "Which gate?"));
    dashboard::is_open(&inbox);
    inbox
        .shows("Which gate?")
        .shows("The house has a red wall.");
    inbox.keys("s");
    confirm(&inbox);
    let _ = captain.wait_for_message("Which gate?");
    wait_for_the_box(&world, &door, "sent");
    leave(&inbox);
}

// VERIFIES inbox:item-opens-in-the-editor
#[test]
#[ignore = "An item opens in the editor of the user: needs the dashboard"]
fn the_next_draft_is_open_after_an_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let items = [
        ("Which door?", "The house has a red wall."),
        ("Which roof?", "Both are dry."),
        ("Which lamp?", "The hall is dark."),
    ];
    let ids = items.map(|(question, context)| {
        let id = ask(&captain, question, context);
        let inbox = open(&world, &[&id]);
        inbox.shows(context);
        adds_a_text(&world, &inbox, context, "Mend the bell first.");
        end(&inbox);
        id
    });
    let inbox = open(&world, &[&ids[1]]);
    let is_open = |number: usize| {
        inbox.shows(items[number].1);
        for (other, (_, context)) in items.iter().enumerate() {
            if other != number {
                inbox.hides(context);
            }
        }
    };
    let submit = |number: usize| {
        inbox.keys("s");
        confirm(&inbox);
        wait_for_the_box(&world, &ids[number], "sent");
        inbox.hides(items[number].0);
    };
    is_open(1);
    submit(1);
    is_open(2);
    // No item follows the last one.
    submit(2);
    is_open(0);
    leave(&inbox);
}

// VERIFIES inbox:edit-can-be-the-answer
#[test]
#[ignore = "An edit of the file is an answer: needs the dashboard"]
fn edit_can_be_the_answer() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = ask(&captain, "Which roof?", "The house has a flat top.");
    let inbox = open_item(&world, &id, "Which roof?");
    inbox.keys("e");
    change(&world, |text| {
        text.replace("the first way", "a boat to the lake")
            .replace("## Messages", "Take the big hammer.\n\n## Messages")
    });
    wait_for_the_box(&world, &id, "drafts");
    inbox.close();
    let messages = captain.messages().len();

    // The difference shows on request, and at the confirmation.
    let inbox = open_item(&world, &id, "Which roof?");
    let shows_the_difference = |key: &str| {
        let before = inbox.screen();
        inbox.keys(key);
        inbox.wait_until("difference", |screen| {
            let parts = [
                "the first way",
                "a boat to the lake",
                "Take the big hammer.",
            ];
            screen != before && parts.iter().all(|part| screen.contains(part))
        });
    };
    inbox.shows("The house has a flat top.");
    shows_the_difference("d");
    escape(&inbox);
    for key in ["\r", "n", "\x1b"] {
        shows_the_difference("s");
        changes_with(&inbox, key);
        never_within(A_MOMENT, "an answer", || {
            (box_of(&world, &id) != "drafts").then_some(())
        });
    }
    assert_eq!(captain.messages().len(), messages);
    shows_the_difference("s");
    // Each other key does nothing.
    inbox.keys("x");
    never_within(A_MOMENT, "an answer", || {
        (box_of(&world, &id) != "drafts").then_some(())
    });
    confirm(&inbox);
    let news = times::without_the_time(&captain.wait_for_message("Take the big hammer."));
    assert!(news.contains("a boat to the lake"), "{news}");
    assert!(news.contains(&id), "{news}");
    let first =
        format!("[answer to {id} from the user]\nquestion:\n> Which roof?\nanswer: edited\n> ");
    assert!(news.contains(&first), "{news}");
    // Nothing else of the item is in the difference.
    assert!(!news.contains("The house has a flat top."), "{news}");
    assert!(!news.contains("the second way"), "{news}");
    wait_for_the_box(&world, &id, "sent");
    // It was the final answer.
    let _ = world.user(&["answer", &id, "1"]).refused();
    inbox.close();

    // The other key takes the number of an option.
    let id = ask(&captain, "Which wall?", "The house has no wall.");
    let inbox = open_item(&world, &id, "Which wall?");
    inbox.keys("a2\x1b");
    never_within(A_MOMENT, "an answer", || {
        (box_of(&world, &id) != "inbox").then_some(())
    });
    answer(&inbox, "2");
    let news = captain.wait_for_message("the second way");
    assert!(!news.contains("the first way"), "{news}");
    wait_for_the_box(&world, &id, "sent");
    inbox.close();

    // An open question takes a text.
    let words = ["ask", "Which name?", "--context", "It has none.", "--open"];
    let output = captain.run(&words).ok();
    let id = output.stdout.trim().trim_start_matches("id=").to_owned();
    let inbox = open_item(&world, &id, "Which name?");
    answer(&inbox, "The heron");
    let _ = captain.wait_for_message("answer:\n> The heron");
    wait_for_the_box(&world, &id, "sent");
}

// VERIFIES inbox:message-keeps-the-item-open
#[test]
#[ignore = "A message keeps the item open: needs the dashboard"]
fn message_keeps_the_item_open() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = [
        "task",
        "add",
        "build-it",
        "--summary",
        "A roof.",
        "--order",
        "Build it.",
        "--done-when",
        "It is dry.",
    ];
    let _ = captain.run(&words).ok();
    let words = [
        "ask",
        "Which roof?",
        "--context",
        "Both are dry.",
        "--option",
        "the first way",
        "--option",
        "the second way",
        "--task",
        "build-it",
    ];
    let output = captain.run(&words).ok();
    let id = output.stdout.trim().trim_start_matches("id=").to_owned();
    let is_open = || {
        wait_for_the_box(&world, &id, "sent");
        let ready = captain.run(&["task", "ready", "--json"]).ok().json();
        assert_eq!(ready["no_track"], json!([]));
        assert_eq!(ready["blocked"][0]["id"], "build-it");
    };
    // An edit with no change sends nothing.
    let messages = captain.messages().len();
    let inbox = open_item(&world, &id, "Which roof?");
    inbox.keys("m");
    world.editor().close();
    never_within(A_MOMENT, "a message", || {
        let sent = captain.messages().len() != messages || box_of(&world, &id) != "inbox";
        sent.then_some(())
    });
    inbox.close();

    let question = "What does option 1 cost?";
    dashboard::send_a_message(&world, &id, "Which roof?", question, &captain);
    is_open();

    // An edit that waits in the drafts goes as a message with the same key.
    let inbox = open_item(&world, &id, "Which roof?");
    edit(&world, &inbox, "Drafts", |text| {
        text.replace("the second way", "the second way, by boat")
    });
    wait_for_the_box(&world, &id, "drafts");
    inbox.close();
    let inbox = open_item(&world, &id, "Which roof?");
    inbox.keys("m");
    let news = captain.wait_for_message("the second way, by boat");
    assert!(!news.contains("Both are dry."), "{news}");
    is_open();
    inbox.close();

    // The question still takes its answer.
    let _ = world.user(&["answer", &id, "1"]).ok();
    let ready = captain.run(&["task", "ready", "--json"]).ok().json();
    assert_eq!(ready["no_track"], json!(["build-it"]));
}

// VERIFIES inbox:message-keeps-the-item-open
#[test]
#[ignore = "A message keeps the item open: needs the dashboard"]
fn a_message_reaches_the_soldier_of_an_item() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);

    // A failure names its soldier.
    let _ = captain.run_with_stdin(&["event", "swim"], "{}").ok();
    let failure = world.wait_for_item("stuck", Some("captain-shop"));
    let id = id_of(&failure);
    dashboard::send_a_message(&world, id, "failure: ", "Mend the bell.", &captain);
    // It still waits for the user, who ends it with another key.
    assert!(item(&world, id).is_some());
    let inbox = open_item(&world, id, "failure: ");
    inbox.keys("x");
    wait_for("end of the item", || {
        world.pending().is_empty().then_some(())
    });
    inbox.close();

    // A stuck soldier gets the text after its wait.
    captain.wait_for_the_user(Wait::Permission);
    let stuck = world.wait_for_item("stuck", Some("captain-shop"));
    let inbox = open_item(&world, id_of(&stuck), "permission: ");
    inbox.keys("m");
    change(&world, |item| {
        format!("{}\n\nUse the red ink.\n", item.trim_end())
    });
    dashboard::is_open(&inbox);
    world.terminal.tab_of("captain-shop").main().keys("y");
    let _ = captain.wait_for_message("Use the red ink.");
    inbox.close();
}

// VERIFIES inbox:message-keeps-the-item-open
#[test]
#[ignore = "A message keeps the item open: needs the dashboard"]
fn a_message_of_an_item_with_no_soldier_goes_nowhere() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let messages = captain.messages().len();
    // The user starts this from a menu, so its failure belongs to no soldier.
    let menu = world.command(&["focus", "no-such-soldier"]);
    let _ = menu.with_no_terminal().run();
    let failure = world.wait_for_item("stuck", None);
    assert_eq!(failure["soldier"], Value::Null, "{failure}");
    let inbox = open_item(&world, id_of(&failure), "failure: ");
    let before = inbox.screen();
    changes_with(&inbox, "m");
    let news = new_part(&before, &inbox.screen());
    let lines = news.lines().filter(|line| !line.trim().is_empty());
    assert_eq!(lines.count(), 1, "{news}");
    assert_eq!(box_of(&world, id_of(&failure)), "inbox");
    assert_eq!(captain.messages().len(), messages);
    inbox.close();
}

/// The agent of this soldier ends, and the soldier goes to the archive.
#[track_caller]
fn goes_away(world: &World, agent: &Agent, name: &str) {
    agent.kill();
    world.wait_for_soldier(name, "state", "ended");
    let _ = world.user(&["prune"]).ok().says(name);
}

// VERIFIES inbox:message-keeps-the-item-open
// VERIFIES inbox:boxes-follow-the-state
#[test]
#[ignore = "A message keeps the item open: needs `agents-army prune` and the dashboard"]
fn an_edit_stays_when_the_soldier_is_gone() {
    let world = World::new();
    let shop = world.project("shop");
    let painter = world.open("worker-painter", "worker", &shop.dir);
    let builder = world.open("worker-builder", "worker", &shop.dir);
    let door = painter.ask("Which door?");
    let roof = builder.ask("Which roof?");
    let adds = |text: &str| {
        let text = format!("\n\n{text}\n");
        move |item: &str| item.trim_end().to_owned() + &text
    };
    let stays = |id: &str, title: &str, text: &str| {
        wait_for_the_box(&world, id, "drafts");
        let messages = world.user(&["message", "list", "--json"]).ok();
        let _ = messages.never_says(text);
        let inbox = open_item(&world, id, title);
        inbox.keys("e");
        let editor = world.editor();
        assert!(editor.read().contains(text), "{}", editor.read());
        editor.close();
        dashboard::is_open(&inbox);
        inbox.close();
    };

    // The edit waits already.
    let inbox = open_item(&world, &door, "Which door?");
    edit(&world, &inbox, "Drafts", adds("Paint it red."));
    wait_for_the_box(&world, &door, "drafts");
    goes_away(&world, &painter, "worker-painter");
    inbox.close();
    let inbox = open_item(&world, &door, "Which door?");
    let before = inbox.screen();
    changes_with(&inbox, "m");
    let news = new_part(&before, &inbox.screen());
    let lines = news.lines().filter(|line| !line.trim().is_empty());
    assert_eq!(lines.count(), 1, "{news}");
    inbox.close();
    stays(&door, "Which door?", "Paint it red.");

    // The soldier goes while the editor is open.
    let inbox = open_item(&world, &roof, "Which roof?");
    inbox.keys("m");
    let editor = world.editor();
    goes_away(&world, &builder, "worker-builder");
    editor.save(&adds("Mend it first.")(&editor.read()));
    editor.close();
    dashboard::is_open(&inbox);
    inbox.close();
    stays(&roof, "Which roof?", "Mend it first.");
}

/// Press `m` on the item of a soldier in the archive. One line beside the list says
/// so, and this gives its text. No editor opens, because the item stays on the
/// screen.
#[track_caller]
fn no_message_to_the_archive(inbox: &Pty, text: &str) -> String {
    inbox.shows(text);
    let before = inbox.screen();
    inbox.keys("m");
    let news = || {
        let news = new_part(&before, &inbox.screen());
        news.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    inbox.wait_until("line about the archive", |_| news().contains("archive"));
    inbox.shows(text);
    news()
}

// VERIFIES inbox:message-keeps-the-item-open
#[test]
#[ignore = "A message keeps the item open: needs `agents-army message user`, `agents-army prune`, `agents-army resume`, and the dashboard"]
fn a_message_to_the_archive_waits_for_a_resume() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let painter = world.open_under(&captain, "worker-painter", "worker", &shop.dir);
    let door = ask(&painter, "Which door?", "The house has a red wall.");
    let roof = ask(&painter, "Which roof?", "Both are dry.");
    let _ = painter.run(&["message", "user", "info: it works"]).ok();
    let news = world.wait_for_item("message", Some("worker-painter"));
    let inbox = open_item(&world, &door, "Which door?");
    edit(&world, &inbox, "Drafts", |text| {
        text.replace("## Messages", "Paint it red.\n\n## Messages")
    });
    wait_for_the_box(&world, &door, "drafts");
    inbox.close();
    goes_away(&world, &painter, "worker-painter");

    // An item with an edit, one with no edit, and the message of the soldier.
    let known = world.pending();
    for (id, text) in [
        (&*door, "Paint it red."),
        (&roof, "Both are dry."),
        (id_of(&news), "it works"),
    ] {
        let inbox = open_item(&world, id, text);
        let line = no_message_to_the_archive(&inbox, text);
        assert!(line.contains("agents-army resume worker-painter"), "{line}");
        inbox.close();
    }
    assert_eq!(world.pending(), known);
    assert_eq!(box_of(&world, &door), "drafts");

    // The soldier is back, and the edit goes with no editor.
    let _ = world.user(&["resume", "worker-painter"]).ok();
    let painter = world.agent("worker-painter");
    let inbox = open_item(&world, &door, "Which door?");
    inbox.shows("Paint it red.").keys("m");
    let _ = painter.wait_for_message("Paint it red.");
    wait_for_the_box(&world, &door, "sent");
    inbox.close();
}

// VERIFIES inbox:message-keeps-the-item-open
#[test]
#[ignore = "A message keeps the item open: needs `agents-army prune` and the dashboard"]
fn a_message_reaches_no_other_soldier_with_the_name() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let earlier = world.open_under(&captain, "worker-painter", "worker", &shop.dir);
    let door = ask(&earlier, "Which door?", "The house has a red wall.");
    goes_away(&world, &earlier, "worker-painter");
    let later = world.open_under(&captain, "worker-painter", "worker", &shop.dir);
    later.wait_until_idle();
    let messages = later.messages().len();

    let inbox = open_item(&world, &door, "Which door?");
    let line = no_message_to_the_archive(&inbox, "The house has a red wall.");
    // This command brings back the other soldier.
    assert!(
        !line.contains("agents-army resume worker-painter"),
        "{line}"
    );
    never_within(A_MOMENT, "a message to the other soldier", || {
        (later.messages().len() != messages).then_some(())
    });
    assert_eq!(box_of(&world, &door), "inbox");
    inbox.close();
}

// VERIFIES inbox:message-keeps-the-item-open
#[test]
#[ignore = "A message keeps the item open: needs `agents-army resume` and the dashboard"]
fn a_message_waits_for_a_soldier_that_ended() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let door = ask(&captain, "Which door?", "The house has a red wall.");
    let inbox = open_item(&world, &door, "Which door?");
    edit(&world, &inbox, "Drafts", |text| {
        text.replace("## Messages", "Paint it red.\n\n## Messages")
    });
    wait_for_the_box(&world, &door, "drafts");
    inbox.close();
    captain.kill();
    world.wait_for_soldier("captain-shop", "state", "ended");

    let inbox = open_item(&world, &door, "Which door?");
    inbox.shows("Paint it red.");
    let before = inbox.screen();
    inbox.keys("m");
    inbox.wait_until("line that the soldier does not run", |screen| {
        new_part(&before, screen).contains("not run")
    });
    wait_for_the_box(&world, &door, "sent");
    inbox.close();
    let _ = world.user(&["resume", "captain-shop"]).ok();
    let _ = world
        .agent("captain-shop")
        .wait_for_message("Paint it red.");
}

/// The close of the captain is refused for the text `blue harbor 42`. This gives
/// the id of its item.
#[track_caller]
fn unsent_harbor(world: &World) -> String {
    closing::type_into(world, "captain-shop", &format!("{HARBOR} 42"));
    let output = world.user(&["restart", "captain-shop"]);
    closing::unsent(world, "captain-shop", output)
}

/// A commit in the history of the items.
#[derive(Debug)]
struct Commit {
    hash: String,
    author: String,
    /// The time of the change, in seconds since 1970.
    at: u64,
}

/// The commits that brought this text into the items or took it away.
fn commits_with(world: &World, shop: &Project, text: &str) -> Vec<Commit> {
    let items = world.state_dir().join("items");
    let find = format!("-S{text}");
    let words = ["log", "--all", "-M", "--format=%H %at %an", &find];
    let log = shop.git_in(&items, &words);
    let commit = |line: &str| {
        let mut parts = line.splitn(3, ' ').map(str::to_owned);
        let mut next = || parts.next().unwrap();
        let (hash, at, author) = (next(), next(), next());
        let at = at.parse().unwrap();
        Commit { hash, author, at }
    };
    log.lines().map(commit).collect()
}

/// Wait until each of these changes has its one commit, in this order, with its
/// author and a time from `from` to `to`.
#[track_caller]
fn are_in_the_history(
    world: &World,
    shop: &Project,
    changes: &[(&str, &str)],
    (from, to): (u64, u64),
) {
    let items = world.state_dir().join("items");
    let mut before: Option<String> = None;
    for (text, author) in changes {
        let mut commits = wait_for(&format!("commit with `{text}`"), || {
            let commits = commits_with(world, shop, text);
            (!commits.is_empty()).then_some(commits)
        });
        assert_eq!(commits.len(), 1, "`{text}`: {commits:?}");
        let commit = commits.remove(0);
        assert!(commit.author.contains(author), "`{text}`: {commit:?}");
        assert!(
            (from..=to).contains(&commit.at),
            "`{text}` from {from} to {to}: {commit:?}"
        );
        if let Some(before) = before {
            assert_ne!(before, commit.hash, "`{text}` has no commit of its own");
            let range = format!("{before}..{}", commit.hash);
            let newer = shop.git_in(&items, &["rev-list", "--count", &range]);
            let older = format!("{}..{before}", commit.hash);
            let older = shop.git_in(&items, &["rev-list", "--count", &older]);
            assert_ne!(newer.trim(), "0", "`{text}` came earlier");
            assert_eq!(older.trim(), "0", "`{text}` is not after {before}");
        }
        before = Some(commit.hash);
    }
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap().as_secs()
}

/// The user opens the history of an item and reads it page by page, until it
/// showed these texts. Gives what they read.
#[track_caller]
fn history_shows(world: &World, id: &str, title: &str, texts: &[&str]) -> String {
    let inbox = open_item(world, id, title);
    let before = inbox.screen();
    changes_with(&inbox, "h");
    let mut history = String::new();
    wait_for(&format!("history with {texts:?}"), || {
        let page = inbox.screen();
        history += &new_part(&before, &page);
        if texts.iter().all(|text| history.contains(text)) {
            return Some(());
        }
        inbox.keys("\x04");
        let _ = look_until(A_MOMENT, || (inbox.screen() != page).then_some(()));
        None
    });
    inbox.close();
    history
}

/// `git` of the user fails while the file `~/broken` exists.
fn let_git_fail_on_order(world: &World) -> PathBuf {
    let broken = world.path("~/broken");
    let git = Path::new(&world.env()["PATH"]).join("git");
    let git = fs::canonicalize(git).unwrap();
    world.install_shell_program(
        "git",
        &format!(
            "if test -e '{}'; then echo 'fatal: the well is dry' >&2; exit 128; fi\n\
             exec '{}' \"$@\"\n",
            broken.display(),
            git.display()
        ),
    );
    broken
}

// VERIFIES inbox:history-is-kept
#[test]
#[ignore = "Each change of an item is kept: needs `agents-army reply` and the dashboard"]
fn a_git_that_fails_loses_no_change() {
    let world = World::new();
    let broken = let_git_fail_on_order(&world);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let reply = |id: &str, text: &str| {
        let _ = captain.run(&["reply", id, text]).ok();
    };

    // Quick changes, two or more in one second, have a commit each.
    let start = now();
    let roof = ask(&captain, "Which roof?", "The heron is dry.");
    let quick = ["The first nail.", "The second nail.", "The third nail."];
    for text in quick {
        reply(&roof, text);
    }
    let mut changes = vec![("The heron is dry.", "captain-shop")];
    changes.extend(quick.map(|text| (text, "captain-shop")));
    are_in_the_history(&world, &shop, &changes, (start, now()));

    // No command waits for `git`, and one item tells that it fails.
    fs::write(&broken, "").unwrap();
    let start = now();
    let door = ask(&captain, "Which door?", "The robin is wet.");
    let failure = world.wait_for_item("stuck", None);
    let title = failure["title"].as_str().unwrap();
    assert!(title.starts_with("failure: "), "{failure}");
    never_within(ONE_SECOND, "a second item for one change", || {
        let items = world.pending();
        let stuck = items.iter().filter(|item| item["kind"] == "stuck");
        (stuck.count() > 1).then_some(items)
    });
    reply(&door, "The fourth nail.");
    let _ = world.user(&["answer", &roof, "Only the red tile."]).ok();
    let _ = captain.wait_for_message("Only the red tile.");
    reply(&door, "The fifth nail.");
    let end = now();
    let inbox = open_item(&world, id_of(&failure), "failure: ");
    inbox.wait_until("the cause", |screen| {
        screen.contains("git") || screen.contains("the well is dry")
    });
    inbox.close();
    // The history already shows each change.
    let texts = ["The robin is wet.", "The fifth nail.", "captain-shop"];
    let _ = history_shows(&world, &door, "Which door?", &texts);

    // The commits follow, each one with the time of its change.
    wait_for("the next second", || (now() > end).then_some(()));
    fs::remove_file(&broken).unwrap();
    reply(&door, "The sixth nail.");
    let changes = [
        ("The robin is wet.", "captain-shop"),
        ("The fourth nail.", "captain-shop"),
        ("Only the red tile.", "user"),
        ("The fifth nail.", "captain-shop"),
    ];
    are_in_the_history(&world, &shop, &changes, (start, end));
    let last = [changes[3], ("The sixth nail.", "captain-shop")];
    are_in_the_history(&world, &shop, &last, (start, now()));
}

// VERIFIES inbox:history-is-kept
#[test]
#[ignore = "Each change of an item is kept: needs the history of the items in git, the dashboard, and `agents-army reply`"]
fn a_change_brings_the_waiting_commits() {
    let world = World::new();
    let broken = let_git_fail_on_order(&world);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let start = now();
    fs::write(&broken, "").unwrap();
    let door = ask(&captain, "Which door?", "The robin is wet.");
    let failure = world.wait_for_item("stuck", None);
    let inbox = open_item(&world, id_of(&failure), "failure: ");
    inbox.keys("x");
    let is_gone = || item(&world, id_of(&failure)).is_none().then_some(());
    wait_for("end of the item", is_gone);
    inbox.close();

    fs::remove_file(&broken).unwrap();
    let _ = captain.run(&["reply", &door, "The first nail."]).ok();
    let changes = ["The robin is wet.", "The first nail."];
    let changes = changes.map(|text| (text, "captain-shop"));
    are_in_the_history(&world, &shop, &changes, (start, now()));
    let items = world.pending();
    assert_eq!(items.len(), 1, "{items:?}");
}

// VERIFIES inbox:history-is-kept
#[test]
#[ignore = "Each change of an item is kept: needs `agents-army reply` and the dashboard"]
fn a_killed_service_keeps_the_history() {
    let world = World::new();
    let broken = let_git_fail_on_order(&world);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = ask(&captain, "Which roof?", "The heron is dry.");
    let start = now();
    let mut changes = Vec::new();
    let nails = ["first", "second", "third", "fourth"].map(|nail| format!("The {nail} nail."));
    for text in &nails {
        let _ = captain.run(&["reply", &id, text]).ok();
        world.service.crash();
        changes.push((text.as_str(), "captain-shop"));
    }
    are_in_the_history(&world, &shop, &changes, (start, now()));

    // The service ends between a change and its commit.
    fs::write(&broken, "").unwrap();
    let start = now();
    let _ = captain.run(&["reply", &id, "The last nail."]).ok();
    let end = now();
    world.service.crash();
    fs::remove_file(&broken).unwrap();
    let last = [("The last nail.", "captain-shop")];
    are_in_the_history(&world, &shop, &last, (start, end));
    let _ = history_shows(&world, &id, "Which roof?", &["The last nail."]);
    // One more start makes no second commit.
    world.service.crash();
    assert_eq!(item(&world, &id).unwrap()["title"], "Which roof?");
    changes.extend(last);
    never_within(A_MOMENT, "a second commit", || {
        let mut all = changes.iter();
        all.any(|(text, _)| commits_with(&world, &shop, text).len() != 1)
            .then_some(())
    });
}

// VERIFIES inbox:history-is-kept
#[test]
#[ignore = "Each change of an item is kept: needs `agents-army reply` and the dashboard"]
fn a_change_that_reaches_no_disk_fails() {
    let world = World::with_service_under_env("--ignore-signal=XFSZ");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let roof = captain.ask("Which roof?");
    let door = captain.ask("Which door?");
    let inbox = open_item(&world, &door, "Which door?");
    inbox.keys("e");
    change(&world, |text| {
        text.replace("the first way", "the round way")
    });
    wait_for_the_box(&world, &door, "drafts");
    end(&inbox);
    let inbox = open_item(&world, &door, "Which door?");
    let before = item(&world, &roof);

    let service = world.service.fills_the_disk();
    let names_the_cause = |output: Output| {
        let text = output.refused().stderr.to_lowercase();
        assert!(text.contains("file too large"), "no cause in {text}");
    };
    names_the_cause(world.user(&["answer", &roof, "1"]));
    names_the_cause(captain.run(&["reply", &roof, "The red nail."]));
    changes_with(&inbox, "s");
    confirm(&inbox);
    inbox.wait_until("the cause", |screen| {
        screen.to_lowercase().contains("file too large")
    });
    world.service.frees_the_disk(service);
    inbox.close();

    assert_eq!(item(&world, &roof), before);
    assert_eq!(box_of(&world, &door), "drafts");
    let known = captain.context();
    let mut texts = known.iter().filter(|entry| entry.role == "message");
    assert!(!texts.any(|entry| entry.text.contains("the first way")));
    let inbox = open_item(&world, &roof, "Which roof?");
    inbox.shows("the first way").hides("The red nail.").close();
    let inbox = open_item(&world, &door, "the round way");
    inbox.keys("s");
    confirm(&inbox);
    let _ = captain.wait_for_message("the round way");
    let _ = world.user(&["answer", &roof, "2"]).ok();
    let _ = captain.wait_for_message("the second way");
    inbox.close();
}

// VERIFIES inbox:history-is-kept
#[test]
#[ignore = "Each change of an item is kept: needs `agents-army restart` and the dashboard"]
fn the_item_of_an_unsent_text_ends() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let id = unsent_harbor(&world);
    let inbox = open_item(&world, &id, "draft: ");
    inbox.shows("blue harbor 42");
    closing::is_in_no_file(&world, &shop);
    closing::clears_the_line(&world, "captain-shop");
    inbox.hides(HARBOR);
    inbox.close();

    let inbox = open(&world, &[]);
    go_to_box(&inbox, "Done");
    // The only item of this box is open.
    inbox.shows(DRAFT);
    never_within(Duration::from_secs(1), "the text in `Done`", || {
        let screen = inbox.screen();
        screen.contains(HARBOR).then_some(screen)
    });
    inbox.close();
    world.service.stop();
    closing::is_in_no_file(&world, &shop);
}

// VERIFIES inbox:history-is-kept
// VERIFIES closing:unsent-text-stops-a-close
#[test]
#[ignore = "Each change of an item is kept: needs `agents-army restart` and the dashboard"]
fn an_unsent_text_shows_only_in_its_open_item() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let question = captain.ask("Which door?");
    let id = unsent_harbor(&world);

    // The list names the item, and another one is open.
    let inbox = open_item(&world, &question, "Which door?");
    inbox.shows("draft: ").hides(HARBOR).close();
    let inbox = open_item(&world, &id, "draft: ");
    inbox.shows("blue harbor 42").close();

    // The program reads the line again each time, also after a restart.
    closing::type_into(&world, "captain-shop", " and 43");
    world.service.stop();
    world.start_service();
    let inbox = open_item(&world, &id, "draft: ");
    inbox.shows("42 and 43").close();
    closing::is_in_no_file(&world, &shop);

    world.before_the_action("lark-screen", "exit 3\n");
    let inbox = open_item(&world, &id, "draft: ");
    // The rest of this line, `look in the tab`, can stand on the next one.
    inbox.wait_until("the reason for no text", |screen| {
        screen.contains("cannot read the text here:") && !screen.contains(HARBOR)
    });
    inbox.close();
    world.mend_the_action("lark-screen");
    let inbox = open_item(&world, &id, "draft: ");
    inbox.shows("42 and 43").close();
}

// VERIFIES inbox:history-is-kept
// VERIFIES inbox:item-opens-in-the-editor
#[test]
#[ignore = "Each change of an item is kept: needs `agents-army restart` and the dashboard"]
fn the_editor_shows_no_unsent_text() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let id = unsent_harbor(&world);
    let inbox = open_item(&world, &id, "draft: ");
    inbox.shows("blue harbor 42").keys("e");
    let editor = world.editor();
    let text = editor.read();
    assert!(text.contains("unsent text in the input line"), "{text}");
    assert!(!text.contains(HARBOR), "{text}");
    closing::is_in_no_file(&world, &shop);
    editor.close();
    inbox.shows("blue harbor 42");
    inbox.close();
    closing::is_in_no_file(&world, &shop);
}

// VERIFIES inbox:history-is-kept
#[test]
#[ignore = "Each change of an item is kept: needs `agents-army reply` and the dashboard"]
fn history_is_kept() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // The program owns the repository, and each change of an item is a commit.
    let items = world.state_dir().join("items");
    let commits = || {
        let count = shop.git_in(&items, &["rev-list", "--all", "--count"]);
        count.trim().parse::<u32>().unwrap()
    };
    let one_more_after = |before: u32| {
        wait_for("commit of the change", || {
            (commits() > before).then_some(())
        });
        commits()
    };
    let id = ask(&captain, "Which roof?", "Both are dry.");
    wait_for("repository of the items", || {
        let mut heads = [items.join(".git/HEAD"), items.join("HEAD")].into_iter();
        heads.any(|head| head.exists()).then_some(())
    });
    let folder = shop.git_in(&items, &["rev-parse", "--absolute-git-dir"]);
    assert!(Path::new(folder.trim()).starts_with(&items), "{folder}");
    let asked = one_more_after(0);
    let question = "What does option 1 cost?";
    dashboard::send_a_message(&world, &id, "Which roof?", question, &captain);
    let sent = one_more_after(asked);
    let words = [
        "reply",
        &id,
        "It costs five coins.",
        "--option",
        "the way for five coins",
        "--option",
        "the way for free",
    ];
    let _ = captain.run(&words).ok();
    let _ = one_more_after(sent);

    let inbox = open_item(&world, &id, "Which roof?");
    inbox
        .shows("the way for five coins")
        .hides("the first way")
        .close();
    let parts = [
        "the first way",
        "the way for five coins",
        question,
        "captain-shop",
        "user",
    ];
    let history = history_shows(&world, &id, "Which roof?", &parts);
    assert!(holds_a_time(&history), "{history}");

    // This item has no message, so only its history names an author and a time
    // for each of the two changes.
    let id = ask(&captain, "Which door?", "The house has no door.");
    let inbox = open_item(&world, &id, "Which door?");
    edit(&world, &inbox, "Which door?", |text| {
        text.replace("the first way", "the round way")
    });
    inbox.shows("the round way").keys("s");
    confirm(&inbox);
    let _ = captain.wait_for_message("the round way");
    inbox.close();
    let parts = ["the first way", "the round way", "captain-shop", "user"];
    let history = history_shows(&world, &id, "Which door?", &parts);
    assert!(times_in(&history) > 1, "{history}");
}

// VERIFIES inbox:go-to-a-stuck-soldier
#[test]
#[ignore = "One key goes to a stuck soldier: needs `agents-army restart` and the dashboard"]
fn go_to_a_stuck_soldier() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("claude").way(Way::EventOrCommand));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let inbox = open(&world, &["--tab", "stuck"]);
    let go = |what: &str| {
        let item = world.wait_for_item("stuck", Some("worker-shop"));
        assert_eq!(item["title"], what);
        assert_eq!(item["box"], "inbox", "for {what}");
        let _ = world.user(&["focus", "captain-shop"]).ok();
        inbox.shows("worker-shop");
        inbox.keys("\r");
        let front = wait_for("tab of the worker in front", || {
            let front = world.terminal.front()?;
            (front.soldier.as_deref() == Some("worker-shop")).then_some(front)
        });
        front.main().clone()
    };
    let gone = || {
        inbox.hides("worker-shop");
        assert!(world.pending().is_empty(), "{:#?}", world.pending());
    };
    for (wait, kind) in [
        (Wait::Permission, "permission"),
        (Wait::Dialog, "dialog"),
        (Wait::Menu, "menu"),
    ] {
        worker.wait_for_the_user(wait);
        go(&format!("{kind}: worker-shop")).keys("y");
        gone();
        worker.wait_until_idle();
    }

    // A draft stops the restart, and then the soldier is stuck.
    let tab = world.terminal.tab_of("worker-shop");
    tab.main().keys("a red heron");
    tab.main().shows("a red heron");
    let _ = world.user(&["restart", "worker-shop"]).failed();
    let terminal = go(DRAFT);
    inbox.shows("a red heron");
    terminal.keys("\r");
    gone();
}

// VERIFIES inbox:help-finds-and-runs
#[test]
#[ignore = "The help finds an action and runs it: needs `agents-army reply` and the dashboard"]
fn help_finds_and_runs() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = ask(&captain, "Which roof?", "Both are dry.");
    let _ = captain
        .run(&["reply", &id, "News.", "--context", "One is wet."])
        .ok();
    let inbox = open_item(&world, &id, "Which roof?");
    inbox.shows("One is wet.").hides("Both are dry.");

    inbox.keys("?");
    // An action stands in one line with its key.
    for (action, key) in [
        ("edit", "e"),
        ("answer", "a"),
        ("submit", "s"),
        ("message", "m"),
        ("change", "d"),
        ("history", "h"),
        ("filter", "/"),
        ("leave", "q"),
    ] {
        inbox.wait_until(&format!("`{action}` with its key"), |screen| {
            without_the_keys(screen).lines().any(|line| {
                let mut words = line.split(|letter: char| letter.is_whitespace() || letter == '│');
                line.to_lowercase().contains(action) && words.any(|word| word == key)
            })
        });
    }
    inbox.keys("hist");
    inbox.wait_until("one action", |screen| {
        let text = without_the_keys(screen).to_lowercase();
        text.contains("history") && !text.contains("submit")
    });
    inbox.keys("\r");
    let mut history = String::new();
    wait_for("history", || {
        history += &inbox.screen();
        inbox.keys("\x04");
        history.contains("Both are dry.").then_some(())
    });
    inbox.close();

    // `esc` runs nothing.
    let inbox = open_item(&world, &id, "Which roof?");
    changes_with(&inbox, "?");
    escape(&inbox);
    inbox.shows("One is wet.").hides("Both are dry.");
    leave(&inbox);
}

// VERIFIES inbox:main-keys-stay-visible
#[test]
#[ignore = "The main keys stay visible: needs the dashboard and `agents-army script`"]
fn main_keys_stay_visible() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = captain.ask("Which roof?");
    captain.send_script("push-it", &["push"]);
    let has = |line: &str, key: &str, action: &str| {
        let mut words = line.split(|letter: char| letter.is_whitespace() || ":,".contains(letter));
        words.any(|word| word == key) && line.to_lowercase().contains(action)
    };
    let wait_for_keys = |inbox: &Pty, key: &str, action: &str| {
        wait_for(&format!("`{key}` for `{action}` in the last line"), || {
            has(&last_line(inbox), key, action).then_some(())
        });
    };
    let inbox = open(&world, &["--tab", "decisions"]);
    wait_for_keys(&inbox, "a", "answer");
    wait_for_keys(&inbox, "e", "edit");
    assert!(!last_line(&inbox).to_lowercase().contains("start"));
    inbox.keys("\t");
    wait_for_keys(&inbox, "r", "start");
    assert!(!last_line(&inbox).to_lowercase().contains("answer"));
    leave(&inbox);

    // The user gives an action another key.
    world.configure("[inbox.keys]\nanswer = \"w\"\n");
    let inbox = open(&world, &["--tab", "decisions"]);
    wait_for_keys(&inbox, "w", "answer");
    inbox.keys("w2\r");
    let _ = captain.wait_for_message("the second way");
    leave(&inbox);

    // Two actions of one view cannot have the same key.
    world.configure("[inbox.keys]\nanswer = \"e\"\n");
    let _ = world
        .user(&["doctor", "config"])
        .ends_with(78)
        .says("inbox.keys.answer");
}

/// The word after each key in the last line, such as `answer` after `a`.
fn action_of(line: &str, key: &str) -> Option<String> {
    let mut words = line
        .split(|letter: char| letter.is_whitespace() || ":,".contains(letter))
        .filter(|word| !word.is_empty());
    words.find(|word| word.eq_ignore_ascii_case(key))?;
    let action = words.next()?.to_lowercase();
    action.chars().any(char::is_alphabetic).then_some(action)
}

/// The dashboard with this item selected names these keys, each with an action,
/// and does not name the others.
#[track_caller]
fn names_its_keys(world: &World, id: &str, keys: &[&str], others: &[&str]) {
    let inbox = open(world, &[id]);
    wait_for(&format!("the keys {keys:?} for {id}"), || {
        let line = last_line(&inbox);
        let known = keys.iter().all(|key| action_of(&line, key).is_some());
        known.then_some(())
    });
    let line = last_line(&inbox);
    for key in others {
        assert_eq!(action_of(&line, key), None, "`{key}` for {id} in {line}");
    }
    leave(&inbox);
}

// VERIFIES inbox:main-keys-stay-visible
#[test]
#[ignore = "The main keys stay visible: needs `agents-army script`, `agents-army message user`, and the dashboard"]
fn each_kind_of_item_has_its_keys() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    // The line helps with no item too.
    let inbox = open(&world, &[]);
    wait_for("the key of the help", || action_of(&last_line(&inbox), "?"));
    leave(&inbox);

    let question = captain.ask("Which roof?");
    names_its_keys(&world, &question, &["a", "e", "?"], &[]);
    let inbox = open_item(&world, &question, "Which roof?");
    inbox.keys("e");
    change(&world, |text| {
        text.replace("the first way", "the third way")
    });
    wait_for_the_box(&world, &question, "drafts");
    end(&inbox);
    names_its_keys(&world, &question, &["a", "e", "s", "?"], &[]);

    captain.send_script("push-it", &["push"]);
    let script = script_item(&world, "push-it");
    names_its_keys(&world, id_of(&script), &["r", "?"], &[]);

    let _ = captain.run(&["message", "user", "info: it works"]).ok();
    let message = world.wait_for_item("message", Some("captain-shop"));
    let _ = captain.run_with_stdin(&["event", "swim"], "{}").ok();
    let failure = world.wait_for_item("stuck", Some("captain-shop"));
    worker.wait_for_the_user(Wait::Dialog);
    let stuck = world.wait_for_item("stuck", Some("worker-shop"));
    names_its_keys(&world, id_of(&message), &["m", "x", "?"], &[]);
    names_its_keys(&world, id_of(&failure), &["x", "?"], &[]);
    names_its_keys(&world, id_of(&stuck), &["enter", "?"], &[]);

    // The key of the user takes the place of the first one.
    world.configure("[inbox.keys]\nend = \"z\"\n");
    names_its_keys(&world, id_of(&message), &["m", "z", "?"], &["x"]);
    names_its_keys(&world, id_of(&failure), &["z", "?"], &["x"]);
}

// VERIFIES inbox:main-keys-stay-visible
#[test]
#[ignore = "The main keys stay visible: needs `agents-army handoff`, the item for work after a reboot, and the dashboard"]
fn work_after_a_reboot_has_its_key() {
    let mut world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let handoff = ready(&captain, "reboot");
    world.restart_the_host();
    names_its_keys(&world, &handoff, &["b", "?"], &[]);
}

// VERIFIES inbox:main-keys-stay-visible
#[test]
#[ignore = "The main keys stay visible: needs the dashboard"]
fn a_narrow_line_leaves_out_whole_keys() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let question = captain.ask("Which roof?");
    let line_with = |columns: u16| {
        let words = ["agents-army", "inbox", &question];
        let inbox = world.in_terminal_with(&words, &shop.dir, (WIDE.0, columns), &[]);
        wait_for(&format!("help in a line of {columns}"), || {
            action_of(&last_line(&inbox), "?")
        });
        let line = last_line(&inbox);
        leave(&inbox);
        line
    };
    let wide = line_with(WIDE.1);
    for columns in [40, 30, 20] {
        let narrow = line_with(columns);
        for key in ["a", "e", "?"] {
            let shown = narrow.split_whitespace().any(|word| word == key);
            let action = shown.then(|| action_of(&wide, key)).flatten();
            assert_eq!(action_of(&narrow, key), action, "{narrow} of {wide}");
        }
        let mut known = wide.split_whitespace();
        for word in narrow.split_whitespace() {
            assert!(known.any(|known| known == word), "{narrow} of {wide}");
        }
    }
}

// VERIFIES inbox:one-notification-for-all
#[test]
#[ignore = "One notification covers everything: needs the dashboard and the desktop notification"]
fn one_notification_for_all() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let other = world.open_under(&captain, "worker-two", "worker", &shop.dir);
    assert!(desktop.shown().is_empty());

    let mut ids = Vec::new();
    let mut shown_ids = Vec::new();
    for (count, agent) in [&captain, &worker, &other].into_iter().enumerate() {
        ids.push(agent.ask("Which roof?"));
        let count = (count + 1).to_string();
        wait_for(&format!("notification with {count}"), || {
            let shown = desktop.shown();
            assert!(shown.len() < 2, "{shown:#?}");
            let text = format!("{} {}", shown.first()?.title, shown.first()?.text);
            let mut words = text.split(|letter: char| !letter.is_alphanumeric());
            words.any(|word| word == count).then_some(())
        });
        shown_ids.push(desktop.shown()[0].id);
    }
    // Each count replaced the notification before it.
    assert!(
        shown_ids.iter().all(|id| *id == shown_ids[0]),
        "{shown_ids:?}"
    );
    let shown = desktop.shown().remove(0);
    let tabs = world.terminal.tabs().len();
    let (key, _) = shown.buttons.first().expect("a button");
    desktop.press(shown.id, key);
    let inbox = wait_for("dashboard in a new tab", || {
        let tabs_now = world.terminal.tabs();
        let mut panes = tabs_now.iter().flat_map(|tab| tab.panes.iter());
        let pane = panes.find(|pane| pane.screen().contains("Which roof?"))?;
        (tabs_now.len() > tabs).then(|| pane.clone())
    });
    leave(&inbox);

    // The dashboard with the focus needs no notification.
    let inbox = open(&world, &[]);
    inbox.shows("Which roof?");
    let is_empty = |what: &str| {
        wait_for(what, || desktop.shown().is_empty().then_some(()));
    };
    inbox.focus(true);
    is_empty("desktop with no notification");
    ids.push(worker.ask("Which wall?"));
    inbox.shows("Which wall?");
    never_within(A_MOMENT, "a notification", || {
        let shown = desktop.shown();
        (!shown.is_empty()).then_some(shown)
    });
    inbox.focus(false);
    wait_for("notification", || {
        (desktop.shown().len() == 1).then_some(())
    });
    inbox.close();
    for id in &ids {
        let _ = world.user(&["answer", id, "1"]).ok();
    }
    is_empty("desktop where nothing waits");

    world.configure("[inbox]\nnotify = false\n");
    let _ = captain.ask("Which lamp?");
    never_within(A_MOMENT * 2, "a notification", || {
        let shown = desktop.shown();
        (!shown.is_empty()).then_some(shown)
    });

    // With no service of the notifications, the rest works.
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let id = captain.ask("Which roof?");
    assert_eq!(box_of(&world, &id), "inbox");
    // It is a problem only for a user who wants them.
    for (configuration, code, result) in
        [("", 1, "failed"), ("[inbox]\nnotify = false\n", 0, "note")]
    {
        world.configure(configuration);
        let words = ["doctor", "service"];
        let _ = world.user(&words).ends_with(code).says(result);
        let output = world.user(&["doctor", "service", "--json"]);
        let report = output.ends_with(code).json();
        let mut checks = report["checks"].as_array().unwrap().iter();
        let found = checks.find(|check| {
            let text = check["text"].as_str().unwrap_or_default();
            check["result"] == result && text.to_lowercase().contains("notification")
        });
        assert!(found.is_some(), "{report:#}");
    }
}

// VERIFIES inbox:one-notification-for-all
#[test]
#[ignore = "One notification covers everything: needs the desktop notification"]
fn a_notification_names_each_item_until_the_user_closes_it() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let mut asked = Vec::new();
    let mut ask = |agent: &Agent, question: &str| {
        let soldier = agent.soldier().unwrap().to_owned();
        asked.push([agent.ask(question), soldier, question.to_owned()]);
        // One line of the body for each item, and no line for anything else.
        wait_for(&format!("notification with {asked:?}"), || {
            let shown = desktop.shown().pop()?;
            let lines: Vec<&str> = shown.text.lines().collect();
            let names = |item: &[String; 3]| {
                let mut lines = lines.iter();
                lines.any(|line| item.iter().all(|part| line.contains(part)))
            };
            (lines.len() == asked.len() && asked.iter().all(names)).then_some(shown)
        })
    };
    let _ = ask(&captain, "Which roof?");
    let shown = ask(&worker, "Which wall?");
    // It never goes away by itself.
    assert_eq!((shown.urgency, shown.expire_timeout), (2, 0));

    desktop.close(shown.id);
    never_within(A_MOMENT * 2, "a notification", || desktop.shown().pop());
    let _ = ask(&captain, "Which lamp?");
    assert_eq!(desktop.shown().len(), 1);
}

// VERIFIES inbox:focus-stays-with-the-user
#[test]
#[ignore = "The focus stays where the user left it: needs `agents-army restart`, `agents-army script`, `agents-army message user`, and the dashboard"]
fn focus_stays_with_the_user() {
    let world = World::new();
    world.configure("[places]\ndesktop = \"roost\"\ndefault = \"3\"\n");
    let shop = world.project("shop");
    let blog = world.project("blog");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let steps = "version: 1\nreason: \"The test.\"\nsteps:\n  \
                 - ask: { save: name, text: \"Name the bird.\" }\n  - run: [name, \"{name}\"]\n";
    // Each of these brings an item or changes a soldier.
    let changes = |round: &str| {
        let slug = format!("name-{round}");
        let words = ["script", "new", &slug, "-"];
        let _ = worker.run_with_stdin(&words, steps).ok();
        start(&world, &slug);
        wait_for_the_prompt(&world, &slug);
        let _ = captain.ask("Which roof?");
        let _ = captain.run(&["message", "user", "info: it works"]).ok();
        worker.wait_for_the_user(Wait::Permission);
        let _ = world.wait_for_item("stuck", Some("worker-shop"));
        world.terminal.tab_of("worker-shop").main().keys("y");
        worker.wait_until_idle();
        let name = format!("captain-{round}");
        let _ = world.open(&name, "captain", &blog.dir);
        let _ = world.user(&["restart", &name]).ok();
        world.wait_for_soldier(&name, "state", "idle");
    };

    world.desktop.focus_the_browser();
    changes("one");
    never_within(A_MOMENT, "another focus", || {
        let focus = world.desktop.focus();
        (focus != BROWSER).then_some(focus)
    });
    let browser = world.desktop.desktop_of(BROWSER);
    assert_eq!(browser.as_deref(), Some("1"));

    // The user works in the tab of a soldier.
    let _ = world.user(&["focus", "captain-shop"]).ok();
    let before = world.desktop.focus();
    changes("two");
    never_within(A_MOMENT, "another tab in front", || {
        let front = world.terminal.front().and_then(|tab| tab.soldier);
        (front.as_deref() != Some("captain-shop")).then_some(front)
    });
    assert_eq!(world.desktop.focus(), before);
}

// VERIFIES inbox:text-is-shown-safely
#[test]
#[ignore = "Text of a soldier cannot disturb the screen: needs `agents-army script`, `agents-army message user`, and the dashboard"]
fn text_is_shown_safely() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = captain.ask("Which roof?");
    // The escapes stand in the YAML text, so the file holds no control character.
    let reason = "\\e[2Jheron \\e]2;stolen\\a \\x9b3Jswan \\a";
    let steps = format!("version: 1\nreason: \"{reason}\"\nsteps:\n  - run: [push]\n");
    let words = ["script", "new", "push-it", "-"];
    let _ = captain.run_with_stdin(&words, &steps).ok();
    let context = "Look: \x1b[2Jheron \x1b]2;stolen\x07 \u{9b}3Jswan \x07";
    let question = ask(&captain, "Which wall?", context);
    let message = format!("info: it works\n{context}");
    let _ = captain.run(&["message", "user", &message]).ok();
    let message = world.wait_for_item("message", Some("captain-shop"));
    let script = script_item(&world, "push-it");

    for id in [id_of(&script), &question, id_of(&message)] {
        let inbox = open(&world, &[id]);
        inbox.shows("[2Jheron").shows("3Jswan").shows("2;stolen");
        // The list still stands there.
        inbox.shows("Which roof?").shows("Which wall?");
        let raw = inbox.raw();
        for code in ["\x1b[2Jheron", "\x1b]2;stolen", "\u{9b}"] {
            assert!(!raw.contains(code), "{code:?} in the output");
        }
        assert_eq!(inbox.bells(), 0);
        assert!(!inbox.title().contains("stolen"));
        leave(&inbox);
    }
    // The other lists print the same texts.
    let output = world.user(&["message", "show", id_of(&message)]).ok();
    let is_code = |letter: char| letter.is_control() && letter != '\n' && letter != '\t';
    assert!(!output.text().contains(is_code), "{output}");
    let _ = output.says("[2Jheron");
}

// VERIFIES inbox:marks-work-without-color
#[test]
#[ignore = "Each mark is readable with no color: needs the dashboard and `agents-army script`"]
fn marks_work_without_color() {
    let world = World::new();
    for command in ["fail", "build"] {
        world.install_command(command);
    }
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    for (slug, command) in [("fail-it", "fail"), ("build-it", "build")] {
        worker.send_script(slug, &[command]);
        start(&world, slug);
    }
    world.running_command("fail").end(1);
    wait_for_the_script(&world, "fail-it", "failed");

    let words = ["agents-army", "inbox", "--tab", "scripts"];
    let home = world.path("~/");
    // The first screen can hold the summary, which a key closes.
    let look = |variables: &[(&str, &str)]| {
        let mut colored = false;
        for (name, slug, word) in [
            ("Queue", "build-it", "running"),
            ("Done", "fail-it", "failed"),
        ] {
            let inbox = world.in_terminal_with(&words, &home, WIDE, variables);
            dashboard::is_open(&inbox);
            go_to_box(&inbox, name);
            inbox.wait_until(&format!("`{slug}` as {word}"), |screen| {
                let mut lines = screen.lines();
                lines.any(|line| line.contains(slug)) && screen.contains(word)
            });
            colored |= inbox.has_color();
            inbox.close();
        }
        colored
    };
    assert!(!look(&[("NO_COLOR", "1")]));
    assert!(look(&[]), "no color without NO_COLOR");
}
