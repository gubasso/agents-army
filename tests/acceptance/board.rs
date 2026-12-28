//! The rules of `_docs/specs/SPEC-board.md`.

use std::time::Duration;

use crate::dashboard::{
    begin, changes_with, confirm, end, escape, focus_the_list, focus_the_output, go_to_box, id_of,
    leave, new_part, open, open_item, script, script_item, wait_for_the_prompt,
    wait_for_the_script,
};
use crate::support::{Agent, Pty, World, never_within, wait_for};

/// The time in which something that must not come has to stay away.
const A_MOMENT: Duration = Duration::from_millis(500);

/// Send the user a script with these steps in YAML, and more words.
#[track_caller]
fn send(agent: &Agent, slug: &str, steps: &str, more: &[&str]) {
    let text = format!("version: 1\nreason: \"Why {slug} is there.\"\nsteps:\n{steps}");
    let words = [&["script", "new", slug, "-"], more].concat();
    let _ = agent.run_with_stdin(&words, &text).ok();
}

/// The step that runs one command.
fn run(command: &str) -> String {
    let words: Vec<&str> = command.split(' ').collect();
    format!("  - run: {words:?}\n")
}

/// The step that gives the answer of a prompt to a command.
fn run_with_the_name(command: &str) -> String {
    format!("  - run: [{command}, \"{{name}}\"]\n")
}

#[track_caller]
fn box_of(world: &World, slug: &str) -> String {
    let item = script_item(world, slug);
    item["box"].as_str().unwrap_or_default().to_owned()
}

/// Open the dashboard with one script.
#[track_caller]
fn open_script(world: &World, slug: &str) -> Pty {
    open_item(world, id_of(&script_item(world, slug)), slug)
}

/// The user starts scripts one after the other, and the dashboard closes.
#[track_caller]
fn start(world: &World, slugs: &[&str]) {
    for slug in slugs {
        let inbox = open_script(world, slug);
        inbox.keys("r");
        wait_for(&format!("start of {slug}"), || {
            (script(world, slug)["state"] != "waiting").then_some(())
        });
        end(&inbox);
    }
}

/// The place of the first line that holds a text.
#[track_caller]
fn place(lines: &[String], text: &str) -> usize {
    let mut lines_with_it = lines.iter().position(|line| line.contains(text));
    lines_with_it
        .take()
        .unwrap_or_else(|| panic!("no `{text}` in {lines:#?}"))
}

// VERIFIES board:start-is-one-key
#[test]
fn start_is_one_key() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let slugs = ["push-it", "write-it", "deploy-it"];
    for slug in slugs {
        world.install_command(slug);
        worker.send_script(slug, &[slug]);
    }

    start(&world, &slugs[..2]);
    let _ = world.running_command(slugs[0]);
    let _ = world.running_command(slugs[1]);
    assert_eq!(
        slugs.map(|slug| box_of(&world, slug)),
        ["queue", "queue", "inbox"]
    );
    let inbox = open(&world, &["--tab", "scripts"]);
    inbox.shows("deploy-it").hides("push-it").hides("write-it");
    go_to_box(&inbox, "Queue");
    inbox
        .shows("push-it")
        .shows("write-it")
        .hides("deploy-it")
        .close();

    // The key starts each marked script, and no other one.
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let slugs = ["push-it", "write-it", "deploy-it", "clean-it"];
    for slug in slugs {
        world.install_command(slug);
        worker.send_script(slug, &[slug]);
    }
    let inbox = open(&world, &["--tab", "scripts"]);
    inbox.shows("push-it").shows("clean-it");
    inbox.keys(" jj r");
    let _ = world.running_command("push-it");
    let _ = world.running_command("deploy-it");
    assert_eq!(
        slugs.map(|slug| box_of(&world, slug)),
        ["queue", "inbox", "queue", "inbox"]
    );

    // The other key asks once, and only a yes starts the rest of the list.
    let rest = ["write-it", "clean-it"];
    inbox.close();
    for key in ["\r", "n", "\x1b"] {
        let inbox = open(&world, &["--tab", "scripts"]);
        inbox.shows("write-it").shows("clean-it");
        let before = inbox.screen();
        inbox.keys("R");
        inbox.wait_until("confirmation that names each script", |screen| {
            let new = new_part(&before, screen);
            rest.iter().all(|slug| new.contains(slug))
        });
        inbox.keys(key);
        never_within(A_MOMENT, "a start", || {
            let moved = rest.iter().any(|slug| box_of(&world, slug) != "inbox");
            moved.then_some(())
        });
        inbox.close();
    }
    let inbox = open(&world, &["--tab", "scripts"]);
    inbox.shows("write-it").shows("clean-it");
    inbox.keys("R");
    confirm(&inbox);
    for slug in rest {
        let _ = world.running_command(slug);
        assert_eq!(box_of(&world, slug), "queue");
    }
}

