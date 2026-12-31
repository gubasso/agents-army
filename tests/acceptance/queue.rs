//! The rules of `docs/specs/SPEC-queue.md`.

use std::fs;
use std::time::Duration;

use crate::dashboard::script;
use crate::support::{
    Agent, CommandRun, Output, Project, Pty, UserRun, World, never_within, wait_for, wait_up_to,
};

const ONE_SECOND: Duration = Duration::from_secs(1);

/// The project `shop` and a worker in it. The command `wait` waits for the
/// test, and `tell` ends at once.
#[track_caller]
fn shop(world: &World) -> (Project, Agent) {
    world.install_command("wait");
    world.install_command_that_ends("tell", 0);
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    (shop, worker)
}

/// Send a script with one command, which gets the slug as its first word.
#[track_caller]
fn send(agent: &Agent, slug: &str, command: &str, needs: &[&str]) -> Output {
    let text = format!(
        "version: 1\nreason: \"The test.\"\nsteps:\n  - run: {:?}\n",
        [command, slug]
    );
    let mut words = vec!["script", "new", slug, "-"];
    for need in needs {
        words.extend(["--needs", need]);
    }
    agent.run_with_stdin(&words, &text)
}

#[track_caller]
fn state(world: &World, slug: &str) -> String {
    let script = world.user(&["script", "show", slug, "--json"]).ok().json();
    script["state"].as_str().unwrap_or_default().to_owned()
}

#[track_caller]
fn wait_for_state(world: &World, slug: &str, wanted: &str) {
    wait_for(&format!("state `{wanted}` of `{slug}`"), || {
        // After a crash, the service needs a moment before it answers.
        let script = world.user(&["script", "show", slug, "--json"]);
        (script.code == 0 && script.json()["state"] == wanted).then_some(())
    });
}

/// The run of the command of this script, or nothing before its start.
fn started(world: &World, slug: &str) -> Option<CommandRun> {
    let both = ["wait", "tell"].map(|command| world.command_starts(command));
    both.into_iter()
        .flatten()
        .find(|start| start.argv().get(1).is_some_and(|word| word == slug))
}

#[track_caller]
fn wait_for_start(world: &World, slug: &str) -> CommandRun {
    wait_for(&format!("start of `{slug}`"), || started(world, slug))
}

/// Start scripts, and go on when the program has taken them.
#[track_caller]
fn start(world: &World, slugs: &[&str]) -> UserRun {
    let words = [&["run"][..], slugs, &["--yes"]].concat();
    let run = world.command(&words).start();
    for slug in slugs {
        wait_for(&format!("start of `{slug}`"), || {
            (state(world, slug) != "waiting").then_some(())
        });
    }
    run
}

fn messages_with(agent: &Agent, part: &str) -> usize {
    let messages = agent.messages();
    let fits = |message: &&String| message.contains(part);
    messages.iter().filter(fits).count()
}

/// Open the dashboard with the item of a script.
#[track_caller]
fn dashboard(world: &World, slug: &str) -> Pty {
    let item = wait_for(&format!("item of `{slug}`"), || {
        let title = format!("{slug}: The test.");
        let mut items = world.pending().into_iter();
        items.find(|item| item["title"] == title)
    });
    let id = item["id"].as_str().unwrap().to_owned();
    let inbox = world.in_terminal(&["agents-army", "inbox", &id, "--tab", "scripts"]);
    inbox.shows(slug);
    inbox
}

/// Confirm a question of the dashboard with its one key.
#[track_caller]
fn confirm(dashboard: &Pty, what: &str, mut happened: impl FnMut() -> bool) {
    dashboard.keys("y");
    wait_for(what, || happened().then_some(()));
}

/// Wait until a script asks this in the terminal. The list before the start can
/// hold the text too, so the mark of the script shows when the prompt is there.
#[track_caller]
fn wait_for_the_prompt(world: &World, terminal: &Pty, text: &str) {
    terminal.shows(text);
    wait_for("mark of the prompt", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["mark"] == "needs input")
    });
}

/// What changed on a screen, line by line, without the start that both share.
fn new_text(before: &str, after: &str) -> String {
    let mut old = before.lines();
    let mut parts = Vec::new();
    for line in after.lines() {
        let old = old.next().unwrap_or_default();
        let same = line.chars().zip(old.chars()).take_while(|(a, b)| a == b);
        parts.push(line.chars().skip(same.count()).collect::<String>());
    }
    parts.join("\n")
}

