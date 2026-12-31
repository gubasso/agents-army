//! The rules of `docs/specs/SPEC-setup.md`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::support::{Notifications, Pty, Snapshot, WIDE, World, wait_up_to};

const CONFIG: &str = "~/.config/agents-army/config.toml";
const UNIT: &str = "~/.config/systemd/user/agents-army.service";
/// The end of a question in a plain terminal.
const QUESTION: &str = "[y/N]";
const START: &str = "Write these files and start the service? [y/N]";
const END: &str = "Remove the service now? [y/N]";
/// The verbs of `systemctl` that only read.
const READS: [&str; 9] = [
    "cat",
    "is-active",
    "is-enabled",
    "is-failed",
    "list-unit-files",
    "list-units",
    "show",
    "show-environment",
    "status",
];
/// The targets that start with the session of the user.
const TARGETS: [&str; 4] = [
    "basic.target",
    "default.target",
    "graphical-session-pre.target",
    "graphical-session.target",
];

/// A new host with all that the checks of the program look for.
#[track_caller]
fn new_host() -> (World, Notifications) {
    let world = World::before_setup();
    let notifications = world.notifications();
    let _ = world.install_python_scripts();
    (world, notifications)
}

/// Whether a text names a path, whole or with `~` for the home folder.
fn names(world: &World, text: &str, path: &Path) -> bool {
    let home = world.path("~");
    let short = path
        .strip_prefix(&home)
        .map(|rest| format!("~/{}", rest.display()));
    text.contains(&path.display().to_string()) || short.is_ok_and(|short| text.contains(&short))
}

/// Run the setup in a terminal, up to its question.
#[track_caller]
fn ask(world: &World, more: &[&str]) -> Pty {
    let words = [&["agents-army", "setup"][..], more].concat();
    let dir = world.path("~");
    let terminal = world.in_terminal_with(&words, &dir, WIDE, &[("NO_COLOR", "1")]);
    terminal.shows(QUESTION);
    terminal
}

/// The end of a setup that runs every check, and the real `uv` is one of them.
#[track_caller]
fn end_of_the_checks(terminal: &Pty) -> i32 {
    wait_up_to(Duration::from_secs(60), "end of the setup", || {
        terminal.end()
    })
}

/// The files that came into being in the home folder, without the state and the
/// data that the service writes while it runs.
#[track_caller]
fn new_files(world: &World, before: &Snapshot) -> Vec<PathBuf> {
    let own = [
        world.state_dir(),
        world.path("~/.local/share/agents-army"),
        world.path("~/.cache"),
    ];
    let after = world.snapshot("~").into_keys();
    after
        .filter(|path| path.is_file() && !before.contains_key(path))
        .filter(|path| !own.iter().any(|folder| path.starts_with(folder)))
        .collect()
}

#[track_caller]
fn assert_no_service(world: &World) {
    assert!(!world.path(UNIT).exists());
    assert!(!world.service.is_active());
    assert!(!world.service.is_enabled());
}

/// The three files that a setup with `--yes` writes on a new host, by their
/// paths and contents. The last one is the completion.
#[track_caller]
fn files_of_a_setup() -> [(String, String); 3] {
    let world = World::before_setup();
    let before = world.snapshot("~");
    let _ = world.user(&["setup", "--yes"]);
    let mut files = new_files(&world, &before);
    files.sort_by_key(|path| (*path != world.path(CONFIG), *path != world.path(UNIT)));
    let home = world.path("~");
    let host = home.parent().unwrap().to_str().unwrap();
    let files: Vec<(String, String)> = files
        .iter()
        .map(|path| {
            let rest = path.strip_prefix(&home).unwrap().display();
            let text = std::fs::read_to_string(path).unwrap();
            // The unit can hold a path of this host.
            let text = text.replace(host, "<host>");
            (format!("~/{rest}"), text)
        })
        .collect();
    let files: [(String, String); 3] = files.try_into().expect("three files");
    assert_eq!((&*files[0].0, &*files[1].0), (CONFIG, UNIT));
    files
}