// VERIFIES board:queue-shows-the-order
#[test]
fn queue_shows_the_order() {
    let world = World::new();
    world.configure("[run]\njobs = 2\n");
    for command in ["push", "build", "docs", "deploy", "clean"] {
        world.install_command(command);
    }
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    for command in ["push", "build", "docs", "clean"] {
        send(&worker, &format!("{command}-it"), &run(command), &[]);
    }
    let needs = ["--needs", "push-it"];
    send(&worker, "deploy-it", &run("deploy --now"), &needs);
    start(
        &world,
        &["push-it", "build-it", "docs-it", "deploy-it", "clean-it"],
    );
    let push = world.running_command("push");
    push.print("the heron flies\n");
    let _ = world.running_command("build");

    let inbox = open(&world, &["--tab", "scripts"]);
    go_to_box(&inbox, "Queue");
    for slug in ["push-it", "build-it", "docs-it", "deploy-it", "clean-it"] {
        inbox.shows(slug);
    }
    inbox.close();

    // The text of `docs-it` names no other script. So each other slug stands only
    // in the list, and another item gives the place of `docs-it`.
    let inbox = open_script(&world, "docs-it");
    inbox.shows("Why docs-it is there.").shows("queued");
    inbox.wait_until("free place that the script waits for", |screen| {
        ["free", "wait"].iter().any(|word| screen.contains(word))
    });
    let lines = inbox.lines();
    assert!(place(&lines, "push-it") < place(&lines, "deploy-it"));
    assert!(place(&lines, "deploy-it") < place(&lines, "build-it"));
    assert!(place(&lines, "build-it") < place(&lines, "clean-it"));
    inbox.close();
    let inbox = open_script(&world, "push-it");
    let lines = inbox.shows("the heron flies").lines();
    assert!(place(&lines, "build-it") < place(&lines, "docs-it"));
    assert!(place(&lines, "docs-it") < place(&lines, "clean-it"));
    inbox.close();
    // A script that waits shows its reason, its needs, and its commands.
    let inbox = open_script(&world, "deploy-it");
    inbox.shows("Why deploy-it is there.").shows("queued");
    inbox.wait_until("need and command beside the list", |screen| {
        screen.matches("push-it").count() > 1 && screen.contains("--now")
    });
    inbox.close();

    // A script that runs shows its live output, and keeps it after its end.
    let id = script_item(&world, "push-it");
    let inbox = open_item(&world, id_of(&id), "push-it");
    inbox.shows("running").shows("the heron flies");
    push.print("the heron lands\n");
    inbox.shows("the heron lands");
    inbox.close();
    push.end(0);
    wait_for_the_script(&world, "push-it", "ok");
    let inbox = open(&world, &["--tab", "scripts"]);
    go_to_box(&inbox, "Done");
    inbox
        .shows("push-it")
        .shows("the heron flies")
        .shows("the heron lands");
    inbox.close();
    // `docs-it` was first in the order, so it takes the free place.
    let _ = world.running_command("docs");
    never_within(A_MOMENT, "a start of deploy-it", || {
        (!world.command_starts("deploy").is_empty()).then_some(())
    });
}