// VERIFIES queue:start-moves-to-the-queue
#[test]
#[ignore = "A start moves a script to the execution queue: needs `agents-army script` and `agents-army run`"]
fn start_moves_to_the_queue() {
    let world = World::new();
    let (_shop, worker) = shop(&world);
    let first = ["one", "two", "three"];
    for slug in first {
        let _ = send(&worker, slug, "wait", &[]).ok();
    }
    let all = world.command(&["run", "--yes"]).start();
    for slug in first {
        let _ = wait_for_start(&world, slug);
    }
    for slug in ["four", "five", "six"] {
        let _ = send(&worker, slug, "wait", &[]).ok();
    }

    let more = start(&world, &["four"]);
    let _ = wait_for_start(&world, "four");
    assert_eq!(state(&world, "five"), "waiting");
    // Two of the three marked ones, while four scripts run.
    let _ = send(&worker, "seven", "wait", &[]).ok();
    let two = start(&world, &["five", "seven"]);
    assert_eq!(state(&world, "five"), "queued");
    assert_eq!(state(&world, "seven"), "queued");
    assert_eq!(state(&world, "six"), "waiting");

    for slug in ["one", "two", "three", "four", "five", "seven"] {
        wait_for_start(&world, slug).end(0);
    }
    for run in [all, more, two] {
        let _ = run.wait().ok();
    }
    assert!(started(&world, "six").is_none());
    assert_eq!(state(&world, "six"), "waiting");
}

// VERIFIES board:summary-names-each-result
#[test]
#[ignore = "A summary names each result: needs `agents-army script` and `agents-army run`"]
fn a_run_counts_the_scripts_that_arrive() {
    let world = World::new();
    let (_shop, worker) = shop(&world);
    let _ = send(&worker, "push", "wait", &[]).ok();
    let run = start(&world, &["push"]);
    let push = wait_for_start(&world, "push");
    for number in 1..=13 {
        let _ = send(&worker, &format!("late-{number}"), "tell", &[]).ok();
    }
    push.end(0);
    let output = run.wait().ok();
    let counts = |line: &str| {
        let mut words = line.split(|sign: char| !sign.is_alphanumeric());
        !line.contains("late-") && words.any(|word| word == "13")
    };
    assert!(output.stdout.lines().any(counts), "no count in {output}");
    assert!(world.command_starts("tell").is_empty());
}

// VERIFIES queue:start-takes-the-needs-along
#[test]
#[ignore = "A start takes the needs along: needs the dashboard, `agents-army script`, and `agents-army run`"]
fn start_takes_the_needs_along() {
    let world = World::new();
    let (_shop, worker) = shop(&world);
    for (slug, needs) in [
        ("build", &[][..]),
        ("push", &["build"]),
        ("deploy", &["push"]),
        ("other", &[]),
    ] {
        let _ = send(&worker, slug, "wait", needs).ok();
    }
    let nothing_started = || {
        for slug in ["build", "push", "deploy", "other"] {
            assert_eq!(state(&world, slug), "waiting", "{slug}");
        }
    };

    let terminal = world.in_terminal(&["agents-army", "run", "deploy"]);
    terminal.shows("[y/N]").shows("push").shows("build");
    terminal.keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert_eq!(terminal.screen().matches("[y/N]").count(), 1);
    nothing_started();

    // The dashboard asks too, and Enter means no.
    let inbox = dashboard(&world, "deploy");
    let before = inbox.screen();
    inbox.keys("r");
    // The names come with the question, beside their lines in the list.
    inbox.wait_until("question with the names of the needs", |screen| {
        let question = new_text(&before, screen);
        question.contains("push") && question.contains("build")
    });
    inbox.keys("\r");
    never_within(ONE_SECOND, "start with no confirmation", || {
        (state(&world, "build") != "waiting").then_some(())
    });
    nothing_started();
    inbox.close();

    let terminal = world.in_terminal(&["agents-army", "run", "deploy"]);
    terminal.shows("[y/N]").keys("y\r");
    let build = wait_for_start(&world, "build");
    for slug in ["push", "deploy"] {
        assert_eq!(state(&world, slug), "queued");
        assert!(started(&world, slug).is_none());
    }
    assert_eq!(state(&world, "other"), "waiting");
    build.end(0);
    wait_for_start(&world, "push").end(0);
    wait_for_start(&world, "deploy").end(0);
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(terminal.screen().matches("[y/N]").count(), 1);
}

// VERIFIES queue:queued-script-can-go-back
#[test]
#[ignore = "A queued script can go back: needs the dashboard, `agents-army script`, and `agents-army run`"]
fn queued_script_can_go_back() {
    let world = World::new();
    let (_shop, worker) = shop(&world);
    let _ = send(&worker, "push", "wait", &[]).ok();
    let _ = send(&worker, "deploy", "wait", &["push"]).ok();
    let _ = send(&worker, "announce", "wait", &["deploy"]).ok();
    let _ = send(&worker, "docs", "wait", &["push"]).ok();
    let run = start(&world, &["push", "deploy", "announce", "docs"]);
    let push = wait_for_start(&world, "push");

    // One that runs does not go back.
    let inbox = dashboard(&world, "push");
    inbox.keys("u");
    never_within(ONE_SECOND, "change of a running script", || {
        (state(&world, "push") != "running" || !push.runs()).then_some(())
    });
    inbox.close();

    let inbox = dashboard(&world, "deploy");
    inbox.keys("u");
    wait_for_state(&world, "deploy", "waiting");
    wait_for_state(&world, "announce", "waiting");
    assert_eq!(state(&world, "docs"), "queued");
    assert!(push.runs());
    assert_eq!(state(&world, "push"), "running");
    push.end(0);
    wait_for_start(&world, "docs").end(0);
    wait_for_state(&world, "docs", "ok");
    for slug in ["deploy", "announce"] {
        assert_eq!(state(&world, slug), "waiting");
        assert!(started(&world, slug).is_none());
    }
    inbox.close();
    let _ = run.wait();

    let again = start(&world, &["deploy"]);
    wait_for_start(&world, "deploy").end(0);
    let _ = again.wait().ok();
}

