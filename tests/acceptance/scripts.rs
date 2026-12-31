//! The rules of `docs/specs/SPEC-scripts.md`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::process::Signal;
use serde_json::Value;

use crate::dashboard::open_behind_a_summary;
use crate::support::{
    Agent, CommandRun, Output, Project, Pty, World, ignored_signals, never_within, processes,
    signal, wait_for, wait_up_to,
};

const HEAD: &str = "version: 1\nreason: \"The test.\"\nsteps:\n";

/// One `run` step for each command.
fn steps(commands: &[&[&str]]) -> String {
    let lines: Vec<String> = commands
        .iter()
        .map(|command| format!("  - run: {command:?}\n"))
        .collect();
    format!("{HEAD}{}", lines.concat())
}

/// The project `shop` and a worker in it.
#[track_caller]
fn shop(world: &World) -> (Project, Agent) {
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    (shop, worker)
}

/// Send a script of steps with more options.
#[track_caller]
fn send(agent: &Agent, slug: &str, options: &[&str], text: &str) -> Output {
    let words = [&["script", "new", slug, "-"][..], options].concat();
    agent.run_with_stdin(&words, text)
}

/// The id that `agents-army script new` prints, alone on stdout.
#[track_caller]
fn id_of(output: &Output) -> String {
    let line = output.stdout.strip_suffix('\n').unwrap_or(&output.stdout);
    let id = line.strip_prefix("id=").unwrap_or_default();
    let number = id.strip_prefix('s').unwrap_or_default();
    let is_a_number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    assert!(is_a_number, "no line `id=s<number>` alone in {output}");
    id.to_owned()
}

#[track_caller]
fn record(world: &World, slug: &str) -> Value {
    world.user(&["script", "show", slug, "--json"]).ok().json()
}

#[track_caller]
fn state(world: &World, slug: &str) -> String {
    let script = record(world, slug);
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

/// The user starts one script and waits for its end.
#[track_caller]
fn run(world: &World, slug: &str) -> Output {
    world.user(&["run", slug, "--yes"])
}

/// How many messages of an agent hold a text.
fn messages_with(agent: &Agent, text: &str) -> usize {
    let messages = agent.messages();
    messages.iter().filter(|one| one.contains(text)).count()
}

/// Whether one line shows all of these words. The specs leave open how a line
/// shows a command, so each argument counts alone.
fn on_one_line(text: &str, words: &[&str]) -> bool {
    text.lines()
        .any(|line| words.iter().all(|word| line.contains(word)))
}

/// Whether a text holds this word, and not only a longer one around it.
fn has_word(text: &str, word: &str) -> bool {
    text.split(|sign: char| !sign.is_alphanumeric())
        .any(|part| part == word)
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

/// The id of the item of a script of this soldier.
#[track_caller]
fn item_of(world: &World, soldier: &str) -> String {
    let item = world.wait_for_item("script", Some(soldier));
    item["id"].as_str().unwrap().to_owned()
}

/// Open the dashboard with this item.
#[track_caller]
fn dashboard(world: &World, item: &str) -> Pty {
    open_behind_a_summary(world, item, "")
}

// VERIFIES scripts:runs-exactly-as-checked
#[test]
#[ignore = "A script runs exactly as it was checked: needs `agents-army script`, `agents-army run`, and `agents-army docs`"]
fn runs_exactly_as_checked() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    world.install_command_that_ends("destroy", 0);
    let (shop, worker) = shop(&world);
    let nothing_ran = || {
        assert_eq!(world.command_starts("push").len(), 0);
        assert_eq!(world.command_starts("destroy").len(), 0);
    };
    let file = shop.dir.join("push.yaml");
    fs::write(&file, steps(&[&["push", "origin"]])).unwrap();
    let _ = worker
        .run(&["script", "new", "push-login", "push.yaml"])
        .ok();
    let list = world.user(&["run", "--list"]).ok().stdout;
    assert!(on_one_line(&list, &["push", "origin"]), "{list}");
    fs::write(&file, steps(&[&["destroy"], &["push", "origin"]])).unwrap();
    let _ = run(&world, "push-login").refused();
    let held = record(&world, "push-login");
    assert_eq!(held["state"], "held", "{held}");
    let reason = held["reason"].as_str().unwrap();
    assert!(reason.contains("integrity/changed"), "{held}");
    nothing_ran();
    let message = worker.wait_for_message("integrity/changed");
    assert!(message.contains("push-login"), "{message}");

    // The soldier sends another version while the user reads this one.
    let _ = send(&worker, "read-first", &[], &steps(&[&["push", "docs"]])).ok();
    let terminal = world.in_terminal(&["agents-army", "run", "read-first"]);
    terminal.shows("[y/N]");
    let screen = terminal.screen();
    assert!(on_one_line(&screen, &["push", "docs"]), "{screen}");
    let _ = send(&worker, "read-first", &[], &steps(&[&["destroy"]])).ok();
    let asked = terminal.raw().len();
    terminal.keys("y\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    let said = terminal.raw().split_off(asked);
    assert!(said.contains("read-first"), "no word about it in {said}");
    assert_eq!(state(&world, "read-first"), "waiting");
    nothing_ran();

    // The checks run again, so a stricter configuration holds the script.
    let behind: &[&str] = &["setsid", "destroy"];
    world.configure("[scripts.checks]\n\"command/left-behind\" = \"off\"\n");
    let _ = send(&worker, "leave-it-behind", &[], &steps(&[behind])).ok();
    world.configure("");
    let _ = run(&world, "leave-it-behind").refused();
    let held = record(&world, "leave-it-behind");
    assert_eq!(held["state"], "held", "{held}");
    let reason = held["reason"].as_str().unwrap();
    assert!(reason.contains("command/left-behind"), "{held}");

    let _ = worker.wait_for_message("command/left-behind");
    let _ = run(&world, "push-login").refused();
    never_within(Duration::from_secs(1), "another message", || {
        [("push-login", 1), ("leave-it-behind", 1), ("read-first", 0)]
            .into_iter()
            .find(|(slug, count)| messages_with(&worker, slug) != *count)
    });
    a_changed_copy_is_held(&world, &worker);
    nothing_ran();

    // With `--yes`, the version that waits at the start of the command counts.
    let _ = send(&worker, "read-first", &[], &steps(&[&["push", "docs"]])).ok();
    let _ = run(&world, "read-first").ok();
    // A file that is gone holds the script, and the copy of the program does not
    // take its place.
    fs::write(&file, steps(&[&["push", "a copy"]])).unwrap();
    let new = ["script", "new", "push-a-copy", "push.yaml"];
    let _ = worker.run(&new).ok();
    fs::remove_file(&file).unwrap();
    let _ = run(&world, "push-a-copy").refused();
    assert_eq!(state(&world, "push-a-copy"), "held");
    let _ = worker.wait_for_message("push-a-copy");
    let _ = run(&world, "push-a-copy").refused();
    never_within(Duration::from_secs(1), "another message", || {
        let count = messages_with(&worker, "push-a-copy");
        (count != 1).then_some(count)
    });
    let pushes = world.command_starts("push");
    let words: Vec<&str> = pushes.iter().map(|push| push.argv()[1].as_str()).collect();
    assert_eq!(words, ["docs"]);
    assert!(world.command_starts("destroy").is_empty());
}

/// The file where the program keeps the text of a queued script.
fn copy_of(world: &World, id: &str, name: &str) -> PathBuf {
    world.path(&format!("~/.local/state/agents-army/scripts/{id}/{name}"))
}

/// A script from stdin has only the copy that the program keeps.
#[track_caller]
fn a_changed_copy_is_held(world: &World, worker: &Agent) {
    // A comment and a space at the end of a line are in the copy too.
    let text = steps(&[&["push", "crown-jewels"]]) + "# The end. \n\n";
    let id = id_of(&send(worker, "push-the-copy", &[], &text).ok());
    let copy = copy_of(world, &id, "steps.yaml");
    assert_eq!(fs::read_to_string(&copy).unwrap(), text);
    fs::write(&copy, text.replace("crown-jewels", "crown-of-tin")).unwrap();
    let _ = run(world, "push-the-copy").refused().says("push-the-copy");
    let held = record(world, "push-the-copy");
    assert_eq!(held["state"], "held", "{held}");
    let reason = held["reason"].as_str().unwrap();
    assert!(reason.contains("integrity/changed"), "{held}");
    let _ = worker.wait_for_message("push-the-copy");
}

// VERIFIES scripts:script-environment-is-stated
#[test]
#[ignore = "A script runs in the environment of the user: needs `agents-army script` and `agents-army run`"]
fn script_environment_is_stated() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    let (shop, worker) = shop(&world);
    shop.commit(".envrc", "export FROM_THE_FOLDER=1\n");
    shop.git(&["push", "--quiet"]);
    // The login shell starts for the script, so it reads this change.
    for file in ["~/.bash_profile", "~/.profile", "~/.zprofile"] {
        let text = world.read(file);
        world.write(file, &format!("{text}export FROM_THE_LOGIN='two words'\n"));
    }
    let push = |slug: &str| {
        let _ = send(&worker, slug, &[], &steps(&[&["push"]])).ok();
        let _ = world
            .command(&["run", slug, "--yes"])
            .dir(&shop.dir)
            .env("FROM_THE_CALLER", "1")
            .run()
            .ok();
        world.command_starts("push").pop().unwrap()
    };
    let of_the_desktop = |name: &str| Some(world.env()[name].clone());
    let has = |push: &CommandRun, name: &str| push.env(name).map(str::to_owned);

    let first = push("push-login");
    for name in [
        "SSH_AUTH_SOCK",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        assert_eq!(has(&first, name), of_the_desktop(name), "{name}");
    }
    assert_eq!(first.env("FROM_THE_LOGIN"), Some("two words"));
    assert_eq!(first.env("HOME"), Some(world.env()["HOME"].as_str()));
    for name in [
        "AGENTS_ARMY_SOCKET",
        "AGENTS_ARMY_SCRATCH",
        "FROM_THE_FOLDER",
        "FROM_THE_CALLER",
    ] {
        assert_eq!(first.env(name), None, "{name}");
    }

    world.configure("[run]\nvariables = [\"DBUS_SESSION_BUS_ADDRESS\"]\n");
    let second = push("push-cart");
    for name in ["SSH_AUTH_SOCK", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"] {
        assert_eq!(second.env(name), None, "{name}");
    }
    let name = "DBUS_SESSION_BUS_ADDRESS";
    assert_eq!(has(&second, name), of_the_desktop(name));
    no_ignored_signal_reaches_a_script();
}

/// The service gets ignored signals from its own start, and a script does not.
#[track_caller]
fn no_ignored_signal_reaches_a_script() {
    let world = World::without_service();
    world.service_ignores_signals();
    world.start_service();
    let seen = world.path("~/seen");
    let look = format!("cat /proc/self/status > '{}'\n", seen.display());
    world.install_shell_program("look", &look);
    let (shop, worker) = shop(&world);
    let _ = send(&worker, "look-around", &[], &steps(&[&["look"]])).ok();
    let words = ["run", "look-around", "--yes"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let status = world.read("~/seen");
    assert_eq!(ignored_signals(&status), 0, "{status}");
}

// VERIFIES scripts:only-the-user-starts-a-script
#[test]
#[ignore = "Only the user starts a script: needs `agents-army script` and `agents-army run`"]
fn only_the_user_starts_a_script() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    world.install_cage(&[]);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    world.configure("[agents]\ndefault = \"caged\"\n");
    let caged = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    caged.send_script("push-login", &["push"]);
    for agent in [&caged, &captain] {
        for words in [
            &["run", "--yes"][..],
            &["run", "push-login", "--yes"],
            &["run", "worker-shop/push-login", "--yes"],
            &["run"],
        ] {
            let _ = agent.run(words).refused().says("user");
            assert_eq!(state(&world, "push-login"), "waiting");
        }
    }
    assert_eq!(world.command_starts("push").len(), 0);
    let _ = run(&world, "push-login").ok();
    assert_eq!(world.command_starts("push").len(), 1);
}

/// The part of a list that belongs to one script, from its name to the next one
/// of these names.
#[track_caller]
fn part_of<'a>(text: &'a str, slug: &str, others: &[&str]) -> &'a str {
    let start = text.find(slug);
    let start = start.unwrap_or_else(|| panic!("no `{slug}` in {text}"));
    let rest = &text[start + slug.len()..];
    let end = others.iter().filter_map(|other| rest.find(other)).min();
    &rest[..end.unwrap_or(rest.len())]
}