// VERIFIES board:screen-never-moves-while-typing
#[test]
fn screen_never_moves_while_typing() {
    let world = World::new();
    for command in ["deploy", "prepare", "rotate"] {
        world.install_command(command);
    }
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let ask = |text: &str| format!("  - ask: {{ save: name, text: \"{text}\" }}\n");
    let deploy = ask("Name the bird.") + &run_with_the_name("deploy");
    send(&worker, "deploy-it", &deploy, &[]);
    let rotate = run("prepare") + &ask("Name the tree.") + &run_with_the_name("rotate");
    send(&worker, "rotate-token", &rotate, &[]);
    start(&world, &["rotate-token", "deploy-it"]);
    let prepare = world.running_command("prepare");
    wait_for_the_prompt(&world, "deploy-it");

    let inbox = open_script(&world, "deploy-it");
    inbox.shows("Name the bird.");
    focus_the_output(&inbox);
    let bells = inbox.bells();
    inbox.keys("her");
    prepare.end(0);
    wait_for_the_prompt(&world, "rotate-token");
    never_within(A_MOMENT, "another script on the screen", || {
        let screen = inbox.screen();
        (!screen.contains("Name the bird.") || screen.contains("Name the tree.")).then_some(screen)
    });
    inbox.keys("on\r");
    assert_eq!(world.running_command("deploy").argv()[1..], ["heron"]);

    // Now the selected script needs nothing, so the other one takes its place.
    inbox.shows("Name the tree.");
    wait_for("title with the name of the script", || {
        inbox.title().contains("rotate-token").then_some(())
    });
    wait_for("bell", || (inbox.bells() > bells).then_some(()));
    never_within(A_MOMENT, "a second bell", || {
        (inbox.bells() != bells + 1).then(|| inbox.bells())
    });
    // The output of that one has the focus.
    inbox.keys("oak\r");
    assert_eq!(world.running_command("rotate").argv()[1..], ["oak"]);
}

/// The cases in which the output of a script gets the focus with no `enter`.
#[track_caller]
fn the_output_gets_the_focus() {
    let world = World::new();
    world.configure("[run]\njobs = 1\n");
    for command in ["first", "second", "paint", "dig"] {
        world.install_command(command);
    }
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    send(&worker, "first-it", &run("first"), &[]);
    let ask = "  - ask: { save: name, text: \"Name the lake.\" }\n";
    let more = "  - ask: { save: name, text: \"Name the hill.\" }\n";
    let steps = [
        run("second").as_str(),
        ask,
        &run_with_the_name("paint"),
        more,
        &run_with_the_name("dig"),
    ]
    .concat();
    send(&worker, "second-it", &steps, &[]);
    let help_of = |inbox: &Pty, keys: &str| {
        changes_with(inbox, keys);
        let help = inbox.shows("leave").screen();
        escape(inbox);
        help
    };

    // The user starts the selected script, and it runs at once.
    let inbox = open_script(&world, "first-it");
    inbox.keys("r");
    let first = world.running_command("first");
    first.print("the wind blows\n");
    inbox.shows("the wind blows");
    let help = help_of(&inbox, "\x02?");
    assert!(!help.contains("take-back"), "{help}");
    end(&inbox);

    // A script that first waits in the queue gets no focus when it runs.
    start(&world, &["second-it"]);
    let inbox = open_script(&world, "second-it");
    first.end(0);
    let second = world.running_command("second");
    second.print("the rain falls\n");
    inbox.shows("the rain falls");
    let help = help_of(&inbox, "?");
    assert!(help.contains("take-back"), "{help}");

    // It is the selected one, and now it needs input.
    second.end(0);
    inbox.shows("Name the lake.");
    wait_for_the_prompt(&world, "second-it");
    inbox.keys("blue\r");
    let paint = world.running_command("paint");
    assert_eq!(paint.argv()[1..], ["blue"]);

    // After `l`, the next prompt leaves the focus in the list.
    focus_the_list(&inbox);
    paint.end(0);
    inbox.shows("Name the hill.");
    wait_for_the_prompt(&world, "second-it");
    inbox.keys("z");
    focus_the_output(&inbox);
    inbox.keys("green\r");
    assert_eq!(world.running_command("dig").argv()[1..], ["green"]);
}