// VERIFIES queue:yes-holds-the-unclear-scripts
#[test]
#[ignore = "A run with no question holds what needs a look: needs `agents-army script` and `agents-army run`"]
fn yes_holds_the_unclear_scripts() {
    let world = World::new();
    let (shop, worker) = shop(&world);
    world.configure("[run]\nwatch = [\"justfile\"]\n");
    let login = shop.worktree("login");
    shop.commit_in(&login, "justfile", "deploy:\n");
    let other = world.open("worker-login", "worker", &login);
    let _ = send(&worker, "clear", "tell", &[]).ok();
    let _ = send(&other, "new-recipe", "tell", &[]).ok();
    let _ = send(
        &worker,
        "after-the-recipe",
        "tell",
        &["worker-login/new-recipe"],
    )
    .ok();
    let asks = "version: 1\nreason: \"The test.\"\nsteps:\n  \
                - ask: { save: word, text: \"Which word?\" }\n  - run: [tell, asks]\n";
    let _ = worker
        .run_with_stdin(&["script", "new", "asks", "-"], asks)
        .ok();
    let _ = send(&worker, "after-the-question", "tell", &["asks"]).ok();
    let outside = world.path("~/outside");
    fs::create_dir_all(&outside).unwrap();
    let steps = "version: 1\nreason: \"The test.\"\nsteps:\n  - run: [tell, outside]\n";
    fs::write(outside.join("outside.yaml"), steps).unwrap();
    let folder = outside.display().to_string();
    let _ = worker
        .run_program(&[
            "env",
            "-C",
            &folder,
            "agents-army",
            "script",
            "new",
            "outside",
            "outside.yaml",
        ])
        .ok();

    let output = world.user(&["run", "--yes"]).ok();
    assert_eq!(state(&world, "clear"), "ok");
    let pending = world.pending();
    let stay = [
        ("new-recipe", "justfile"),
        ("after-the-recipe", "new-recipe"),
        ("asks", "terminal"),
        ("after-the-question", "asks"),
        ("outside", "check"),
    ];
    for (slug, reason) in stay {
        assert_eq!(state(&world, slug), "waiting");
        assert!(started(&world, slug).is_none());
        let line = output
            .stdout
            .lines()
            .find(|line| line.contains(slug) && line.contains(reason));
        assert!(line.is_some(), "no `{slug}` with `{reason}` in {output}");
        let item = pending
            .iter()
            .find(|item| item["title"] == format!("{slug}: The test."));
        assert_eq!(item.unwrap()["box"], "inbox", "{slug}");
    }

    // Each script stays back, so nothing runs, and that is no failure.
    let output = world.user(&["run", "--yes"]).ok();
    for (slug, _) in stay {
        assert_eq!(state(&world, slug), "waiting");
        assert!(output.stdout.contains(slug), "no `{slug}` in {output}");
    }

    // With a terminal, a prompt holds nothing back.
    let terminal = world.in_terminal(&["agents-army", "run", "--yes"]);
    wait_for_the_prompt(&world, &terminal, "Which word?");
    terminal.keys("heron\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(state(&world, "asks"), "ok");
    assert_eq!(state(&world, "after-the-question"), "ok");
    assert_eq!(state(&world, "new-recipe"), "waiting");
}

/// The lines of a terminal that hold a text all carry the name of the script.
#[track_caller]
fn each_line_carries_the_name(terminal: &Pty, text: &str, slug: &str) {
    let lines = terminal.lines();
    let lines: Vec<&String> = lines.iter().filter(|line| line.contains(text)).collect();
    assert!(!lines.is_empty(), "no `{text}` in {}", terminal.screen());
    for line in lines {
        assert!(line.contains(slug), "no `{slug}` in `{line}`");
    }
}

// VERIFIES queue:plain-terminal-runs-the-queue
#[test]
#[ignore = "A plain terminal can run the queue: needs `agents-army script` and `agents-army run`"]
fn plain_terminal_runs_the_queue() {
    let world = World::new();
    let (shop, worker) = shop(&world);
    let _ = send(&worker, "copy-a", "wait", &[]).ok();
    let _ = send(&worker, "copy-b", "wait", &[]).ok();
    let nothing_started = || {
        assert_eq!(state(&world, "copy-a"), "waiting");
        assert_eq!(state(&world, "copy-b"), "waiting");
    };

    let output = world.user(&["run"]).ok();
    let text = format!("{}{}", output.stdout, output.stderr);
    assert!(text.contains("terminal"), "{output}");
    assert!(text.contains("--yes"), "{output}");
    nothing_started();
    for no in ["\r", "n\r"] {
        let terminal = world.in_terminal(&["agents-army", "run"]);
        terminal.shows("copy-a").shows("copy-b").shows("[y/N]");
        terminal.keys(no);
        assert_eq!(terminal.wait_for_the_end(), 0);
        nothing_started();
    }
    // Another answer asks again, three times at most.
    let terminal = world.in_terminal(&["agents-army", "run"]);
    let asked = |times: usize| {
        terminal.wait_until(&format!("question {times}"), |_| {
            terminal.raw().matches("[y/N]").count() == times
        });
    };
    for times in 1..=3 {
        asked(times);
        assert_eq!(terminal.end(), None);
        terminal.keys("maybe\r");
    }
    assert_eq!(terminal.wait_for_the_end(), 0);
    asked(3);
    nothing_started();

    let terminal = world.in_terminal(&["agents-army", "run"]);
    terminal.shows("[y/N]").keys("later\r");
    terminal.wait_until("second question", |_| {
        terminal.raw().matches("[y/N]").count() == 2
    });
    terminal.keys("y\r");
    let (a, b) = (
        wait_for_start(&world, "copy-a"),
        wait_for_start(&world, "copy-b"),
    );
    a.print("the first bird\nthe second bird\n");
    b.print("a fish\n");
    terminal.shows("the second bird").shows("a fish");
    b.end(3);
    assert_eq!(terminal.end(), None);
    a.end(0);
    assert_eq!(terminal.wait_for_the_end(), 1);
    each_line_carries_the_name(&terminal, "bird", "copy-a");
    each_line_carries_the_name(&terminal, "fish", "copy-b");
    let summary = |slug: &str, result: &str| {
        let line = terminal
            .lines()
            .into_iter()
            .rfind(|line| line.contains(slug) && line.contains(result));
        assert!(line.is_some(), "{slug}: {}", terminal.screen());
    };
    summary("copy-a", "ok");
    summary("copy-b", "failed");

    a_named_script_has_to_run(&world, &shop, &worker);
    keys_go_to_one_script_at_a_time(&world, &worker);
    ctrl_c_leaves_the_view(&world, &worker);
}

#[track_caller]
fn keys_go_to_one_script_at_a_time(world: &World, worker: &Agent) {
    for slug in ["ask-a", "ask-b"] {
        let text = format!(
            "version: 1\nreason: \"The test.\"\nsteps:\n  \
             - run: [wait, {slug}]\n  \
             - ask: {{ save: word, text: \"The word of {slug}?\" }}\n  \
             - run: [tell, {slug}, \"{{word}}\"]\n"
        );
        let _ = worker
            .run_with_stdin(&["script", "new", slug, "-"], &text)
            .ok();
    }
    let terminal = world.in_terminal(&["agents-army", "run", "--yes"]);
    let starts = ["ask-a", "ask-b"].map(|slug| wait_for_start(world, slug));
    // The list before the start can hold the texts of the prompts too.
    let list = terminal.raw().len();
    for start in starts {
        start.end(0);
    }
    let is_first = |slug: &str| terminal.raw()[list..].contains(&format!("The word of {slug}?"));
    wait_for("first question", || {
        (is_first("ask-a") || is_first("ask-b")).then_some(())
    });
    never_within(ONE_SECOND, "second question", || {
        (is_first("ask-a") && is_first("ask-b")).then_some(())
    });
    let (first, second) = if is_first("ask-a") {
        ("ask-a", "ask-b")
    } else {
        ("ask-b", "ask-a")
    };
    terminal.keys("heron\r");
    wait_for("second question", || is_first(second).then_some(()));
    terminal.keys("crow\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    for (slug, word) in [(first, "heron"), (second, "crow")] {
        let mut tells = world.command_starts("tell").into_iter();
        let tell = tells.find(|start| start.argv()[1] == slug);
        assert_eq!(tell.unwrap().argv()[2], word);
    }

    // Ctrl-C goes to the script that has the keys.
    let _ = send(worker, "goes-on", "wait", &[]).ok();
    let text = "version: 1\nreason: \"The test.\"\nsteps:\n  \
                - ask: { save: word, text: \"The last word?\" }\n";
    let _ = worker
        .run_with_stdin(&["script", "new", "ask-c", "-"], text)
        .ok();
    let terminal = world.in_terminal(&["agents-army", "run", "--yes"]);
    wait_for_the_prompt(world, &terminal, "The last word?");
    terminal.keys("\x03");
    wait_for_state(world, "ask-c", "interrupted");
    assert_eq!(terminal.end(), None);
    wait_for_start(world, "goes-on").end(0);
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert_eq!(state(world, "goes-on"), "ok");
}

/// The user names a script, so each run that does not end it as `ok` is a failure.
#[track_caller]
fn a_named_script_has_to_run(world: &World, shop: &Project, worker: &Agent) {
    let _ = send(worker, "named", "wait", &[]).ok();
    let waits = || assert_eq!(state(world, "named"), "waiting");
    let output = world.user(&["run", "named"]).refused();
    for part in ["named", "terminal", "--yes"] {
        assert!(output.text().contains(part), "no `{part}` in {output}");
    }
    waits();
    let _ = world.user(&["run", "named", "--list"]).ok().says("named");
    for answers in [&["\r"][..], &["n\r"], &["maybe\r"; 3]] {
        let terminal = world.in_terminal(&["agents-army", "run", "named"]);
        for (number, answer) in answers.iter().enumerate() {
            terminal.wait_until("next question", |_| {
                terminal.raw().matches("[y/N]").count() == number + 1
            });
            terminal.keys(answer);
        }
        assert_eq!(terminal.wait_for_the_end(), 1, "{answers:?}");
        waits();
    }

    // One that asks something stays back with no terminal.
    let asks = "version: 1\nreason: \"The test.\"\nsteps:\n  \
                - ask: { save: word, text: \"Which bird?\" }\n";
    let new = ["script", "new", "asks-alone", "-"];
    let _ = worker.run_with_stdin(&new, asks).ok();
    let output = world.user(&["run", "asks-alone", "--yes"]).refused();
    let _ = output.says("asks-alone").says("terminal");
    assert_eq!(state(world, "asks-alone"), "waiting");
    let _ = worker.run(&["script", "withdraw", "asks-alone"]).ok();

    // The file of this one changed after its check.
    let file = shop.dir.join("deploy.yaml");
    let steps = "version: 1\nreason: \"The test.\"\nsteps:\n  - run: [tell, deploy]\n";
    fs::write(&file, steps).unwrap();
    let new = ["script", "new", "deploy", "deploy.yaml"];
    let _ = worker.run(&new).ok();
    fs::write(&file, steps.replace("deploy", "all")).unwrap();
    let told = world.command_starts("tell").len();
    let output = world.user(&["run", "deploy", "--yes"]).refused();
    for part in ["deploy", "integrity/changed"] {
        assert!(output.text().contains(part), "no `{part}` in {output}");
    }
    assert_eq!(world.command_starts("tell").len(), told);
    let _ = worker.run(&["script", "withdraw", "deploy"]).ok();

    // A script that does not wait does not run again.
    let _ = worker.run(&["script", "withdraw", "named"]).ok();
    for (slug, state) in [("named", "withdrawn"), ("copy-a", "ok")] {
        let before = script(world, slug);
        let output = world.user(&["run", slug, "--yes"]).refused();
        assert!(output.text().contains(slug), "{output}");
        assert_eq!(before["state"], state);
        assert_eq!(script(world, slug), before);
    }
}

#[track_caller]
fn ctrl_c_leaves_the_view(world: &World, worker: &Agent) {
    for (slug, failed, named) in [
        ("leave-a", false, false),
        ("leave-b", true, false),
        ("leave-c", false, true),
    ] {
        let _ = send(worker, slug, "wait", &[]).ok();
        if failed {
            let _ = send(worker, "fails", "wait", &[]).ok();
        }
        let mut words = vec!["agents-army", "run", "--yes"];
        if named {
            words.push(slug);
        }
        let terminal = world.in_terminal(&words);
        let command = wait_for_start(world, slug);
        if failed {
            wait_for_start(world, "fails").end(2);
            wait_for_state(world, "fails", "failed");
        }
        command.print("it goes on\n");
        terminal.shows("it goes on").keys("\x03");
        // The named script did not end as `ok`, because it still runs.
        assert_eq!(terminal.wait_for_the_end(), i32::from(failed || named));
        assert!(command.runs());
        assert_eq!(state(world, slug), "running");
        command.end(0);
        wait_for_state(world, slug, "ok");
    }
}

// VERIFIES queue:needs-run-first
#[test]
#[ignore = "A script runs only after each need ended well: needs `agents-army script`, `agents-army run`, and `agents-army docs`"]
fn needs_run_first() {
    let world = World::new();
    let (shop, worker) = shop(&world);
    let other = world.open("worker-other", "worker", &shop.dir);
    let _ = send(&worker, "push", "wait", &[]).ok();
    // The need is a script of another soldier.
    let _ = send(&other, "deploy", "wait", &["worker-shop/push"]).ok();
    let run = start(&world, &["deploy", "push"]);
    let push = wait_for_start(&world, "push");
    assert_eq!(state(&world, "deploy"), "queued");
    never_within(ONE_SECOND, "start of `deploy`", || {
        started(&world, "deploy").map(|start| start.pid())
    });
    push.end(0);
    wait_for_start(&world, "deploy").end(0);
    let _ = run.wait().ok();

    // A need that ended as `ok` is met, and the others are refused.
    let _ = send(&worker, "docs", "tell", &["push"]).ok();
    let _ = world.user(&["run", "docs", "--yes"]).ok();
    let _ = send(&worker, "late", "tell", &["no-such-script"])
        .refused()
        .says("no-such-script");
    let _ = send(&worker, "broken", "wait", &[]).ok();
    let run = start(&world, &["broken"]);
    wait_for_start(&world, "broken").end(1);
    let _ = run.wait().refused();
    let _ = send(&worker, "late", "tell", &["broken"])
        .refused()
        .says("broken");
    let _ = world.user(&["script", "show", "late"]).refused();

    // A new version can name other needs, but no circle.
    let _ = send(&worker, "one", "tell", &[]).ok();
    let _ = send(&worker, "two", "tell", &["one"]).ok();
    let _ = send(&worker, "three", "tell", &["two"]).ok();
    let circle = send(&worker, "one", "wait", &["three"]).refused();
    let _ = circle.says("one").says("two").says("three");
    let _ = send(&worker, "one", "tell", &["one"]).refused();
    let _ = send(&worker, "two", "tell", &[]).ok();
    let _ = send(&worker, "one", "tell", &["three"]).ok();
    let _ = world.user(&["run", "one", "two", "three", "--yes"]).ok();
    let order: Vec<String> = world
        .command_starts("tell")
        .iter()
        .map(|start| start.argv()[1].clone())
        .collect();
    assert_eq!(order, ["docs", "two", "three", "one"]);
}

/// Blocked scripts wait again, and none starts by itself.
#[track_caller]
fn waits_for_the_user(world: &World, slugs: &[&str]) {
    for slug in slugs {
        wait_for_state(world, slug, "waiting");
    }
    never_within(ONE_SECOND, "start with no user", || {
        let mut slugs = slugs.iter();
        slugs.find(|slug| state(world, slug) != "waiting" || started(world, slug).is_some())
    });
}

#[track_caller]
fn stays_blocked(world: &World, slug: &str) {
    never_within(ONE_SECOND, "end of the block", || {
        let state = state(world, slug);
        (state != "blocked").then_some(state)
    });
}

/// A new version of one failed need is not enough. A need that no longer exists
/// blocks the script too.
#[track_caller]
fn two_failed_needs_block_a_script(world: &World, worker: &Agent) {
    let needs = ["north", "south"];
    for need in needs {
        let _ = send(worker, need, "wait", &[]).ok();
    }
    let _ = send(worker, "meet", "tell", &needs).ok();
    let _ = send(worker, "part", "tell", &["south"]).ok();
    let run = start(world, &["north", "south", "meet", "part"]);
    for need in needs {
        wait_for_start(world, need).end(1);
        wait_for_state(world, need, "failed");
    }
    let _ = run.wait().refused();
    assert_eq!(state(world, "meet"), "blocked");

    let _ = send(worker, "north", "tell", &[]).ok();
    stays_blocked(world, "meet");
    let _ = send(worker, "south", "tell", &[]).ok();
    waits_for_the_user(world, &["meet", "part"]);
    let _ = world.user(&["run", "north", "south", "meet", "--yes"]).ok();
    assert_eq!(state(world, "meet"), "ok");
    assert_eq!(state(world, "part"), "waiting");

    let _ = send(worker, "east", "wait", &[]).ok();
    let _ = send(worker, "after-east", "tell", &["east"]).ok();
    let run = start(world, &["east"]);
    wait_for_start(world, "east").end(1);
    let _ = run.wait().refused();
    wait_for_state(world, "after-east", "blocked");
    let _ = worker.run(&["script", "done", "east"]).ok();
    stays_blocked(world, "after-east");
}

// VERIFIES queue:failed-need-blocks-only-its-chain
#[test]
#[ignore = "A failure stops only what depends on it: needs `agents-army script` and `agents-army run`"]
fn failed_need_blocks_only_its_chain() {
    let world = World::new();
    let (shop, worker) = shop(&world);
    let other = world.open("worker-other", "worker", &shop.dir);
    let _ = send(&worker, "push", "wait", &[]).ok();
    let _ = send(&worker, "docs", "wait", &[]).ok();
    let _ = send(&other, "deploy", "tell", &["worker-shop/push"]).ok();
    let third = world.open("worker-third", "worker", &shop.dir);
    let _ = send(&third, "announce", "tell", &["worker-other/deploy"]).ok();
    let run = start(&world, &["push", "docs", "deploy", "announce"]);
    let docs = wait_for_start(&world, "docs");
    wait_for_start(&world, "push").end(1);
    wait_for_state(&world, "deploy", "blocked");
    wait_for_state(&world, "announce", "blocked");
    let blocked = world
        .user(&["script", "show", "deploy", "--json"])
        .ok()
        .json();
    let reason = blocked["reason"].as_str().unwrap();
    assert!(reason.contains("push"), "{blocked}");
    assert!(docs.runs());
    docs.end(0);
    let _ = run.wait().refused();
    assert_eq!(state(&world, "docs"), "ok");
    assert!(started(&world, "deploy").is_none());
    for (soldier, slug) in [(&other, "deploy"), (&third, "announce")] {
        let _ = soldier.wait_for_message(slug);
        never_within(ONE_SECOND, "second message about the block", || {
            (messages_with(soldier, slug) != 1).then_some(())
        });
    }

    // A new version of the need waits, so both wait for the user again. Their
    // soldiers do nothing for that.
    let _ = send(&worker, "push", "tell", &[]).ok();
    waits_for_the_user(&world, &["deploy", "announce"]);
    let _ = world.user(&["run", "push", "--yes"]).ok();
    waits_for_the_user(&world, &["deploy", "announce"]);
    let _ = world.user(&["run", "deploy", "announce", "--yes"]).ok();
    for slug in ["deploy", "announce"] {
        assert_eq!(state(&world, slug), "ok");
    }
    two_failed_needs_block_a_script(&world, &worker);

    // A withdrawn need stops them too, and a held one does not.
    let _ = send(&worker, "gone", "tell", &[]).ok();
    let _ = send(&other, "after-gone", "tell", &["worker-shop/gone"]).ok();
    let _ = worker.run(&["script", "withdraw", "gone"]).ok();
    wait_for_state(&world, "after-gone", "blocked");
    let _ = other.wait_for_message("after-gone");
    stays_blocked(&world, "after-gone");
    // A new script with the slug of the need takes its place.
    let _ = send(&worker, "gone", "tell", &[]).ok();
    waits_for_the_user(&world, &["after-gone"]);
    let _ = world.user(&["run", "gone", "after-gone", "--yes"]).ok();
    assert_eq!(state(&world, "after-gone"), "ok");

    let file = shop.dir.join("held.yaml");
    let text = "version: 1\nreason: \"The test.\"\nsteps:\n  - run: [tell, held]\n";
    fs::write(&file, text).unwrap();
    let _ = worker.run(&["script", "new", "held", "held.yaml"]).ok();
    let _ = send(&other, "after-held", "tell", &["worker-shop/held"]).ok();
    fs::write(&file, text.replace("held]", "changed]")).unwrap();
    let run = world
        .command(&["run", "held", "after-held", "--yes"])
        .start();
    wait_for_state(&world, "held", "held");
    assert_eq!(state(&world, "after-held"), "queued");
    let _ = worker.run(&["script", "new", "held", "held.yaml"]).ok();
    let _ = world.user(&["run", "held", "--yes"]).ok();
    wait_for_state(&world, "after-held", "ok");
    drop(run);
}

// VERIFIES queue:free-place-takes-the-next
#[test]
#[ignore = "A free place takes the next script by itself: needs `agents-army script` and `agents-army run`"]
fn one_start_keeps_the_order_of_the_soldiers() {
    let world = World::new();
    world.configure("[run]\njobs = 1\n");
    let (shop, worker) = shop(&world);
    let other = world.open("worker-other", "worker", &shop.dir);
    let sent = ["roof", "door", "wall", "lamp"];
    for (number, slug) in sent.iter().enumerate() {
        let agent = if number % 2 == 0 { &worker } else { &other };
        let _ = send(agent, slug, "wait", &[]).ok();
    }
    let list = world.user(&["run", "--list"]).ok().stdout;
    let places = sent.map(|slug| list.find(slug));
    assert!(places.iter().all(Option::is_some), "{list}");
    assert!(places.is_sorted(), "{list}");

    let run = start(&world, &["lamp", "wall", "door", "roof"]);
    for slug in sent {
        let _ = wait_for_start(&world, slug);
        let starts = world.command_starts("wait");
        let running = starts.iter().filter(|start| start.runs()).count();
        assert_eq!(running, 1, "while `{slug}` runs");
        started(&world, slug).unwrap().end(0);
    }
    let _ = run.wait().ok();
    let starts = world.command_starts("wait");
    let order: Vec<&str> = starts
        .iter()
        .map(|start| start.argv()[1].as_str())
        .collect();
    assert_eq!(order, sent);
}

// VERIFIES queue:free-place-takes-the-next
#[test]
#[ignore = "A free place takes the next script by itself: needs `agents-army script` and `agents-army run`"]
fn free_place_takes_the_next() {
    let world = World::new();
    let (_shop, worker) = shop(&world);
    let slugs = ["one", "two", "three", "four", "five", "six"];
    for slug in slugs {
        let _ = send(&worker, slug, "wait", &[]).ok();
    }
    let _ = send(&worker, "after-four", "wait", &["four"]).ok();
    let mut runs = Vec::new();
    // The script behind a need stands before `five`, and keeps its turn.
    for slug in ["one", "two", "three", "four", "after-four", "five", "six"] {
        runs.push(start(&world, &[slug]));
    }
    for slug in &slugs[..4] {
        let _ = wait_for_start(&world, slug);
    }
    assert_eq!(state(&world, "five"), "queued");
    assert_eq!(world.command_starts("wait").len(), 4);

    let end = |slug: &str| wait_for_start(&world, slug).end(0);
    end("two");
    wait_up_to(ONE_SECOND, "start of `five`", || started(&world, "five"));
    assert!(started(&world, "six").is_none());
    assert_eq!(state(&world, "six"), "queued");
    end("four");
    wait_up_to(ONE_SECOND, "start of `after-four`", || {
        started(&world, "after-four")
    });
    assert!(started(&world, "six").is_none());
    end("one");
    wait_up_to(ONE_SECOND, "start of `six`", || started(&world, "six"));
    for slug in ["three", "five", "after-four", "six"] {
        end(slug);
    }
    for run in runs {
        let _ = run.wait().ok();
    }
}

// VERIFIES queue:queue-outlives-the-screen
#[test]
#[ignore = "The queue goes on without its screen: needs the dashboard, `agents-army script`, and `agents-army run`"]
fn queue_outlives_the_screen() {
    let world = World::new();
    let (_shop, worker) = shop(&world);
    let slugs = ["one", "two", "three", "four", "five", "six"];
    for slug in slugs {
        let _ = send(&worker, slug, "wait", &[]).ok();
    }
    let inbox = dashboard(&world, "one");
    inbox.keys("R");
    confirm(&inbox, "start of every script", || {
        world.command_starts("wait").len() == 4
    });
    let mut running: Vec<CommandRun> = world.command_starts("wait");
    for command in &running {
        command.print(&format!("the start of {}\n", command.argv()[1]));
    }
    inbox.close();
    let _ = inbox.wait_for_the_end();
    for command in &running {
        assert!(command.runs());
        command.print(&format!("the end of {}\n", command.argv()[1]));
    }
    running.remove(0).end(0);
    let fifth = wait_for("fifth script", || {
        world.command_starts("wait").into_iter().nth(4)
    });
    fifth.print(&format!(
        "the start of {0}\nthe end of {0}\n",
        fifth.argv()[1]
    ));
    running.push(fifth);
    for command in &running {
        let slug = &command.argv()[1];
        let inbox = dashboard(&world, slug);
        inbox
            .shows(&format!("the start of {slug}"))
            .shows(&format!("the end of {slug}"));
        inbox.close();
    }

    // The terminal of a run closes too.
    let _ = send(&worker, "seven", "wait", &[]).ok();
    let terminal = world.in_terminal(&["agents-army", "run", "seven", "--yes"]);
    wait_for_state(&world, "seven", "queued");
    terminal.close();
    let _ = terminal.wait_for_the_end();
    let mut left = vec!["seven"];
    left.extend(slugs.iter().filter(|slug| started(&world, slug).is_none()));
    assert_eq!(left.len(), 2);
    for command in running {
        command.end(0);
    }
    for slug in left {
        wait_for_start(&world, slug).end(0);
        wait_for_state(&world, slug, "ok");
    }
}

// VERIFIES queue:restart-empties-the-queue
#[test]
#[ignore = "A restart of the host starts nothing by itself: needs `agents-army script`, `agents-army run`, and `agents-army service restart`"]
fn restart_empties_the_queue() {
    let mut world = World::new();
    let (_shop, worker) = shop(&world);
    world.configure("[run]\njobs = 1\n");
    for slug in ["one", "two", "three", "four", "five", "six"] {
        let _ = send(&worker, slug, "wait", &[]).ok();
    }

    // A restart of the service waits for the running script, and then the queue
    // goes on.
    for slug in ["seven", "eight", "nine"] {
        let _ = send(&worker, slug, "wait", &[]).ok();
    }
    let runs = ["seven", "nine", "eight"].map(|slug| start(&world, &[slug]));
    let seven = wait_for_start(&world, "seven");
    let service = world.service.pid();
    let _ = send(&worker, "ten", "wait", &[]).ok();
    let restart = world.in_terminal(&["agents-army", "service", "restart"]);
    // The restart names the script that it waits for.
    restart.shows("seven");
    // A start during this wait joins the end of the queue.
    let late = start(&world, &["ten"]);
    assert_eq!(state(&world, "ten"), "queued");
    seven.end(0);
    assert_eq!(restart.wait_for_the_end(), 0);
    assert_ne!(world.service.pid(), service);
    let nine = wait_for_start(&world, "nine");
    assert_eq!(state(&world, "eight"), "queued");
    nine.end(0);
    let eight = wait_for_start(&world, "eight");
    assert_eq!(state(&world, "ten"), "queued");
    eight.end(0);
    wait_for_start(&world, "ten").end(0);
    wait_for_state(&world, "ten", "ok");
    assert_eq!(state(&world, "eight"), "ok");
    drop((runs, late));

    // A failure of the service keeps the queue and its order too.
    let mut runs = Vec::new();
    for slug in ["one", "three", "two", "four"] {
        runs.push(start(&world, &[slug]));
    }
    let _ = wait_for_start(&world, "one");
    world.service.crash();
    wait_for_state(&world, "one", "interrupted");
    wait_for_start(&world, "three").end(0);
    let two = wait_for_start(&world, "two");
    assert_eq!(state(&world, "four"), "queued");
    two.end(0);
    let _ = wait_for_start(&world, "four");
    drop(runs);

    let _ = send(&worker, "after-four", "wait", &["four"]).ok();
    let runs = ["five", "after-four", "six"].map(|slug| start(&world, &[slug]));
    assert_eq!(state(&world, "after-four"), "queued");
    world.restart_the_host();
    drop(runs);
    assert_eq!(state(&world, "four"), "interrupted");
    // A script behind an interrupted one is blocked, and the others wait.
    wait_for_state(&world, "after-four", "blocked");
    never_within(ONE_SECOND, "start with no user", || {
        started(&world, "five")
            .or_else(|| started(&world, "six"))
            .map(|start| start.pid())
    });
    for slug in ["five", "six"] {
        assert_eq!(state(&world, slug), "waiting");
    }
    let run = start(&world, &["six"]);
    wait_for_start(&world, "six").end(0);
    let _ = run.wait().ok();
    assert!(started(&world, "five").is_none());
}