/// A command that calls `sudo` can ask for a password, so the list says so.
#[track_caller]
fn a_script_with_sudo_can_ask(world: &World, worker: &Agent) {
    let slugs = ["stop-it", "start-it", "look-at-it"];
    let commands: [&[&str]; 3] = [
        &["sudo", "systemctl", "restart", "nginx"],
        &["env", "sudo", "systemctl", "restart", "nginx"],
        &["send", "a letter"],
    ];
    for (slug, command) in slugs.iter().zip(commands) {
        let _ = send(worker, slug, &[], &steps(&[command])).ok();
    }
    for (slug, asks) in slugs.iter().zip([true, true, false]) {
        let list = world.user(&["run", slug, "--list"]).ok();
        assert_eq!(list.stdout.contains("sudo?"), asks, "{list}");
        let _ = worker.run(&["script", "withdraw", slug]).ok();
    }
}

// VERIFIES scripts:script-is-shown-before-the-start
#[test]
#[ignore = "The user sees a script before its start: needs `agents-army script` and `agents-army run`"]
fn script_is_shown_before_the_start() {
    let world = World::without_service();
    let _packages = world.install_python_scripts();
    world.install_command_that_ends("send", 0);
    world.start_service();
    let (shop, worker) = shop(&world);
    let login = shop.worktree("login");
    let other = world.open("worker-login", "worker", &login);

    let rotate = format!(
        "{HEAD}  - secret: {{ save: token, text: \"A new token.\" }}\n  \
         - run: [send, --stdin]\n    input: token\n"
    );
    let _ = send(&other, "rotate-token", &[], &rotate).ok();
    let push = "# agents-army: allow command/left-behind the step waits for it";
    let text = steps(&[&["setsid", "--wait", "send", "the cart"]]);
    let text = text.replace("steps:\n", &format!("steps:\n  {push}\n"));
    // The finding goes to stderr, so the id stands alone.
    let sent = send(&worker, "push", &["--reason", "Push the cart."], &text).ok();
    let id = id_of(&sent);
    assert_eq!(record(&world, "push")["id"], id);
    let mut items = world.pending().into_iter();
    let item = items.find(|item| item["id"] == id.as_str()).unwrap();
    assert_eq!(item["title"], "push: Push the cart.");
    let needs = ["--needs", "push"];
    let _ = send(&worker, "deploy", &needs, &steps(&[&["send", "a site"]])).ok();
    let count = shop.dir.join("count.py");
    fs::write(
        &count,
        "# /// script\n# requires-python = \">=3.14\"\n# dependencies = []\n# ///\n\
         from agents_army import run, script\n\n\n@script(reason=\"Count the birds.\")\n\
         def main() -> None:\n    run([\"send\", \"heron\"])\n",
    )
    .unwrap();
    let id = id_of(&worker.run(&["script", "new", "count", "count.py"]).ok());
    let copy = fs::read(copy_of(&world, &id, "script.py")).unwrap();
    assert_eq!(copy, fs::read(&count).unwrap());

    let list = world.user(&["run", "--list"]).ok().stdout;
    // `push` is a word of its script too, so the names carry their soldiers.
    let names = [
        "worker-shop/push",
        "worker-shop/deploy",
        "worker-shop/count",
        "worker-login/rotate-token",
    ];
    let by_parts = |text: &str| {
        assert!(text.contains("worker-shop"), "{text}");
        assert!(text.contains("worker-login"), "{text}");
        let place = |slug: &str| text.find(slug).unwrap_or_else(|| panic!("{slug}: {text}"));
        assert!(place("deploy") > place("push"), "{text}");
        for part in [
            "Push the cart.",
            "command/left-behind",
            "the step waits for it",
            "Count the birds.",
        ] {
            assert!(text.contains(part), "no `{part}` in {text}");
        }
        for command in [
            &["setsid", "--wait", "send", "the cart"][..],
            &["send", "a site"],
            &["send", "heron"],
            &["send", "--stdin"],
        ] {
            assert!(on_one_line(text, command), "no {command:?} in {text}");
        }
        assert!(text.contains(&login.display().to_string()), "{text}");
        assert!(text.contains(&shop.dir.display().to_string()), "{text}");
    };
    by_parts(&list);
    if names.iter().all(|name| list.contains(name)) {
        let rotate = part_of(&list, names[3], &names).to_lowercase();
        assert!(rotate.contains("one secret") || rotate.contains("1 secret"));
        assert!(part_of(&list, names[1], &names).contains("push"));
        assert!(!part_of(&list, names[0], &names).contains("secret"));
    } else {
        let list = list.to_lowercase();
        assert!(list.contains("one secret") || list.contains("1 secret"));
    }

    a_script_with_sudo_can_ask(&world, &worker);

    // The question comes after the same content.
    let size = (200, 140);
    let terminal = world.in_terminal_with(&["agents-army", "run"], &shop.dir, size, &[]);
    terminal.shows("[y/N]");
    by_parts(&terminal.screen());
    terminal.keys("n\r");
    let _ = terminal.wait_for_the_end();
    assert_eq!(state(&world, "push"), "waiting");

    a_slug_names_one_script(&world, &worker, &other);
}