// VERIFIES board:keys-reach-only-one-target
#[test]
fn keys_reach_only_one_target() {
    let world = World::new();
    for command in ["name", "build"] {
        world.install_command(command);
    }
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let steps = "  - ask: { save: name, text: \"Name the bird.\" }\n".to_owned();
    send(
        &worker,
        "name-it",
        &(steps + &run_with_the_name("name")),
        &[],
    );
    send(&worker, "build-it", &run("build"), &[]);
    start(&world, &["name-it"]);
    wait_for_the_prompt(&world, "name-it");

    let inbox = open_script(&world, "name-it");
    inbox.shows("Name the bird.");
    focus_the_output(&inbox);
    inbox.keys("xjq?[/r\r");
    let name = world.running_command("name");
    assert_eq!(name.argv()[1..], ["xjq?[/r"]);
    start(&world, &["build-it"]);
    let build = world.running_command("build");

    // Each key reaches a command that reads the terminal itself. The prefix key
    // twice arrives there once.
    inbox.shows("running");
    let typed = name.ask("The tree? ", false);
    inbox.shows("The tree?");
    inbox.keys("x1q");
    inbox.keys("\x02\x02");
    inbox.keys("ab\r");
    assert_eq!(typed.wait(), "x1q\x02ab");

    // After the prefix key, the keys belong to the dashboard.
    let rows: Vec<String> = (1..=90).map(|row| format!("row {row}.\n")).collect();
    name.print(&rows.concat());
    inbox.shows("row 90.").hides("row 2.");
    inbox.keys("\x02[");
    for _ in 0..12 {
        inbox.keys("\x15");
    }
    inbox.shows("row 2.").hides("row 90.");
    inbox.keys("q");
    let typed = name.ask("The lake? ", false);
    inbox.keys("blue\r");
    assert_eq!(typed.wait(), "blue");

    // `x` stops the script, but only after a yes.
    for key in ["\r", "n"] {
        let before = inbox.screen();
        inbox.keys("\x02x");
        inbox.wait_until("confirmation", |screen| screen != before);
        inbox.keys(key);
        never_within(A_MOMENT, "the end of the script", || {
            (!name.runs()).then_some(())
        });
    }
    changes_with(&inbox, "\x02?");
    inbox.shows("stop");
    escape(&inbox);

    // `j` and `k` select another script, and the keys follow.
    build.print("the wall stands\n");
    inbox.keys("\x02j");
    inbox.shows("the wall stands");
    inbox.keys("\x02k");
    inbox.shows("row 90.");
    inbox.keys("\x02j");
    inbox.shows("the wall stands");
    let typed = build.ask("The wall? ", false);
    inbox.shows("The wall?");
    inbox.keys("red\r");
    assert_eq!(typed.wait(), "red");

    // The list takes the keys after `l`, until Enter gives them back. A move in
    // the list and a script that needs input leave them there.
    focus_the_list(&inbox);
    changes_with(&inbox, "?");
    inbox.shows("take-back");
    escape(&inbox);
    inbox.keys("k");
    inbox.shows("row 90.");
    let typed = name.ask("The sea? ", false);
    inbox.shows("The sea?");
    inbox.keys("z\x03z");
    focus_the_output(&inbox);
    inbox.keys("salt\r");
    assert_eq!(typed.wait(), "salt");
    assert!(name.runs());

    // The list gets the focus when the script with the focus ends.
    inbox.keys("\x02j");
    inbox.shows("the wall stands");
    inbox.keys("\x02x");
    confirm(&inbox);
    wait_for_the_script(&world, "build-it", "interrupted");
    inbox.hides("the wall stands");
    changes_with(&inbox, "?");
    inbox.shows("take-back");
    assert!(name.runs());
    inbox.close();

    // Another prefix key.
    world.configure("[inbox]\nprefix = \"ctrl-a\"\n");
    let inbox = open_script(&world, "name-it");
    inbox.shows("running");
    focus_the_output(&inbox);
    let typed = name.ask("The hill? ", false);
    inbox.keys("x\x02x\r");
    assert_eq!(typed.wait(), "x\x02x");
    inbox.keys("\x01x");
    confirm(&inbox);
    wait_for_the_script(&world, "name-it", "interrupted");

    the_output_gets_the_focus();
}