// VERIFIES setup:setup-shows-before-it-writes
#[test]
#[ignore = "Nothing is written before it was shown: needs `agents-army setup` and `agents-army doctor` with no category"]
fn setup_shows_before_it_writes() {
    let world = World::before_setup();
    let before = world.snapshot("~");

    let terminal = ask(&world, &[]);
    terminal.shows(START);
    let shown = terminal.raw();
    assert_eq!(world.snapshot("~"), before);
    assert_no_service(&world);
    terminal.keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert_eq!(world.snapshot("~"), before);
    assert_no_service(&world);

    // Enter is a no, and without a terminal nobody can answer.
    let terminal = ask(&world, &[]);
    terminal.keys("\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    let _ = world.user(&["setup"]).refused();
    assert_eq!(world.snapshot("~"), before);
    assert_no_service(&world);

    let terminal = ask(&world, &[]);
    terminal.keys("y\r");
    let _ = end_of_the_checks(&terminal);
    assert_eq!(terminal.raw().matches(QUESTION).count(), 1);
    assert!(world.service.is_active());
    let files = new_files(&world, &before);
    assert_eq!(files.len(), 3, "{files:?}");
    for file in &files {
        assert!(names(&world, &shown, file), "no {file:?} in {shown}");
    }
    for file in [CONFIG, UNIT] {
        for line in world.read(file).lines() {
            assert!(shown.contains(line.trim()), "no `{line}` in {shown}");
        }
    }
    // It shows each command that changes something, and can read without a word.
    let mut calls = world.systemctl_calls();
    calls.retain(|call| {
        let verb = call.iter().find(|word| !word.starts_with('-'));
        verb.is_some_and(|verb| !READS.contains(&verb.as_str()))
    });
    assert!(!calls.is_empty());
    for call in calls {
        let command = shown.lines().find(|line| {
            let words: Vec<&str> = line.split([' ', '`', '\'', '"']).collect();
            words.contains(&"systemctl") && call.iter().all(|word| words.contains(&word.as_str()))
        });
        assert!(command.is_some(), "no {call:?} in {shown}");
    }
    // Of the completion, it shows the command that prints it, and no content.
    assert!(shown.contains("agents-army completion bash"), "{shown}");
    let own = [world.path(CONFIG), world.path(UNIT)];
    let completion = files.iter().find(|file| !own.contains(file)).unwrap();
    let completion = std::fs::read_to_string(completion).unwrap();
    let mut lines = completion.lines().filter(|line| line.len() > 20);
    assert!(lines.any(|line| !shown.contains(line)), "{shown}");
    // It writes no settings of an agent, and names the commands
    // that print what they need.
    let after = world.snapshot("~");
    assert!(before.iter().all(|(path, file)| after[path] == *file));
    for command in ["agents-army agent settings", "agents-army sandbox needs"] {
        assert!(terminal.raw().contains(command), "no {command}");
    }

    let world = World::before_setup();
    let before = world.snapshot("~");
    let output = world.user(&["setup", "--yes"]).never_says(QUESTION);
    assert!(world.service.is_active());
    for file in new_files(&world, &before) {
        assert!(names(&world, &output.stdout, &file), "{output}");
    }
    // The files stay when a check fails, and the exit code tells it.
    world.uninstall("claude");
    let doctor = world.user(&["doctor"]).failed();
    std::fs::remove_file(world.path(CONFIG)).unwrap();
    let output = world.user(&["setup", "--yes"]);
    assert_eq!(output.code, doctor.code, "{output}");
    assert!(world.path(CONFIG).is_file());
}

// VERIFIES setup:existing-file-stays
#[test]
#[ignore = "An existing file stays: needs `agents-army setup`"]
fn existing_file_stays() {
    let files = files_of_a_setup();
    for (number, (path, text)) in files.iter().enumerate() {
        let world = World::before_setup();
        let home = world.path("~");
        let text = text.replace("<host>", home.parent().unwrap().to_str().unwrap());
        // The own file misses a line of the setup and has another one.
        let is_there_once = |line: &&str| {
            let mut all = text.lines();
            line.len() > 5 && all.by_ref().filter(|one| one == line).count() == 1
        };
        // No contract demands a description, so a unit possibly misses no line.
        let missing = if path == UNIT {
            text.lines().find(|line| line.starts_with("Description="))
        } else {
            Some(text.lines().rfind(is_there_once).unwrap())
        };
        let own = if path == CONFIG {
            "[run]\njobs = 7\n".to_owned()
        } else {
            let mut lines = vec!["# heron"];
            lines.extend(text.lines().filter(|line| Some(*line) != missing));
            lines.join("\n") + "\n"
        };
        world.write(path, &own);
        let output = world.user(&["setup", "--yes"]);
        assert_eq!(world.read(path), own);
        assert!(names(&world, &output.stdout, &world.path(path)), "{output}");
        let line = own.lines().find(|line| !text.contains(line)).unwrap();
        let _ = output.says(line).says(missing.unwrap_or(line));
        assert!(world.service.is_active());
        assert!(world.service.is_enabled());
        for (other, _) in files.iter().enumerate().filter(|(one, _)| *one != number) {
            assert!(world.path(&files[other].0).is_file(), "{}", files[other].0);
        }
    }
}

/// The starter configuration holds `# <key> = <default>`, below comment lines
/// with its meaning.
#[track_caller]
fn has_the_key(starter: &str, option: &Value) {
    let start = format!("# {} =", option["key"].as_str().unwrap());
    let lines: Vec<&str> = starter.lines().collect();
    let place = lines.iter().position(|line| line.starts_with(&start));
    let place = place.unwrap_or_else(|| panic!("no `{start}` in {starter}"));
    let value = lines[place].strip_prefix(&start).unwrap().trim();
    let default = &option["default"];
    let fits = match default {
        Value::Null => value.is_empty(),
        // A default with no fixed value stands there as the text of the options.
        Value::String(text) if value == text => true,
        _ => {
            let table: toml::Table = toml::from_str(&format!("value = {value}")).unwrap();
            serde_json::to_value(&table["value"]).unwrap() == *default
        }
    };
    assert!(fits, "`{}` and not {default}", lines[place]);
    let above = place.checked_sub(1).map_or("", |above| lines[above]);
    let meaning = above.strip_prefix("# ").unwrap_or_default();
    let is_key = meaning.contains(" =") && !meaning.contains(". ");
    assert!(
        !meaning.trim().is_empty() && !is_key,
        "no meaning of {start}"
    );
}

// VERIFIES setup:setup-can-only-print
#[test]
#[ignore = "The setup can only print: needs `agents-army setup`"]
fn setup_can_only_print() {
    let world = World::before_setup();
    let before = world.snapshot("~");
    let output = world.user(&["setup", "--print"]).ok().never_says(QUESTION);
    assert_eq!(world.snapshot("~"), before);
    assert_no_service(&world);
    assert!(!world.runtime_dir().exists());

    // It is what the setup writes, each file with its path.
    let _ = world.user(&["setup", "--yes"]);
    let files = new_files(&world, &before);
    assert_eq!(files.len(), 3, "{files:?}");
    for file in &files {
        assert!(names(&world, &output.stdout, file), "{file:?} in {output}");
        let text = std::fs::read_to_string(file).unwrap();
        assert!(output.stdout.contains(text.trim()), "{file:?} in {output}");
    }

    // The unit starts the service with the session of the user.
    let unit = world.read(UNIT);
    for line in ["[Service]", "ExecStart="] {
        assert!(unit.lines().any(|one| one.starts_with(line)), "{unit}");
    }
    let mut wanted = unit
        .lines()
        .filter_map(|line| line.strip_prefix("WantedBy="))
        .flat_map(str::split_whitespace);
    assert!(wanted.any(|target| TARGETS.contains(&target)), "{unit}");
    let starter = world.read(CONFIG);
    let options = world.user(&["config", "options", "--json"]).ok().json();
    for option in options["options"].as_array().unwrap() {
        has_the_key(&starter, option);
    }
    let list = world.user(&["config", "list", "--json"]).ok().json();
    let mut values = list["settings"].as_array().unwrap().iter();
    assert!(values.all(|value| value["level"] == "default"), "{list}");
}

// VERIFIES setup:setup-ends-with-a-running-service
#[test]
#[ignore = "The setup ends with a check: needs the desktop notification, `agents-army setup`, and `agents-army doctor` with no category"]
fn setup_ends_with_a_running_service() {
    let (world, _notifications) = new_host();
    let terminal = ask(&world, &[]);
    terminal.keys("y\r");
    assert_eq!(end_of_the_checks(&terminal), 0, "{}", terminal.raw());
    assert!(world.service.is_active());
    assert!(world.service.is_enabled());

    let output = terminal.raw();
    let checks = world.user(&["doctor", "--json"]).ok().json();
    let checks = checks["checks"].as_array().unwrap();
    assert!(!checks.is_empty());
    let after = output.split_once(QUESTION).unwrap().1;
    for check in checks {
        let text = check["text"].as_str().unwrap();
        assert!(after.contains(text), "no `{text}` in {after}");
    }
    let last = after.lines().rfind(|line| !line.trim().is_empty()).unwrap();
    // A path or the name of the unit is no command.
    let mut words = last.split([' ', '`', '\'', '"', '\r', ':', ',']);
    assert!(
        words.any(|word| word.trim_end_matches('.') == "agents-army"),
        "{last}"
    );
    let _ = world.user(&["list"]).ok();
}

// VERIFIES setup:second-setup-changes-nothing
#[test]
#[ignore = "A second setup changes nothing: needs the desktop notification and `agents-army setup`"]
fn second_setup_changes_nothing() {
    let (world, _notifications) = new_host();
    let _ = world.user(&["setup", "--yes"]).ok();
    // The service writes its state and its log while it runs.
    let files = || {
        let mut files = world.snapshot("~");
        files.retain(|path, _| !path.starts_with(world.state_dir()));
        files
    };
    let before = files();
    let service = world.service.pid();

    for more in [&[][..], &["--yes"]] {
        let words = [&["agents-army", "setup"][..], more].concat();
        let terminal = world.in_terminal(&words);
        assert_eq!(end_of_the_checks(&terminal), 0, "{}", terminal.raw());
        terminal.shows("in place").hides(QUESTION);
        let _ = world.user(&words[1..]).ok().says("in place");
        assert_eq!(files(), before);
        assert_eq!(world.service.pid(), service);
    }
}

// VERIFIES setup:removal-keeps-the-work
#[test]
#[ignore = "A removal keeps the files of the user: needs `agents-army retire`, `agents-army resume`, `agents-army script`, `agents-army run`, and `agents-army setup`"]
fn removal_keeps_the_work() {
    let world = World::before_setup();
    world.install_command("tell");
    let _ = world.user(&["setup", "--yes"]);
    world.service.wait_until_ready();
    let shop = world.project("shop");
    let folder = "~/.config/agents-army";
    world.write(
        &format!("{folder}/rules/own.toml"),
        "[heron]\ntext = \"Look for the heron.\"\n",
    );
    for name in ["worker-login", "worker-cart"] {
        let _ = world.open(name, "worker", &shop.dir);
        let _ = world.user(&["retire", name, "--now"]).ok();
    }

    // Nothing runs, so there is no question.
    let files = files_of_a_setup();
    let completion = world.path(&files[2].0);
    let configuration = world.snapshot(folder);
    let output = world.user(&["setup", "--remove"]).ok();
    let line = output.stdout.lines().find(|line| {
        names(&world, line, &world.path(folder)) && names(&world, line, &world.state_dir())
    });
    assert!(line.is_some(), "{output}");
    assert_no_service(&world);
    assert!(!completion.exists());
    assert_eq!(world.snapshot(folder), configuration);
    assert!(world.state_dir().is_dir());
    let _ = world.user(&["setup", "--yes"]);
    world.service.wait_until_ready();
    for name in ["worker-login", "worker-cart"] {
        let _ = world.user(&["resume", name]).ok();
    }
    let _ = world.user(&["retire", "worker-cart", "--now"]).ok();

    // What runs is named first.
    let worker = world.agent("worker-login");
    worker.send_script("copy-disk", &["tell"]);
    let run = world.command(&["run", "copy-disk", "--yes"]).start();
    let command = world.running_command("tell");
    let stays = || {
        assert!(world.path(UNIT).exists() && completion.exists());
        assert!(world.service.is_active() && world.service.is_enabled());
        assert!(worker.runs() && command.runs());
    };
    let output = world.user(&["setup", "--remove"]).refused();
    let text = output.text();
    assert!(text.contains("copy-disk") && text.contains("worker-login"));
    assert!(!text.contains("worker-cart"), "{output}");
    stays();
    let terminal = ask(&world, &["--remove"]);
    terminal
        .shows(END)
        .shows("copy-disk")
        .shows("worker-login")
        .keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    stays();

    // The user changed the completion, so it stays.
    let own = std::fs::read_to_string(&completion).unwrap() + "# heron\n";
    std::fs::write(&completion, &own).unwrap();
    let terminal = ask(&world, &["--remove"]);
    terminal.keys("y\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_no_service(&world);
    assert_eq!(std::fs::read_to_string(&completion).unwrap(), own);
    assert_eq!(world.snapshot(folder), configuration);
    assert!(world.state_dir().is_dir());
    assert!(!command.runs());
    run.kill();

    // The agent runs on, and its commands work again after a new setup.
    assert!(worker.runs());
    let _ = world.user(&["setup", "--yes"]);
    world.service.wait_until_ready();
    let script = worker.run(&["script", "show", "copy-disk", "--json"]);
    assert_eq!(script.ok().json()["state"], "interrupted");
    assert!(worker.runs());
}