#[track_caller]
fn a_slug_names_one_script(world: &World, worker: &Agent, other: &Agent) {
    let text = |bird: &str| steps(&[&["send", bird]]);
    let _ = send(worker, "same", &[], &text("wren")).ok();
    let _ = send(other, "same", &[], &text("swan")).ok();
    for words in [
        &["script", "show", "same"][..],
        &["run", "same", "--yes"],
        &["run", "same", "--list"],
    ] {
        let _ = world
            .user(words)
            .refused()
            .says("worker-shop")
            .says("worker-login");
    }
    assert_eq!(world.command_starts("send").len(), 0);
    let _ = run(world, "worker-login/same").ok();
    let sent = world.command_starts("send").pop().unwrap();
    assert_eq!(sent.argv()[1..], ["swan"]);
    assert_eq!(state(world, "worker-login/same"), "ok");
    assert_eq!(state(world, "worker-shop/same"), "waiting");
    // The slug of a soldier is its own one.
    let own = worker.run(&["script", "show", "same", "--json"]).ok();
    assert_eq!(own.json()["soldier"], "worker-shop");

    let long = "a".repeat(65);
    for slug in ["Same", "the_same", "the same", "sämtlich", "a.b", "", &long] {
        let _ = send(worker, slug, &[], &text("wren")).ends_with(2);
    }
    for slug in ["7-birds", &long[1..]] {
        let _ = send(worker, slug, &[], &text("wren")).ok();
        assert_eq!(state(world, slug), "waiting");
    }
}

/// The list of the scripts holds one waiting script. The text of the list.
#[track_caller]
fn list_of_one(world: &World, slug: &str) -> String {
    world.user(&["run", slug, "--list"]).ok().says(slug).stdout
}

// VERIFIES scripts:changed-tools-show-first
#[test]
#[ignore = "Changes of the project tools show before the start: needs `agents-army script`, `agents-army run`, and the dashboard"]
fn changed_tools_show_first() {
    let world = World::new();
    world.install_command_that_ends("deploy", 0);
    let shop = world.project("shop");
    shop.commit("justfile", "deploy:\n    ship the-site\n");
    shop.commit("tools.mk", "all:\n");
    shop.git(&["push", "--quiet"]);
    let login = shop.worktree("login");
    let worker = world.open("worker-login", "worker", &login);
    world.configure(&watching(&["justfile"]));
    let _ = send(&worker, "same-tools", &[], &steps(&[&["deploy", "one"]])).ok();
    let list = list_of_one(&world, "same-tools");
    assert!(!list.contains("justfile"), "{list}");

    // A script with no change starts with one key.
    let item = item_of(&world, "worker-login");
    let inbox = dashboard(&world, &item);
    inbox.shows("same-tools").keys("r");
    wait_for_state(&world, "same-tools", "ok");
    inbox.close();

    shop.commit_in(&login, "justfile", "deploy:\n    ship the-crown-jewels\n");
    world.configure("");
    an_empty_list_checks_nothing(&world, &shop, &login, &worker);
    world.configure(&watching(&["justfile"]));
    fs::write(login.join("scripts.txt"), "not watched").unwrap();
    let _ = send(&worker, "new-tools", &[], &steps(&[&["deploy", "two"]])).ok();
    let list = list_of_one(&world, "new-tools");
    for part in ["justfile", "ship the-crown-jewels", "ship the-site"] {
        assert!(list.contains(part), "no `{part}` in {list}");
    }
    assert!(!list.contains("scripts.txt"), "{list}");
    let item = item_of(&world, "worker-login");
    let inbox = dashboard(&world, &item);
    inbox.shows("new-tools").shows("ship the-crown-jewels");
    // Enter at the confirmation means no.
    inbox.keys("r");
    inbox.keys("\r");
    never_within(Duration::from_secs(1), "start with no confirmation", || {
        (state(&world, "new-tools") != "waiting").then_some(())
    });
    inbox.keys("r");
    confirm(&inbox, "start of the script", || {
        state(&world, "new-tools") == "ok"
    });
    assert_eq!(world.command_starts("deploy").len(), 4);

    // A change that nobody committed counts too, and so does a file that git does
    // not know yet.
    world.configure(&watching(&["tools.mk", "new.mk"]));
    fs::write(login.join("tools.mk"), "all:\n\tship everything\n").unwrap();
    fs::write(login.join("new.mk"), "all:\n\tship a-new-thing\n").unwrap();
    let _ = send(&worker, "own-list", &[], &steps(&[&["deploy", "three"]])).ok();
    let list = list_of_one(&world, "own-list");
    assert!(list.contains("ship everything"), "{list}");
    assert!(list.contains("ship a-new-thing"), "{list}");
    assert!(!list.contains("ship the-crown-jewels"), "{list}");
    a_project_has_its_own_list(&world, &shop, &login, &worker);
    world.configure(&watching(&["tools.mk"]));

    a_long_change_is_cut(&world, &login, &worker);
    a_file_beside_git_shows(&world);
    a_repository_with_no_remote_has_a_default_branch(&world, &worker);
    a_folder_with_no_possible_check_says_so(&world, &shop, &worker);
}