// VERIFIES board:leaving-asks-about-running-scripts
#[test]
fn leaving_asks_about_running_scripts() {
    let world = World::new();
    world.configure("[run]\njobs = 2\n");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let slugs = ["push-it", "build-it", "deploy-it"];
    for slug in slugs {
        world.install_command(slug);
        worker.send_script(slug, &[slug]);
    }
    let _ = worker.ask("Which way?");
    let inbox = open(&world, &[]);
    inbox.shows("Which way?");
    leave(&inbox);
    start(&world, &slugs);
    let push = world.running_command("push-it");
    let build = world.running_command("build-it");
    let states = || slugs.map(|slug| script(&world, slug)["state"].clone());
    let going_on = ["running", "running", "queued"];
    wait_for("states", || (states() == going_on).then_some(()));

    // The question tells the user about the choice to stop.
    let asks_with = |inbox: &Pty, keys: &str| {
        let before = inbox.screen();
        inbox.keys(keys);
        inbox.wait_until("question", |screen| {
            let mut new = screen
                .lines()
                .filter(|line| !before.lines().any(|known| known == *line));
            new.any(|line| line.to_lowercase().contains("stop"))
        });
    };
    let ask_to_leave = |keys: &str| {
        let inbox = open(&world, &["--tab", "decisions"]);
        inbox.shows("Which way?");
        asks_with(&inbox, keys);
        assert!(inbox.end().is_none());
        inbox
    };
    for key in ["\r", "g"] {
        let inbox = ask_to_leave("q");
        inbox.keys(key);
        assert_eq!(inbox.wait_for_the_end(), 0);
        never_within(A_MOMENT, "another state", || {
            let states = states();
            (states != going_on).then_some(states)
        });
    }

    // The user can stay.
    let inbox = ask_to_leave("q");
    escape(&inbox);
    inbox.shows("Which way?");
    never_within(A_MOMENT, "the end of the dashboard", || inbox.end());
    inbox.close();

    // From the live output, the prefix key comes first.
    let inbox = open_script(&world, "push-it");
    inbox.shows("running");
    focus_the_output(&inbox);
    asks_with(&inbox, "\x02q");
    inbox.keys("s");
    assert_eq!(inbox.wait_for_the_end(), 0);
    for slug in &slugs[..2] {
        wait_for_the_script(&world, slug, "interrupted");
    }
    assert!(!push.runs() && !build.runs());
    never_within(A_MOMENT, "a start from the queue", || {
        (!world.command_starts("deploy-it").is_empty()).then_some(())
    });
    assert_eq!(box_of(&world, "deploy-it"), "inbox");
    assert_eq!(script(&world, "deploy-it")["state"], "waiting");
}

// VERIFIES board:summary-names-each-result
#[test]
fn summary_names_each_result() {
    let world = World::new();
    world.configure("[run]\njobs = 5\n");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let slugs = ["one-it", "two-it", "three-it", "four-it", "five-it"];
    for slug in slugs {
        world.install_command(slug);
        worker.send_script(slug, &[slug]);
    }
    // The check of this one gets stricter after the script arrived.
    send(&worker, "push-it", &run("git push origin login"), &[]);
    world.configure("[run]\njobs = 5\n\n[scripts.checks]\n\"scope/needs-check\" = \"error\"\n");

    let inbox = open(&world, &["--tab", "scripts"]);
    for slug in slugs {
        inbox.shows(slug);
    }
    inbox.keys("R");
    confirm(&inbox);
    let commands = slugs.map(|slug| world.running_command(slug));
    wait_for_the_script(&world, "push-it", "held");
    commands[2].print("The disk has 2 parts.\nThe disk is full.\n");
    for (command, code) in commands.iter().zip([0, 0, 1, 0]) {
        command.end(code);
    }
    let line_with = |screen: &str, slug: &str, word: &str| {
        let mut lines = screen.lines();
        lines.any(|line| line.contains(slug) && line.contains(word))
    };
    let names = |screen: &str, slugs: &[&str]| {
        let mut slugs = slugs.iter();
        slugs.all(|slug| line_with(screen, slug, "ok")) && line_with(screen, "three-it", "failed")
    };
    never_within(A_MOMENT, "a summary before the last end", || {
        let screen = inbox.screen();
        names(&screen, &["one-it", "two-it", "four-it"]).then_some(screen)
    });
    commands[4].end(0);
    inbox.wait_until("summary", |screen| {
        names(screen, &["one-it", "two-it", "four-it", "five-it"])
            && screen.contains("The disk is full.")
            && !screen.contains("The disk has 2 parts.")
            && screen.contains("push-it")
            && screen.contains("scope/needs-check")
    });
    // A key closes the summary and does nothing else.
    inbox.keys("q");
    inbox.hides("The disk is full.");
    never_within(A_MOMENT, "the end of the dashboard", || inbox.end());
    inbox.close();
    let quiet = |slug: &str| {
        let inbox = open(&world, &["--tab", "decisions"]);
        inbox.shows("Inbox");
        never_within(A_MOMENT, "a summary again", || {
            let screen = inbox.screen();
            screen.contains(slug).then_some(screen)
        });
        leave(&inbox);
    };
    quiet("three-it");

    // No dashboard is open at the end of the next round.
    world.install_command("six");
    worker.send_script("six-it", &["six"]);
    start(&world, &["six-it"]);
    world.running_command("six").end(0);
    wait_for_the_script(&world, "six-it", "ok");
    let inbox = begin(&world, &["--tab", "decisions"]);
    inbox.wait_until("summary", |screen| line_with(screen, "six-it", "ok"));
    assert!(!inbox.screen().contains("one-it"), "{}", inbox.screen());
    inbox.close();
    quiet("six-it");
}