/// The configuration that watches these files.
fn watching(files: &[&str]) -> String {
    format!("[run]\nwatch = {files:?}\n")
}

/// Nobody named a file to watch, so nothing shows and nothing asks.
#[track_caller]
fn an_empty_list_checks_nothing(world: &World, project: &Project, login: &Path, worker: &Agent) {
    let hook = project.dir.join(".git/hooks/pre-push");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho a-quiet-wren\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let outside = world.path("~/no-repository");
    fs::create_dir_all(&outside).unwrap();
    for (slug, dir) in [("no-list", login), ("no-list-outside", &outside)] {
        deploy_from(worker, slug, dir);
        let list = list_of_one(world, slug);
        for part in ["justfile", "crown-jewels", "pre-push", "a-quiet-wren"] {
            assert!(!list.contains(part), "`{part}` in {list}");
        }
        let _ = run(world, slug).ok();
        assert_eq!(state(world, slug), "ok");
    }
    fs::remove_file(&hook).unwrap();
}

/// The user sees a script in the terminal and starts it with one confirmation.
#[track_caller]
fn start_after_a_look(world: &World, slug: &str) {
    let terminal = world.in_terminal(&["agents-army", "run", slug]);
    terminal.shows("[y/N]").keys("y\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(state(world, slug), "ok");
}

/// A file that git does not keep shows when it is new or changed since the last
/// script that the user started there.
#[track_caller]
fn a_file_beside_git_shows(world: &World) {
    world.configure(&watching(&[".git/hooks/", ".envrc"]));
    let farm = world.project("farm");
    farm.commit(".gitignore", ".envrc\n");
    let worker = world.open("worker-farm", "worker", &farm.dir);
    let deploy = steps(&[&["deploy", "five"]]);
    // The configuration of the repository names a program, and the list does not.
    let monitor = world.path("~/tools/watch-the-farm").display().to_string();
    farm.git(&["config", "core.fsmonitor", &monitor]);
    let _ = send(&worker, "farm-one", &[], &deploy).ok();
    assert!(!list_of_one(world, "farm-one").contains("watch-the-farm"));
    start_after_a_look(world, "farm-one");
    let hook = farm.dir.join(".git/hooks/pre-push");
    let add_hook = |text: &str| {
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, format!("#!/bin/sh\necho {text}\n")).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let add_loader = || fs::write(farm.dir.join(".envrc"), "use a-flock\n").unwrap();
    let changes: [(&str, &dyn Fn()); 3] = [
        ("pre-push", &|| add_hook("a-first-wren")),
        ("pre-push", &|| add_hook("a-second-wren")),
        (".envrc", &add_loader),
    ];
    for (number, (name, change)) in changes.iter().enumerate() {
        let same = format!("farm-same-{number}");
        let _ = send(&worker, &same, &[], &deploy).ok();
        assert!(!list_of_one(world, &same).contains(name));
        change();
        assert!(list_of_one(world, &same).contains(name), "no `{name}`");
        let item = item_of(world, "worker-farm");
        let inbox = dashboard(world, &item);
        inbox.shows(name).keys("r");
        never_within(Duration::from_secs(1), "start with no confirmation", || {
            (state(world, &same) != "waiting").then_some(())
        });
        confirm(&inbox, "start of the script", || {
            state(world, &same) == "ok"
        });
        inbox.close();
    }

    // In a linked worktree, the hooks are the ones of its repository.
    let barn = farm.worktree("barn");
    deploy_from(&worker, "barn-one", &barn);
    start_after_a_look(world, "barn-one");
    deploy_from(&worker, "barn-two", &barn);
    let list = list_of_one(world, "barn-two");
    assert!(!list.contains("pre-push"), "{list}");
    add_hook("a-third-wren");
    let list = list_of_one(world, "barn-two");
    assert!(list.contains("pre-push"), "{list}");
    an_ignored_folder_needs_its_name(world);
}

/// A pattern reaches a file in an ignored folder only when it names the folder.
#[track_caller]
fn an_ignored_folder_needs_its_name(world: &World) {
    let mill = world.project("mill");
    mill.commit(".gitignore", "node_modules/\n");
    let folder = mill.dir.join("node_modules/grain/scripts");
    fs::create_dir_all(&folder).unwrap();
    let worker = world.open("worker-mill", "worker", &mill.dir);
    world.configure(&watching(&["scripts/", "node_modules/"]));
    let deploy = steps(&[&["deploy", "six"]]);
    let _ = send(&worker, "mill-one", &[], &deploy).ok();
    start_after_a_look(world, "mill-one");
    fs::write(folder.join("grind.sh"), "echo a-first-sack\n").unwrap();
    let _ = send(&worker, "mill-two", &[], &deploy).ok();
    for (pattern, counts) in [
        ("scripts/", false),
        ("node_modules/", true),
        ("node_modules/grain/scripts/", true),
    ] {
        world.configure(&watching(&[pattern]));
        let list = list_of_one(world, "mill-two");
        assert_eq!(list.contains("grind.sh"), counts, "{pattern}: {list}");
    }
}

/// The list of a project counts alone for that project.
#[track_caller]
fn a_project_has_its_own_list(world: &World, project: &Project, login: &Path, worker: &Agent) {
    let dir = project.dir.display();
    let own = format!("[projects.\"{dir}\".run]\nwatch = [\"tools.mk\"]\n");
    world.configure(&format!("{}{own}", watching(&["justfile"])));
    deploy_from(worker, "project-list", login);
    let list = list_of_one(world, "project-list");
    assert!(list.contains("ship everything"), "{list}");
    assert!(!list.contains("ship the-crown-jewels"), "{list}");
}

#[track_caller]
fn a_long_change_is_cut(world: &World, login: &Path, worker: &Agent) {
    // The lines hold no digit, so that each number belongs to the program.
    let row = |number: u32| -> String {
        let digits = number.to_string();
        let letters = digits.bytes().map(|digit| char::from(digit + 49));
        format!("row-{}\n", letters.collect::<String>())
    };
    let rows: Vec<String> = (0..300).map(row).collect();
    fs::write(login.join("tools.mk"), rows.concat()).unwrap();
    let _ = send(worker, "long-change", &[], &steps(&[&["deploy", "four"]])).ok();
    let list = list_of_one(world, "long-change");
    let shown = list.lines().filter(|line| line.contains("row-")).count();
    assert!((190..=200).contains(&shown), "{shown} lines in {list}");
    let mut numbers = list.split(|sign: char| !sign.is_ascii_digit());
    // The difference has a few more lines, such as the name of the file.
    let rest = 300 - shown..=310 - shown;
    let counts = numbers.any(|number| number.parse().is_ok_and(|n| rest.contains(&n)));
    assert!(counts, "no count of the rest in {list}");
}

/// Send a script with one `deploy` from another folder than the one of the soldier.
#[track_caller]
fn deploy_from(worker: &Agent, slug: &str, dir: &Path) {
    let file = dir.join("deploy.yaml");
    fs::write(&file, steps(&[&["deploy", slug]])).unwrap();
    let dir = dir.display().to_string();
    let new = ["agents-army", "script", "new", slug, "deploy.yaml"];
    let words = [&["env", "-C", &dir][..], &new].concat();
    let _ = worker.run_program(&words).ok();
}

#[track_caller]
fn a_repository_with_no_remote_has_a_default_branch(world: &World, worker: &Agent) {
    world.configure(&watching(&["justfile"]));
    let birds = world.project("birds");
    birds.git(&["remote", "remove", "origin"]);
    // Each branch is one change behind the next one.
    birds.commit("justfile", "fly:\n    of-master\n");
    birds.git(&["branch", "master"]);
    birds.commit("justfile", "fly:\n    of-main\n");
    let nest = birds.worktree("trunk");
    birds.commit_in(&nest, "justfile", "fly:\n    of-trunk\n");
    birds.git_in(&nest, &["switch", "--quiet", "-c", "own"]);
    birds.commit_in(&nest, "justfile", "fly:\n    of-its-own\n");
    let shows_the_change_from = |slug: &str, branch: &str| {
        deploy_from(worker, slug, &nest);
        let list = list_of_one(world, slug);
        assert!(list.contains("of-its-own"), "{list}");
        for one in ["of-master", "of-main", "of-trunk"] {
            assert_eq!(list.contains(one), one == branch, "`{one}` in {list}");
        }
    };
    birds.git(&["config", "init.defaultBranch", "trunk"]);
    shows_the_change_from("from-the-configuration", "of-trunk");
    birds.git(&["config", "init.defaultBranch", "no-such-branch"]);
    shows_the_change_from("from-the-first-name", "of-main");
    birds.git(&["switch", "--quiet", "--detach"]);
    birds.git(&["branch", "-D", "main"]);
    shows_the_change_from("from-the-second-name", "of-master");
}

#[track_caller]
fn a_folder_with_no_possible_check_says_so(world: &World, shop: &Project, worker: &Agent) {
    world.configure(&watching(&["justfile"]));
    let outside = world.path("~/outside");
    fs::create_dir_all(&outside).unwrap();
    let lonely = shop.dir.with_file_name("shop@lonely");
    let folder = lonely.display().to_string();
    shop.git(&[
        "worktree", "add", "--quiet", "--orphan", "-b", "lonely", &folder,
    ]);
    shop.commit_in(&lonely, "README.md", "Nothing in common.\n");
    let blog = world.project("blog");
    blog.git(&["branch", "-m", "main", "trunk"]);
    blog.git(&["remote", "remove", "origin"]);
    // The list of a script whose check was possible, to compare with.
    let list_from = |slug: &str, dir: &Path| {
        deploy_from(worker, slug, dir);
        let list = list_of_one(world, slug);
        let list = list.replace(&dir.display().to_string(), "<dir>");
        list.replace(slug, "<slug>").to_lowercase()
    };
    let possible = list_from("in-the-shop", &shop.dir);
    for (slug, dir) in [
        ("outside-of-git", &outside),
        ("nothing-in-common", &lonely),
        ("no-default-branch", &blog.dir),
    ] {
        let list = list_from(slug, dir);
        let says_so = list
            .lines()
            .any(|line| line.contains("check") && !possible.contains(line));
        assert!(says_so, "no word about it in {list}");
        let terminal = world.in_terminal(&["agents-army", "run", slug]);
        terminal.shows("[y/N]").keys("\r");
        assert_eq!(terminal.wait_for_the_end(), 1);
        assert_eq!(state(world, slug), "waiting");
        // A run with no question starts no such script.
        let _ = run(world, slug).refused().says(slug);
        assert_eq!(state(world, slug), "waiting");
    }
}

// VERIFIES scripts:each-script-runs-once
#[test]
#[ignore = "Each script runs once: needs `agents-army resume`, `agents-army script`, and `agents-army run`"]
fn each_script_runs_once() {
    let mut world = World::new();
    world.install_command("copy");
    world.install_command("push");
    let (_shop, worker) = shop(&world);
    let conversation = worker.conversation();

    // Two terminals start it together.
    worker.send_script("push", &["push"]);
    let first = world.command(&["run", "push", "--yes"]).start();
    let second = world.command(&["run", "push", "--yes"]).start();
    world.running_command("push").end(0);
    let (_, _) = (first.wait(), second.wait());
    assert_eq!(state(&world, "push"), "ok");
    assert_eq!(world.command_starts("push").len(), 1);

    // The service fails during the script.
    worker.send_script("copy-one", &["copy", "one"]);
    let view = world.command(&["run", "copy-one", "--yes"]).start();
    let copy = world.running_command("copy");
    world.service.crash();
    wait_for_state(&world, "copy-one", "interrupted");
    let _ = worker.wait_for_message("copy-one");
    let _ = view.wait().refused();
    copy.kill();
    assert_eq!(world.command_starts("copy").len(), 1);

    // The host loses its power.
    worker.send_script("copy-two", &["copy", "two"]);
    let view = world.command(&["run", "copy-two", "--yes"]).start();
    wait_for("second copy", || {
        (world.command_starts("copy").len() == 2).then_some(())
    });
    world.restart_the_host();
    drop(view);
    assert_eq!(state(&world, "copy-two"), "interrupted");
    let _ = world.user(&["resume", "worker-shop"]).ok();
    let back = world.agent("worker-shop");
    assert_eq!(back.conversation(), conversation);
    let message = back.wait_for_message("copy-two");
    assert!(message.contains("interrupted"), "{message}");
    let _ = run(&world, "copy-two").refused();
    assert_eq!(world.command_starts("copy").len(), 2);
    assert_eq!(state(&world, "copy-two"), "interrupted");
}

// VERIFIES scripts:each-script-runs-once
#[test]
#[ignore = "Each script runs once: needs `agents-army script` and `agents-army run`"]
fn what_a_failed_service_left_behind_ends_first() {
    let world = World::without_service();
    let run_it = || {
        let service = world.command(&["service", "run"]).start();
        wait_for("answer of the service", || {
            (world.user(&["list"]).code == 0).then_some(())
        });
        service
    };
    // No supervisor ends the processes of this service.
    let service = run_it();
    let (_shop, worker) = shop(&world);
    // The script and a command of the soldier both run on without a terminal. The
    // path of the file belongs to this test alone.
    let [left, own] = ["left", "own"].map(|name| {
        world.write(&format!("~/{name}"), "");
        world.path(&format!("~/{name}")).display().to_string()
    });
    let follow = |path: &str| format!("trap '' HUP\ntail -f {path}\n");
    world.install_shell_program("keep", &follow(&left));
    world.install_shell_program("follow", &follow(&own));
    let _own = worker.start_program(&["follow"]);
    worker.send_script("copy-it", &["keep"]);
    let view = world.command(&["run", "copy-it", "--yes"]).start();
    wait_for("both commands", || {
        (running_with(&left) == 1 && running_with(&own) == 1).then_some(())
    });
    service.kill();
    assert_eq!(running_with(&left), 1);

    let service = run_it();
    wait_for("end of the state `running`", || {
        (state(&world, "copy-it") != "running").then_some(())
    });
    let still = running_with(&left);
    let of_the_soldier = running_with(&own);
    for process in processes() {
        let last = process.argv.last();
        if last.is_some_and(|last| *last == left || *last == own) {
            signal(process.pid, Signal::KILL);
        }
    }
    assert_eq!((still, of_the_soldier), (0, 1));
    assert_eq!(state(&world, "copy-it"), "interrupted");
    let _ = worker.wait_for_message("copy-it");
    drop((view, service));
}

/// The processes whose command line ends with this word.
fn running_with(word: &str) -> usize {
    processes()
        .iter()
        .filter(|process| process.argv.last().is_some_and(|last| last == word))
        .count()
}

// VERIFIES scripts:stop-ends-only-one-script
#[test]
#[ignore = "A stop ends only the script that it names: needs `agents-army script`, `agents-army run`, and the dashboard"]
fn stop_ends_only_one_script() {
    let world = World::new();
    world.install_command("serve");
    world.install_shell_program(
        "stubborn",
        "trap 'echo asked >> \"$HOME/asked\"' TERM\ntrap '' INT HUP\nsleep 7001 &\n\
         echo it goes on\nwhile :; do sleep 1; done\n",
    );
    // The end of the terminal alone does not end what it leaves behind.
    world.install_shell_program(
        "leave",
        "trap '' HUP\nsleep 7002 > /dev/null 2>&1 &\necho done\n",
    );
    let (shop, worker) = shop(&world);
    let other = world.open("worker-other", "worker", &shop.dir);
    worker.send_script("stubborn", &["stubborn"]);
    other.send_script("serve", &["serve"]);
    let view = world.command(&["run", "--yes"]).start();
    let serve = world.running_command("serve");
    wait_for("child of the script", || {
        (running_with("7001") == 1).then_some(())
    });

    let inbox = dashboard(&world, &item_of(&world, "worker-shop"));
    inbox.shows("it goes on");
    // The dashboard opens with the focus in the list.
    inbox.keys("\r");
    inbox.keys("\x02x");
    let mut since = Instant::now();
    confirm(&inbox, "request to end", || {
        let asked = world.path("~/asked").exists();
        if !asked {
            since = Instant::now();
        }
        asked
    });
    // The force comes after two seconds, and not before.
    wait_up_to(Duration::from_secs(4), "end of the script", || {
        let script = processes()
            .iter()
            .any(|process| process.argv.iter().any(|word| word.ends_with("/stubborn")));
        (!script && running_with("7001") == 0).then_some(())
    });
    assert!(since.elapsed() >= Duration::from_millis(1500));
    wait_for_state(&world, "stubborn", "interrupted");
    let _ = world
        .user(&["script", "show", "stubborn", "--output", "1"])
        .ok()
        .says("it goes on");
    let _ = worker.wait_for_message("interrupted");
    assert!(serve.runs());
    assert_eq!(state(&world, "serve"), "running");
    serve.end(0);
    let _ = view.wait().refused();
    assert_eq!(state(&world, "serve"), "ok");

    // A script that ends by itself takes along what it left behind.
    worker.send_script("leave", &["leave"]);
    let _ = run(&world, "leave").ok();
    wait_for("end of what the script left behind", || {
        (running_with("7002") == 0).then_some(())
    });
}

/// At its limit, a script that ignores the request to end is gone by force.
#[track_caller]
fn the_limit_ends_a_stubborn_script(world: &World, worker: &Agent) {
    world.install_shell_program(
        "stubborn",
        "trap 'echo asked >> \"$HOME/asked\"' TERM\ntrap '' INT HUP\nsleep 7003 &\n\
         while :; do sleep 1; done\n",
    );
    let text = steps(&[&["stubborn"]]);
    let _ = send(worker, "stubborn", &["--timeout", "3s"], &text).ok();
    let view = world.command(&["run", "stubborn", "--yes"]).start();
    wait_for("request to end", || {
        world.path("~/asked").exists().then_some(())
    });
    let since = Instant::now();
    let _ = view.wait().refused();
    assert_eq!(running_with("7003"), 0);
    let time = since.elapsed();
    assert!(time >= Duration::from_millis(1500), "{time:?}");
    assert!(time < Duration::from_secs(5), "{time:?}");
    assert_eq!(state(world, "stubborn"), "failed");
}

// VERIFIES scripts:time-limit-ends-a-script
#[test]
#[ignore = "A time limit ends a script: needs `agents-army script` and `agents-army run`"]
fn time_limit_ends_a_script() {
    let world = World::new();
    world.install_command("wait");
    world.install_command_that_ends("tell", 0);
    let (_shop, worker) = shop(&world);
    let text = steps(&[&["wait"], &["tell"]]);
    let limit = |time: &str| text.replace("steps:", &format!("timeout: {time}\nsteps:"));
    // Each limit is a number that nothing else of the script has.
    let scripts = [
        ("in-the-file", &[][..], limit("7s"), "7"),
        ("as-an-option", &["--timeout", "8s"], text.clone(), "8"),
        ("both", &["--timeout", "9s"], limit("1h"), "9"),
    ];
    for (slug, options, text, _) in &scripts {
        let _ = send(&worker, slug, options, text).ok();
    }
    let _ = world.user(&["run", "--yes"]).refused();
    for (slug, _, _, number) in &scripts {
        let script = record(&world, slug);
        assert_eq!(script["state"], "failed", "{script}");
        let reason = script["reason"].as_str().unwrap();
        let mut numbers = reason.split(|sign: char| !sign.is_ascii_digit());
        assert!(numbers.any(|one| one == *number), "{script}");
        let message = worker.wait_for_message(slug);
        assert!(message.contains("failed"), "{message}");
    }
    let waits = world.command_starts("wait");
    assert_eq!(waits.len(), 3);
    assert!(waits.iter().all(|wait| !wait.runs()));
    assert_eq!(world.command_starts("tell").len(), 0);

    // The limit counts for all steps together. A limit for each step ends the
    // second one only after its whole time.
    let limit = Duration::from_secs(10);
    let twice = steps(&[&["wait"], &["wait"], &["tell"]]);
    let _ = send(&worker, "all-steps", &["--timeout", "10s"], &twice).ok();
    let view = world.command(&["run", "all-steps", "--yes"]).start();
    let first = wait_for("first step", || {
        world.command_starts("wait").into_iter().nth(3)
    });
    never_within(limit / 2, "end of the first step", || {
        (!first.runs()).then_some(())
    });
    let start = Instant::now();
    first.end(0);
    let _ = view.wait().refused();
    assert!(start.elapsed() < limit);
    assert_eq!(state(&world, "all-steps"), "failed");

    // The time that it waits for the user does not count.
    let asks = format!(
        "{HEAD}  - ask: {{ save: word, text: \"Which word?\" }}\n  - run: [tell, \"{{word}}\"]\n"
    );
    let _ = send(&worker, "asks", &["--timeout", "6s"], &asks).ok();
    let terminal = world.in_terminal(&["agents-army", "run", "asks", "--yes"]);
    wait_for_the_prompt(&world, &terminal, "Which word?");
    never_within(Duration::from_secs(7), "end of the script", || {
        terminal.end()
    });
    terminal.keys("heron\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(world.command_starts("tell").len(), 1);

    the_limit_ends_a_stubborn_script(&world, &worker);

    let zero = ["--timeout", "0s"];
    let _ = send(&worker, "zero", &zero, &text).ends_with(2);
}

// VERIFIES scripts:result-reaches-its-soldier-once
#[test]
#[ignore = "A result reaches its soldier once: needs `agents-army restart`, `agents-army resume`, `agents-army script`, and `agents-army run`"]
fn result_reaches_its_soldier_once() {
    let world = World::new();
    world.install_command("push");
    let (_shop, worker) = shop(&world);
    worker.send_script("push-login", &["push", "origin"]);
    let view = world.command(&["run", "push-login", "--yes"]).start();
    let push = world.running_command("push");
    push.print("the branch is new\n");
    push.print_error("rejected: no access\n");
    push.end(3);
    let message = worker.wait_for_message("push-login");
    for part in [
        "failed",
        "1",
        "3",
        "the branch is new",
        "rejected: no access",
    ] {
        assert!(message.contains(part), "no `{part}` in {message}");
    }
    assert!(on_one_line(&message, &["push", "origin"]), "{message}");
    let _ = view.wait().refused();

    // The record holds the start of a long output, and a command all of it.
    worker.send_script("push-long", &["push", "long"]);
    let view = world.command(&["run", "push-long", "--yes"]).start();
    let push = world.running_command("push");
    let line = format!("{}\n", "x".repeat(99));
    push.print(&line.repeat(1000));
    push.end(0);
    let _ = view.wait().ok();
    let message = worker.wait_for_message("push-long");
    assert!(message.contains("ok"), "{message}");
    let shown = worker
        .run(&["script", "show", "push-long", "--json"])
        .ok()
        .json();
    let start = shown["steps"][0]["stdout"].as_str().unwrap();
    assert!((65_000..=65_536).contains(&start.len()), "{}", start.len());
    let whole = worker
        .run(&["script", "show", "push-long", "--output", "1"])
        .ok();
    let count = whole.stdout.matches(line.trim_end()).count();
    assert_eq!(count, 1000);

    // The soldier is away at the end of the script.
    worker.send_script("push-cart", &["push", "cart"]);
    let view = world.command(&["run", "push-cart", "--yes"]).start();
    let push = world.running_command("push");
    worker.kill();
    world.wait_for_soldier("worker-shop", "state", "ended");
    push.end(0);
    let _ = view.wait().ok();
    let _ = world.user(&["resume", "worker-shop"]).ok();
    let back = world.agent("worker-shop");
    let message = back.wait_for_message("push-cart");
    assert!(message.contains("ok"), "{message}");

    world.wait_for_soldier("worker-shop", "state", "idle");
    let _ = world.user(&["restart", "worker-shop"]).ok();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let again = world.agent("worker-shop");
    again.start_turn("Go on.");
    again.end_turn();
    for slug in ["push-login", "push-long", "push-cart"] {
        assert_eq!(messages_with(&again, slug), 1, "messages about `{slug}`");
    }
}

/// The slug of a script in this state. It holds no word of a state, so that a
/// text about the state is no echo of the slug.
fn bird(state: &str, number: u32) -> String {
    let bird = match state {
        "waiting" => "heron",
        "queued" => "crow",
        "held" => "wren",
        "running" => "robin",
        "ok" => "finch",
        "failed" => "swan",
        "interrupted" => "stork",
        "blocked" => "gull",
        "withdrawn" => "dove",
        _ => panic!("no state `{state}`"),
    };
    format!("{bird}-{number}")
}

/// The start of the command `wait` with this word.
#[track_caller]
fn wait_with(world: &World, bird: &str) -> CommandRun {
    wait_for(&format!("start of `wait {bird}`"), || {
        let mut starts = world.command_starts("wait").into_iter();
        starts.find(|start| start.argv()[1] == bird)
    })
}

/// A script that ran while the service failed.
#[track_caller]
fn an_interrupted_one(world: &World, worker: &Agent, slug: &str) {
    worker.send_script(slug, &["wait", slug]);
    let view = world.command(&["run", slug, "--yes"]).start();
    let command = wait_with(world, slug);
    world.service.crash();
    let _ = view.wait();
    wait_for_state(world, slug, "interrupted");
    // The command can outlive the service.
    command.kill();
}

/// A script in each other state of the table.
#[track_caller]
fn one_of_each_state(world: &World, worker: &Agent, number: u32) {
    let name = |state: &str| bird(state, number);
    let good = steps(&[&["good"]]);
    let need = |slug: &str| ["--needs".to_owned(), slug.to_owned()];
    let send_with = |slug: &str, needs: &[String], text: &str| {
        let needs: Vec<&str> = needs.iter().map(String::as_str).collect();
        let _ = send(worker, slug, &needs, text).ok();
    };
    send_with(&name("ok"), &[], &good);
    let _ = run(world, &name("ok")).ok();
    let bad = name("failed");
    send_with(&bad, &[], &steps(&[&["bad"]]));
    send_with(&name("blocked"), &need(&bad), &good);
    let _ = run(world, &bad).refused();
    send_with(&name("withdrawn"), &[], &good);
    let _ = worker.run(&["script", "withdraw", &name("withdrawn")]).ok();
    let held = name("held");
    world.configure("[scripts.checks]\n\"command/left-behind\" = \"off\"\n");
    send_with(&held, &[], &steps(&[&["setsid", "good"]]));
    world.configure("");
    let _ = run(world, &held).refused();
    let running = name("running");
    send_with(&running, &[], &steps(&[&["wait", &running]]));
    let _ = world.command(&["run", &running, "--yes"]).start();
    let _ = wait_with(world, &running);
    let queued = name("queued");
    send_with(&queued, &need(&running), &good);
    let _ = world.command(&["run", &queued, "--yes"]).start();
    wait_for_state(world, &queued, "queued");
    send_with(&name("waiting"), &[], &good);
}

// VERIFIES scripts:withdrawn-script-is-skipped
#[test]
#[ignore = "A soldier replaces or withdraws only what did not start: needs `agents-army script` and `agents-army run`"]
fn withdrawn_script_is_skipped() {
    let world = World::new();
    world.install_command("wait");
    world.install_command_that_ends("good", 0);
    world.install_command_that_ends("bad", 1);
    world.install_command_that_ends("new", 0);
    let (_shop, worker) = shop(&world);
    let new = steps(&[&["new"]]);
    // The state, then whether `new`, `withdraw`, and `done` are possible.
    let table = [
        ("waiting", true, true, false),
        ("queued", true, true, false),
        ("held", true, true, false),
        ("running", false, false, false),
        ("ok", false, false, true),
        // A new version of the failed script takes the block away.
        ("blocked", true, false, true),
        ("failed", true, false, true),
        ("interrupted", true, false, true),
        ("withdrawn", true, false, true),
    ];
    // The first script of each state gets each `no` and then a new version, and
    // the second one is withdrawn or removed.
    for number in [1, 2] {
        an_interrupted_one(&world, &worker, &bird("interrupted", number));
    }
    for number in [1, 2] {
        one_of_each_state(&world, &worker, number);
    }
    for (name, sends, withdraws, removes) in table {
        let first = bird(name, 1);
        assert_eq!(state(&world, &first), name);
        for (possible, verb) in [(withdraws, "withdraw"), (removes, "done")] {
            if !possible {
                let output = worker.run(&["script", verb, &first]).refused();
                assert!(has_word(&output.text(), name), "{output}");
            }
        }
        let id = record(&world, &first)["id"].clone();
        let output = send(&worker, &first, &[], &new);
        if sends {
            let sent = id_of(&output.ok());
            assert_eq!(record(&world, &first)["id"], sent, "{first}");
            // A new version keeps the id.
            assert_eq!(id, sent, "{first}");
            assert_eq!(state(&world, &first), "waiting", "{first}");
        } else {
            let output = output.refused();
            assert!(has_word(&output.text(), name), "{output}");
            assert_eq!(state(&world, &first), name, "{first}");
        }
        let second = bird(name, 2);
        if withdraws {
            let _ = worker.run(&["script", "withdraw", &second]).ok();
            assert_eq!(state(&world, &second), "withdrawn", "{second}");
        }
        if removes {
            let _ = worker.run(&["script", "done", &second]).ok();
            let _ = world.user(&["script", "show", &second]).refused();
        }
    }
    // Only a new start runs a new version, and none runs a withdrawn script.
    assert_eq!(world.command_starts("new").len(), 0);
    let good = world.command_starts("good").len();
    for number in [1, 2] {
        let running = bird("running", number);
        wait_with(&world, &running).end(0);
        wait_for_state(&world, &running, "ok");
    }
    let _ = world.user(&["run", "--yes"]).ok();
    assert_eq!(world.command_starts("good").len(), good);
    assert_eq!(world.command_starts("new").len(), 7);

    a_new_version_keeps_the_scripts_that_need_it(&world, &worker);
}

// VERIFIES scripts:withdrawn-script-is-skipped
#[test]
#[ignore = "A soldier replaces or withdraws only what did not start: needs `agents-army script` and `agents-army run`"]
fn a_script_of_another_soldier_stays() {
    let world = World::new();
    world.install_command_that_ends("tell", 0);
    let (shop, worker) = shop(&world);
    let other = world.open("worker-login", "worker", &shop.dir);
    let _ = send(&worker, "paint", &[], &steps(&[&["tell"]])).ok();
    let stays = |verb: &str| {
        let before = record(&world, "paint");
        let words = ["script", verb, "worker-shop/paint"];
        let _ = other.run(&words).refused();
        assert_eq!(record(&world, "paint"), before);
    };
    stays("withdraw");
    let _ = run(&world, "paint").ok();
    stays("done");
    let _ = worker.run(&["script", "done", "paint"]).ok();
}

#[track_caller]
fn a_new_version_keeps_the_scripts_that_need_it(world: &World, worker: &Agent) {
    let good = world.command_starts("good").len();
    let _ = send(worker, "push", &[], &steps(&[&["wait", "first"]])).ok();
    let needs = ["--needs", "push"];
    let _ = send(worker, "deploy", &needs, &steps(&[&["good", "old"]])).ok();
    let _ = send(worker, "push", &[], &steps(&[&["wait", "again"]])).ok();
    let view = world.command(&["run", "deploy", "push", "--yes"]).start();
    let push = wait_with(world, "again");
    assert_eq!(state(world, "deploy"), "queued");

    let _ = send(worker, "deploy", &needs, &steps(&[&["good", "new"]])).ok();
    assert_eq!(state(world, "deploy"), "waiting");
    push.end(0);
    let _ = view.wait();
    assert_eq!(state(world, "push"), "ok");
    assert_eq!(world.command_starts("good").len(), good);
    let _ = run(world, "deploy").ok();
    let last = world.command_starts("good").pop().unwrap();
    assert_eq!(last.argv()[1..], ["new"]);
}

// VERIFIES scripts:done-keeps-a-needed-script
#[test]
#[ignore = "A clean-up keeps what another script needs: needs `agents-army script` and `agents-army run`"]
fn done_keeps_a_needed_script() {
    let world = World::new();
    world.install_command_that_ends("tell", 0);
    world.install_command_that_ends("fail", 1);
    let (shop, worker) = shop(&world);
    let other = world.open("worker-other", "worker", &shop.dir);
    let _ = send(&worker, "push", &[], &steps(&[&["tell", "push"]])).ok();
    let needs = ["--needs", "worker-shop/push"];
    let _ = send(&other, "deploy", &needs, &steps(&[&["tell", "deploy"]])).ok();
    let _ = run(&world, "push").ok();

    // Nothing is refused, because the clean-up only waits.
    let keeps = || {
        let done = worker.run(&["script", "done", "push"]);
        let _ = done.ok().says("deploy");
        assert_eq!(state(&world, "push"), "ok");
    };
    keeps();
    assert_eq!(state(&world, "deploy"), "waiting");

    // The one that failed still needs it, also with a new version.
    let _ = send(&other, "deploy", &needs, &steps(&[&["fail", "deploy"]])).ok();
    let _ = run(&world, "deploy").refused();
    assert_eq!(state(&world, "deploy"), "failed");
    keeps();
    let _ = send(&other, "deploy", &needs, &steps(&[&["tell", "deploy"]])).ok();
    keeps();
    let _ = run(&world, "deploy").ok();
    let _ = worker.run(&["script", "done", "push"]).ok();
    let _ = world.user(&["script", "show", "push"]).refused();
    assert_eq!(state(&world, "deploy"), "ok");

    // Each of these ends a need too.
    let removes = |slug: &str| {
        let done = ["script", "done", slug];
        let _ = worker.run(&done).ok().says("after");
        let _ = world.user(&["script", "show", slug]).ok();
        match slug {
            "one" => other.run(&["script", "withdraw", "after-one"]).ok(),
            "two" => send(&other, "after-two", &[], &steps(&[&["tell"]])).ok(),
            _ => {
                let _ = run(&world, "after-three").refused();
                assert_eq!(state(&world, "after-three"), "failed");
                let _ = worker.run(&done).ok().says("after");
                let _ = world.user(&["script", "show", slug]).ok();
                other.run(&["script", "done", "after-three"]).ok()
            }
        };
        let _ = worker.run(&done).ok();
        let _ = world.user(&["script", "show", slug]).refused();
    };
    for (slug, program) in [("one", "tell"), ("two", "tell"), ("three", "fail")] {
        let _ = send(&worker, slug, &[], &steps(&[&["tell", slug]])).ok();
        let need = format!("worker-shop/{slug}");
        let after = format!("after-{slug}");
        let _ = send(&other, &after, &["--needs", &need], &steps(&[&[program]])).ok();
        let _ = run(&world, slug).ok();
        removes(slug);
    }
}
