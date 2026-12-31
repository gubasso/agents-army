//! The rules of `docs/specs/SPEC-setup.md`.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::program::as_one_line;
use crate::skills::{CANDIDATES, SKILLS};
use crate::support::{
    AgentProfile, CommandRun, Notifications, Pty, Snapshot, UserRun, WIDE, World, never_within,
    wait_for, wait_up_to,
};

const CONFIG: &str = "~/.config/agents-army/config.toml";
const UNIT: &str = "~/.config/systemd/user/agents-army.service";
/// The unit that watches the program file.
const WATCH: &str = "~/.config/systemd/user/agents-army-update.path";
/// The unit that restarts the service after a change.
const UPDATE: &str = "~/.config/systemd/user/agents-army-update.service";
const SCRIPT: &str = "~/.local/share/agents-army/uninstall.sh";
/// The record of the files that the program wrote.
pub const RECORD: &str = "~/.local/state/agents-army/created-files";
/// The folder of the skills of `claude`.
pub const LANDED: &str = "~/.claude/skills";
/// The place of a program that the user installed for themselves.
const OWN: &str = "~/.local/bin/agents-army";
/// The end of a question in a plain terminal.
const QUESTION: &str = "[y/N]";
const START: &str = "Write these files and start the service? [y/N]";
const END: &str = "Remove the service now? [y/N]";
const END_OF_ALL: &str = "Uninstall agents-army? [y/N]";
/// What the setup says of the skills before its question.
const ON_THE_SKILLS: &str = "The skills are guides for your agents. A later version replaces \
    each one that you did not change. If you do not want them, delete their folders after the \
    setup, and they stay away.";
/// What the setup says at its end of an agent that got no skill.
const FOR_ANOTHER_AGENT: &str = "For another agent, add it to agents.list, and run agents-army \
    skill land --agent <id>.";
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

/// Run a command in a terminal of the user, up to its question.
#[track_caller]
fn asks(world: &World, words: &[&str]) -> Pty {
    let dir = world.path("~");
    let terminal = world.in_terminal_with(words, &dir, WIDE, &[("NO_COLOR", "1")]);
    terminal.shows(QUESTION);
    terminal
}

/// Run the setup in a terminal, up to its question.
#[track_caller]
fn ask(world: &World) -> Pty {
    asks(world, &["agents-army", "setup"])
}

/// A setup that ran. Its checks possibly found something on this host.
#[track_caller]
fn set_up(world: &World) {
    let _ = world.user(&["setup", "--yes"]);
    world.service.wait_until_ready();
}

/// The file of a landed skill.
pub fn skill_file(skill: &str) -> String {
    format!("{LANDED}/{skill}/SKILL.md")
}

/// The user adds a line to a file. Gives the new text.
#[track_caller]
fn edit(world: &World, path: &str) -> String {
    let own = world.read(path) + "# heron\n";
    world.write(path, &own);
    own
}

/// The line of a text that names a path.
#[track_caller]
fn line_on<'a>(world: &World, text: &'a str, path: &str) -> &'a str {
    let line = text
        .lines()
        .find(|line| names(world, line, &world.path(path)));
    line.unwrap_or_else(|| panic!("no `{path}` in {text}"))
}

/// The end of a setup that runs every check, and the real `uv` is one of them.
#[track_caller]
fn end_of_the_checks(terminal: &Pty) -> i32 {
    wait_up_to(Duration::from_secs(60), "end of the setup", || {
        terminal.end()
    })
}

/// The home folder without the entry of the folder `~/.cache`, which a login shell
/// of a host can make. Each file in it still counts.
fn home_of(world: &World) -> Snapshot {
    let mut home = world.snapshot("~");
    let _ = home.remove(&world.path("~/.cache"));
    home
}

/// As [`home_of`], without the cache of `uv`. The checks at the end of a setup run
/// the real `uv`, so take this one only where they run.
fn home_after_the_checks(world: &World) -> Snapshot {
    let mut home = home_of(world);
    home.retain(|path, _| !path.starts_with(world.path("~/.cache/uv")));
    home
}

/// The files that a setup wrote in the home folder, without the state and the
/// data that the service writes while it runs. They are all of the contract, and
/// the completion, whose place depends on the shell.
#[track_caller]
fn new_files(world: &World, before: &Snapshot) -> Vec<PathBuf> {
    let own = [
        world.state_dir(),
        world.path("~/.local/share/agents-army"),
        world.path("~/.cache/uv"),
    ];
    let script = world.path(SCRIPT);
    let after = world.snapshot("~").into_keys();
    let files: BTreeSet<PathBuf> = after
        .filter(|path| path.is_file() && !before.contains_key(path))
        .filter(|path| *path == script || !own.iter().any(|folder| path.starts_with(folder)))
        .collect();
    let known = files_of_the_contract();
    for path in &known {
        assert!(
            files.contains(&world.path(path)),
            "no `{path}` in {files:?}"
        );
    }
    assert_eq!(files.len(), known.len() + 1, "{files:?}");
    files.into_iter().collect()
}

/// Each file of a setup whose path is fixed.
fn files_of_the_contract() -> Vec<String> {
    let mut files = [CONFIG, UNIT, WATCH, UPDATE, SCRIPT]
        .map(str::to_owned)
        .to_vec();
    files.extend(SKILLS.map(skill_file));
    files.push(format!("{LANDED}/{}/{CANDIDATES}", SKILLS[0]));
    files
}

/// The completion file among the files of a setup.
#[track_caller]
fn completion_of(world: &World, files: &[PathBuf]) -> PathBuf {
    let known: Vec<PathBuf> = files_of_the_contract()
        .iter()
        .map(|path| world.path(path))
        .collect();
    let mut files = files.iter().filter(|path| !known.contains(path));
    files.next().expect("no completion").clone()
}

#[track_caller]
fn assert_no_service(world: &World) {
    for unit in [UNIT, WATCH, UPDATE] {
        assert!(!world.path(unit).exists(), "{unit}");
    }
    assert_nothing_runs(world);
}

/// No service runs, and the next login starts none.
#[track_caller]
fn assert_nothing_runs(world: &World) {
    assert!(!world.service.is_active());
    assert!(!world.service.is_enabled());
    assert!(!world.service.watches_the_program());
}

/// The files that a setup with `--yes` writes on a new host, by their paths and
/// contents. The last one is the completion.
#[track_caller]
fn files_of_a_setup() -> Vec<(String, String)> {
    let world = World::before_setup();
    let before = world.snapshot("~");
    let _ = world.user(&["setup", "--yes"]);
    let files = new_files(&world, &before);
    let home = world.path("~");
    let completion = completion_of(&world, &files);
    let mut paths = files_of_the_contract();
    let rest = completion.strip_prefix(&home).unwrap().display();
    paths.push(format!("~/{rest}"));
    let host = home.parent().unwrap().to_str().unwrap();
    // A unit can hold a path of this host.
    let text_of = |path: &String| world.read(path).replace(host, "<host>");
    paths
        .iter()
        .map(|path| (path.clone(), text_of(path)))
        .collect()
}

// VERIFIES setup:setup-shows-before-it-writes
#[test]
#[ignore = "Nothing is written before it was shown: needs `agents-army setup` and `agents-army doctor` with no category"]
fn setup_shows_before_it_writes() {
    let world = World::before_setup();
    let before = home_of(&world);

    let terminal = ask(&world);
    terminal.shows(START);
    let shown = terminal.raw();
    assert_eq!(home_of(&world), before);
    assert_no_service(&world);
    terminal.keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert_eq!(home_of(&world), before);
    assert_no_service(&world);

    // Enter is a no, and without a terminal nobody can answer.
    let terminal = ask(&world);
    terminal.keys("\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    let _ = world.user(&["setup"]).refused();
    assert_eq!(home_of(&world), before);
    assert_no_service(&world);

    let terminal = ask(&world);
    terminal.keys("y\r");
    let _ = end_of_the_checks(&terminal);
    assert_eq!(terminal.raw().matches(QUESTION).count(), 1);
    assert!(world.service.is_active());
    let files = new_files(&world, &before);
    for file in &files {
        assert!(names(&world, &shown, file), "no {file:?} in {shown}");
    }
    for file in [CONFIG, UNIT, WATCH, UPDATE] {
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
    // It does the same for each skill and for the uninstall script.
    let hides_a_part = |text: &str| {
        let mut lines = text.lines().filter(|line| line.len() > 20);
        assert!(lines.any(|line| !shown.contains(line)), "{shown}");
    };
    hides_a_part(&fs::read_to_string(completion_of(&world, &files)).unwrap());
    for skill in SKILLS {
        let command = format!("agents-army skill show {skill}");
        assert!(shown.contains(&command), "no `{command}` in {shown}");
        hides_a_part(&world.read(&skill_file(skill)));
    }
    assert!(shown.contains("agents-army setup --print"), "{shown}");
    hides_a_part(&world.read(SCRIPT));
    assert!(as_one_line(&shown).contains(ON_THE_SKILLS), "{shown}");
    // It writes no settings of an agent, and names the commands
    // that print what they need.
    let after = home_of(&world);
    assert!(before.iter().all(|(path, file)| after[path] == *file));
    for command in ["agents-army agent settings", "agents-army sandbox needs"] {
        assert!(terminal.raw().contains(command), "no {command}");
    }

    let world = World::before_setup();
    let before = home_of(&world);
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
    // One file stands for each kind: the other skills are as this one.
    let is_one_of_many = |path: &str| path.starts_with(LANDED) && path != skill_file(SKILLS[1]);
    for (number, (path, text)) in files.iter().enumerate() {
        if is_one_of_many(path) {
            continue;
        }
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
    a_unit_with_a_wrong_program_is_named();
}

/// A unit of the user stays, also when its program is gone or is another one.
#[track_caller]
fn a_unit_with_a_wrong_program_is_named() {
    let world = World::before_setup();
    let right = world.path("~").with_file_name("bin").join("agents-army");
    world.install_shell_program("heron", "exec sleep 60\n");
    let other = right.with_file_name("heron");
    for (program, state) in [
        (world.path("~/gone/agents-army"), "gone"),
        (other, "another program"),
    ] {
        let unit = format!(
            "[Service]\nExecStart={} service run\nRestart=always\n\n\
             [Install]\nWantedBy=default.target\n",
            program.display()
        );
        world.write(UNIT, &unit);
        let output = world.user(&["setup", "--yes"]).failed();
        assert_eq!(world.read(UNIT), unit);
        let output = output.says("agents-army setup").never_says("in place");
        let text = as_one_line(&output_with_whole_paths(&world, &output.text()));
        let line = format!(
            "The unit {} starts {}, which is {state}. Correct it to {}, or delete the file and \
             run agents-army setup again.",
            world.path(UNIT).display(),
            program.display(),
            right.display()
        );
        assert!(text.contains(&line), "no `{line}` in {text}");
        world.service.stop();
    }
}

/// A text where each `~/` is the path of the home folder.
fn output_with_whole_paths(world: &World, text: &str) -> String {
    text.replace("~/", &format!("{}/", world.path("~").display()))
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
    let before = home_of(&world);
    let output = world.user(&["setup", "--print"]).ok().never_says(START);
    assert_eq!(home_of(&world), before);
    assert_no_service(&world);
    assert!(!world.runtime_dir().exists());

    // It is what the setup writes, each file with its path.
    set_up(&world);
    let files = new_files(&world, &before);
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
    // Each unit names the path at which a new login shell finds the program.
    let program = world.path("~").with_file_name("bin").join("agents-army");
    units_name(&world, &program);
    let starter = world.read(CONFIG);
    let options = world.user(&["config", "options", "--json"]).ok().json();
    for option in options["options"].as_array().unwrap() {
        has_the_key(&starter, option);
    }
    let list = world.user(&["config", "list", "--json"]).ok().json();
    let mut values = list["settings"].as_array().unwrap().iter();
    assert!(values.all(|value| value["level"] == "default"), "{list}");
}

/// The three units name this path, and the two of the update have the lines of
/// the contract.
#[track_caller]
fn units_name(world: &World, program: &Path) {
    let program = program.display();
    let has = |unit: &str, wanted: &[String]| {
        let text = world.read(unit);
        for line in wanted {
            let found = text.lines().any(|one| one.trim() == line);
            assert!(found, "no `{line}` in {text}");
        }
    };
    has(UNIT, &[format!("ExecStart={program} service run")]);
    let watch = [
        "[Unit]",
        "PartOf=agents-army.service",
        "StartLimitIntervalSec=0",
        "[Path]",
        &format!("PathChanged={program}"),
        "[Install]",
        "WantedBy=agents-army.service",
    ];
    has(WATCH, &watch.map(str::to_owned));
    let update = [
        "[Service]",
        "Type=oneshot",
        &format!("ExecStart={program} service restart"),
    ];
    has(UPDATE, &update.map(str::to_owned));
    // A restart of the service would end the command that restarts it.
    for key in ["PartOf=", "Requisite="] {
        let text = world.read(UPDATE);
        assert!(
            !text.lines().any(|line| line.trim().starts_with(key)),
            "{text}"
        );
    }
}

/// A program that a new login shell does not find at a path that stays.
#[track_caller]
fn a_program_outside_of_the_path_writes_nothing() {
    let mut world = World::before_setup();
    let program = world.put_the_program_at("~/Downloads/agents-army", false);
    let before = home_of(&world);
    let own = program.display();
    let print = format!("To see the files without this check, run: {own} setup --print");
    let refuses = |parts: &[&str]| {
        let setup = ["setup", "--yes"];
        let output = world.user(&setup).refused();
        let text = as_one_line(&output.stderr);
        for part in parts.iter().chain(&[print.as_str()]) {
            assert!(text.contains(part), "no `{part}` in {text}");
        }
        // It asks nothing first.
        let terminal = world.in_terminal(&[&*program.to_string_lossy(), "setup"]);
        assert_eq!(terminal.wait_for_the_end(), 1);
        assert!(!terminal.raw().contains(QUESTION), "{}", terminal.raw());
        assert_eq!(home_of(&world), before);
        assert_no_service(&world);
    };
    refuses(&[
        &format!(
            "The setup wrote nothing, because a new login shell finds no agents-army. \
             This program is {own}."
        ),
        "Put it into a folder of PATH, or add its folder to PATH in the files of your shell. \
         Then open a new terminal, and run: agents-army setup",
    ]);
    world.install_shell_program("agents-army", "exit 0\n");
    let other = world.path("~").with_file_name("bin").join("agents-army");
    refuses(&[
        &format!(
            "The setup wrote nothing, because a new login shell finds {}, and this program is \
             {own}.",
            other.display()
        ),
        "Remove the one that you do not want, or put the folder of the other first in PATH. \
         Then open a new terminal, and run: agents-army setup",
    ]);

    // It still prints the files, with the path of the running program.
    let output = world.user(&["setup", "--print"]).ok();
    let start = format!("ExecStart={own} service run");
    assert!(output.stdout.contains(&start), "no `{start}` in {output}");
    assert!(!output.stderr.trim().is_empty(), "no warning in {output}");
    assert_eq!(home_of(&world), before);
}

/// The skills go to each agent of the list that is on the host and knows skills.
#[track_caller]
fn each_agent_gets_the_skills() {
    let end_of = |world: &World| {
        let output = world.user(&["setup", "--yes"]);
        let text = as_one_line(&output.text());
        let last = output.stdout.lines().rfind(|line| !line.trim().is_empty());
        assert!(last.unwrap().contains("agents-army"), "{output}");
        text
    };
    let for_no_agent = "The skills are installed for no agent.";

    let world = World::before_setup();
    world.uninstall("claude");
    let text = end_of(&world);
    let line = format!("{for_no_agent} {FOR_ANOTHER_AGENT}");
    assert!(text.contains(&line), "no `{line}` in {text}");
    assert!(!world.path(LANDED).exists());
    drop(world);

    let world = World::before_setup();
    world.install_agent(&AgentProfile::new("robin"));
    world.install_agent(&AgentProfile::new("wren").without("skills"));
    let text = end_of(&world);
    assert!(!text.contains(FOR_ANOTHER_AGENT), "{text}");
    for skill in SKILLS {
        let robin = format!("~/.robin/skills/{skill}/SKILL.md");
        assert_eq!(world.read(&robin), world.read(&skill_file(skill)));
    }
}

// VERIFIES setup:setup-ends-with-a-running-service
#[test]
#[ignore = "The setup ends with a check: needs the desktop notification, `agents-army setup`, and `agents-army doctor` with no category"]
fn setup_ends_with_a_running_service() {
    let (world, _notifications) = new_host();
    let terminal = ask(&world);
    terminal.keys("y\r");
    assert_eq!(end_of_the_checks(&terminal), 0, "{}", terminal.raw());
    assert!(world.service.is_active());
    assert!(world.service.is_enabled());
    assert!(world.service.watches_the_program());

    let output = terminal.raw();
    let line = format!("The skills are installed for Claude Code only. {FOR_ANOTHER_AGENT}");
    assert!(
        as_one_line(&output).contains(&line),
        "no `{line}`: {output}"
    );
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
    drop(world);
    each_agent_gets_the_skills();
    a_program_outside_of_the_path_writes_nothing();
}

// VERIFIES setup:second-setup-changes-nothing
#[test]
#[ignore = "A second setup changes nothing: needs the desktop notification and `agents-army setup`"]
fn second_setup_changes_nothing() {
    let (world, _notifications) = new_host();
    let _ = world.user(&["setup", "--yes"]).ok();
    // The service writes its state and its log while it runs.
    let files = || {
        let mut files = home_after_the_checks(&world);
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

    // The user wants no skills, and no setup and no start brings one back.
    for skill in SKILLS {
        fs::remove_dir_all(world.path(&format!("{LANDED}/{skill}"))).unwrap();
    }
    let _ = world.user(&["setup", "--yes"]).ok().says("in place");
    let _ = world.user(&["service", "restart"]).ok();
    let _ = world.user(&["setup", "--yes"]).ok().says("in place");
    never_within(Duration::from_secs(1), "a skill", || {
        let files = world.snapshot_if_any(LANDED)?;
        files.into_keys().next()
    });
}

/// A script that runs, with its command and the terminal of the user.
#[track_caller]
fn running_script(world: &World, slug: &str, command: &str) -> (UserRun, CommandRun) {
    world.install_command(command);
    world.agent("worker-shop").send_script(slug, &[command]);
    let run = world.command(&["run", slug, "--yes"]).start();
    (run, world.running_command(command))
}

/// Another process of the service runs, and it answers.
#[track_caller]
fn wait_for_a_new_service(world: &World, old: Option<i32>) {
    wait_for("restart of the service", || {
        world.service.pid().filter(|pid| Some(*pid) != old)
    });
    world.service.wait_until_ready();
    let _ = world.user(&["list"]).ok();
}

const ONE_SECOND: Duration = Duration::from_secs(1);

// VERIFIES setup:update-restarts-the-service
#[test]
#[ignore = "An update restarts the service: needs `agents-army setup`, `agents-army service restart`, `agents-army script`, and `agents-army run`"]
fn update_restarts_the_service() {
    let mut world = World::before_setup();
    let program = world.put_the_program_at(OWN, true);
    set_up(&world);
    units_name(&world, &program);
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);

    // The running script ends first.
    let (run, copy) = running_script(&world, "copy-disk", "copy");
    let service = world.service.pid();
    world.install_a_new_version();
    never_within(ONE_SECOND, "a restart", || {
        (world.service.pid() != service || !copy.runs()).then_some(())
    });
    copy.end(0);
    wait_for_a_new_service(&world, service);
    run.kill();
    let script = world.user(&["script", "show", "copy-disk", "--json"]);
    assert_eq!(script.ok().json()["state"], "ok");
    assert!(worker.runs());

    // A program that does not start changes nothing.
    let (run, push) = running_script(&world, "push-form", "push");
    let service = world.service.pid();
    let updates = world.service.updates().len();
    world.replace_the_program(b"no program\n");
    wait_for("end of the update", || {
        (world.service.updates().len() > updates).then_some(())
    });
    never_within(ONE_SECOND, "a restart", || {
        (world.service.pid() != service || !push.runs()).then_some(())
    });
    push.end(0);
    run.kill();
    never_within(ONE_SECOND, "a restart", || {
        (world.service.pid() != service).then_some(())
    });
    world.install_a_new_version();
    wait_for_a_new_service(&world, service);

    // The user stopped the service, so an update starts none.
    let systemctl = |verb: &str| {
        let words = ["systemctl", "--user", verb, "agents-army"];
        assert_eq!(world.in_terminal(&words).wait_for_the_end(), 0);
    };
    systemctl("stop");
    world.install_a_new_version();
    never_within(ONE_SECOND, "a service", || world.service.pid());
    systemctl("start");
    wait_for_a_new_service(&world, None);

    // The program was gone, and systemd gave up on the service.
    let updates = world.service.updates().len();
    world.delete_the_program();
    wait_for("end of the update", || {
        (world.service.updates().len() > updates).then_some(())
    });
    world.service.crash();
    wait_for("end of the tries", || world.service.gave_up().then_some(()));
    world.install_a_new_version();
    wait_for_a_new_service(&world, None);
    assert!(worker.runs());
    drop(world);
    a_link_leads_to_the_program();
}

/// The program stands behind a link, such as one into a build folder.
#[track_caller]
fn a_link_leads_to_the_program() {
    let mut world = World::before_setup();
    let target = world.put_the_program_at("~/build/agents-army", false);
    let link = world.path("~").with_file_name("bin").join("agents-army");
    symlink(&target, &link).unwrap();
    set_up(&world);
    units_name(&world, &link);

    // A new file at the end of the same link is an update.
    let service = world.service.pid();
    world.install_a_new_version();
    wait_for_a_new_service(&world, service);

    // The link gets another target, as with a profile of Nix.
    let service = world.service.pid();
    world.link_to_another_version();
    never_within(ONE_SECOND, "a restart", || {
        (world.service.pid() != service).then_some(())
    });
    let _ = world.user(&["list"]).says("agents-army service restart");
    assert_eq!(world.service.pid(), service);
    let _ = world.user(&["service", "restart"]).ok();
    wait_for_a_new_service(&world, service);
}

/// Each skill of a setup is gone with its folder, except these.
#[track_caller]
fn only_these_skills_stay(world: &World, kept: &[&str]) {
    for skill in SKILLS {
        let folder = world.path(&format!("{LANDED}/{skill}"));
        assert_eq!(folder.exists(), kept.contains(&skill), "{skill}");
    }
}

/// The skill that the user edits.
const TASKS: &str = "agents-army-tasks";

// VERIFIES setup:removal-keeps-the-work
#[test]
#[ignore = "A removal keeps the files of the user: needs `agents-army uninstall`, `agents-army setup`, `agents-army retire`, `agents-army resume`, `agents-army script`, and `agents-army run`"]
fn removal_keeps_the_work() {
    let world = World::before_setup();
    let before = world.snapshot("~");
    set_up(&world);
    let completion = completion_of(&world, &new_files(&world, &before));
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

    // It asks, also when nothing runs. A no and an end of the input keep all.
    let configuration = world.snapshot(folder);
    let remove = ["agents-army", "uninstall"];
    let own = edit(&world, &skill_file(TASKS));
    let all = || {
        let mut files = world.snapshot("~");
        files.retain(|path, _| !path.starts_with(world.state_dir()));
        (files, world.read(RECORD), world.service.pid())
    };
    let known = all();
    let terminal = asks(&world, &remove);
    terminal.shows(END).keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    let _ = world.user(&["uninstall"]).refused();
    assert_eq!(all(), known);

    let terminal = asks(&world, &remove);
    let plan = terminal.raw();
    for path in [UNIT, WATCH, UPDATE] {
        let _ = line_on(&world, &plan, path);
    }
    terminal.keys("y\r");
    assert_eq!(terminal.wait_for_the_end(), 0, "{}", terminal.raw());
    assert_no_service(&world);
    assert!(!completion.exists());
    only_these_skills_stay(&world, &[TASKS]);
    assert_eq!(world.read(&skill_file(TASKS)), own);
    assert_eq!(world.snapshot(folder), configuration);
    let output = terminal.raw();
    let after = output.split_once(QUESTION).unwrap().1;
    let _ = line_on(&world, after, &skill_file(TASKS));
    let both = after.lines().any(|line| {
        names(&world, line, &world.path(folder)) && names(&world, line, &world.state_dir())
    });
    assert!(both, "no line with both folders in {after}");
    // The program, the script, and the record stay. The last lines name the
    // program and the command that runs the script.
    let program = world.path("~").with_file_name("bin").join("agents-army");
    assert!(program.exists() && world.path(SCRIPT).exists());
    assert!(names(&world, after, &program), "{after}");
    let command = after
        .lines()
        .any(|line| line.contains("bash ") && line.contains("agents-army/uninstall.sh"));
    assert!(command, "no command of the script in {after}");
    let record = world.read(RECORD);
    assert!(record.contains(TASKS), "{record}");
    assert!(!record.contains(SKILLS[0]), "{record}");

    // Nothing is left to remove, and a new setup installs all again.
    let _ = world.user(&["uninstall", "--yes"]).ok();
    set_up(&world);
    only_these_skills_stay(&world, &SKILLS);
    assert_eq!(world.read(&skill_file(TASKS)), own);
    for name in ["worker-login", "worker-cart"] {
        let _ = world.user(&["resume", name]).ok();
    }
    let _ = world.user(&["retire", "worker-cart", "--now"]).ok();
    what_runs_is_named_first(&world, &completion);
    drop(world);

    an_edited_unit_stays();
    a_unit_that_does_not_stop_keeps_each_file();
    a_removal_needs_the_record();
}

/// The removal names each soldier and each script that runs. The agents go on.
#[track_caller]
fn what_runs_is_named_first(world: &World, completion: &Path) {
    world.install_command("tell");
    let worker = world.agent("worker-login");
    worker.send_script("copy-disk", &["tell"]);
    let run = world.command(&["run", "copy-disk", "--yes"]).start();
    let command = world.running_command("tell");
    let terminal = asks(world, &["agents-army", "uninstall"]);
    terminal
        .shows(END)
        .shows("copy-disk")
        .shows("worker-login")
        .hides("worker-cart")
        .keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert!(world.path(UNIT).exists() && completion.exists());
    assert!(world.service.is_active() && world.service.is_enabled());
    assert!(worker.runs() && command.runs());

    // The user changed the completion, so it stays.
    let own = fs::read_to_string(completion).unwrap() + "# heron\n";
    fs::write(completion, &own).unwrap();
    // A mistake in the configuration stops no removal.
    world.write(CONFIG, "[run]\njobs = \"heron\"\n");
    let output = world.user(&["uninstall", "--yes"]).ok().never_says(END);
    assert!(names(world, &output.stdout, completion), "{output}");
    assert_no_service(world);
    assert_eq!(fs::read_to_string(completion).unwrap(), own);
    assert!(!command.runs());
    run.kill();

    // The agent runs on, and its commands work again after a new setup.
    assert!(worker.runs());
    fs::remove_file(world.path(CONFIG)).unwrap();
    set_up(world);
    let script = worker.run(&["script", "show", "copy-disk", "--json"]);
    assert_eq!(script.ok().json()["state"], "interrupted");
    assert!(worker.runs());

    // In a running script, the removal would end itself.
    worker.send_script("remove-all", &["agents-army", "uninstall", "--yes"]);
    let service = world.service.pid();
    let _ = world.user(&["run", "remove-all", "--yes"]).failed();
    let script = worker.run(&["script", "show", "remove-all", "--json"]);
    let script = script.ok().json();
    let error = script["steps"][0]["stderr"].as_str().unwrap();
    assert!(error.contains("terminal"), "{script}");
    assert_eq!(world.service.pid(), service);
    assert!(world.path(UNIT).exists());
    only_these_skills_stay(world, &SKILLS);
}

/// The user edited the unit, so it stays, and nothing runs by it.
#[track_caller]
fn an_edited_unit_stays() {
    let world = World::before_setup();
    set_up(&world);
    let own = edit(&world, UNIT);
    let output = world.user(&["uninstall", "--yes"]).ok();
    assert_nothing_runs(&world);
    assert_eq!(world.read(UNIT), own);
    assert!(names(&world, &output.stdout, &world.path(UNIT)), "{output}");
    assert!(!world.path(WATCH).exists() && !world.path(UPDATE).exists());
    only_these_skills_stay(&world, &[]);
}

const DOES_NOT_STOP: &str = "Job for agents-army.service canceled.";

#[track_caller]
fn a_unit_that_does_not_stop_keeps_each_file() {
    let world = World::before_setup();
    set_up(&world);
    let files = || {
        let mut files = world.snapshot("~");
        files.retain(|path, _| !path.starts_with(world.state_dir()));
        (files, world.read(RECORD))
    };
    let known = files();
    world
        .service
        .does_not_stop("agents-army.service", DOES_NOT_STOP);
    let terminal = asks(&world, &["agents-army", "uninstall"]);
    terminal.keys("y\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    let output = terminal.raw();
    assert!(names(&world, &output, &world.path(UNIT)), "{output}");
    let text = as_one_line(&output);
    for part in [
        DOES_NOT_STOP,
        "Stop the unit, and run this again. Where systemd does not run, delete the file of the \
         unit, and run this again.",
    ] {
        assert!(text.contains(part), "no `{part}` in {text}");
    }
    assert_eq!(files(), known);
}

/// With no sound record, the removal cannot tell which file is its own.
#[track_caller]
fn a_removal_needs_the_record() {
    for damaged in [Some("heron\n"), None] {
        let world = World::before_setup();
        set_up(&world);
        let record = world.path(RECORD);
        match damaged {
            Some(text) => fs::write(&record, text).unwrap(),
            None => fs::remove_file(&record).unwrap(),
        }
        let output = world.user(&["uninstall", "--yes"]).refused();
        assert!(!world.service.is_active(), "{output}");
        for path in [UNIT, WATCH, UPDATE, SCRIPT] {
            assert!(world.path(path).exists(), "{path}");
        }
        only_these_skills_stay(&world, &SKILLS);
    }
}

/// Run the uninstall script in a terminal, up to its question.
#[track_caller]
fn run_the_script(world: &World) -> Pty {
    let script = world.path(SCRIPT).display().to_string();
    let terminal = asks(world, &["bash", &script]);
    terminal.shows(END_OF_ALL);
    terminal
}

/// Answer yes, and wait for the end of the script. Gives its output after the
/// question.
#[track_caller]
fn say_yes(terminal: &Pty, code: i32) -> String {
    terminal.keys("y\r");
    assert_eq!(terminal.wait_for_the_end(), code, "{}", terminal.raw());
    let output = terminal.raw();
    output.split_once(QUESTION).unwrap().1.to_owned()
}

/// The service, the script, and the record are gone. The configuration and the
/// state are there, and the output names them.
#[track_caller]
fn assert_all_removed(world: &World, output: &str) {
    assert_no_service(world);
    assert!(!world.path(SCRIPT).exists() && !world.path(RECORD).exists());
    for folder in [
        world.path("~/.config/agents-army"),
        world.state_dir(),
        world.path("~/.local/share/agents-army"),
    ] {
        assert!(names(world, output, &folder), "no {folder:?} in {output}");
    }
    assert!(world.path(CONFIG).is_file() && world.state_dir().is_dir());
}

// VERIFIES setup:removal-works-without-the-program
#[test]
#[ignore = "A script removes everything: needs `agents-army setup` and `agents-army uninstall`"]
fn removal_works_without_the_program() {
    a_program_that_is_gone();
    a_program_that_the_user_copied();
    a_program_of_cargo();
    a_program_of_the_shell_installer();
    for way in [Nix::Profile, Nix::Environment, Nix::HomeManager, Nix::Host] {
        a_program_of_nix(way);
    }
    a_unit_that_does_not_stop_in_the_script();
    a_unit_that_the_user_edited();
    a_host_with_no_systemctl();
    a_script_needs_the_record();
}

#[track_caller]
fn a_program_that_is_gone() {
    let mut world = World::before_setup();
    let program = world.put_the_program_at(OWN, true);
    let before = world.snapshot("~");
    set_up(&world);
    let completion = completion_of(&world, &new_files(&world, &before));
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let own = edit(&world, &skill_file(TASKS));
    // The folder of one skill is a link to a folder of the user.
    let rules = world.path(&format!("{LANDED}/{}", SKILLS[5]));
    let kept = world.path("~/guides");
    fs::rename(&rules, &kept).unwrap();
    symlink(&kept, &rules).unwrap();
    let guide = fs::read_to_string(kept.join("SKILL.md")).unwrap();
    world.delete_the_program();
    let configuration = world.snapshot("~/.config/agents-army");

    // A no and an end of the input change nothing.
    let files = || {
        let mut files = world.snapshot("~");
        files.retain(|path, _| !path.starts_with(world.state_dir()));
        (files, world.read(RECORD))
    };
    let known = files();
    let terminal = run_the_script(&world);
    terminal.keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    let script = world.path(SCRIPT).display().to_string();
    let words = ["bash", "-c", "exec bash \"$0\" < /dev/null", &script];
    assert_eq!(world.in_terminal(&words).wait_for_the_end(), 1);
    assert_eq!(files(), known);
    assert!(world.service.is_active());

    // It shows each file first, and says which one it keeps.
    let terminal = run_the_script(&world);
    let plan = terminal.raw();
    for path in [UNIT, WATCH, UPDATE, SCRIPT, &skill_file(SKILLS[0])] {
        let _ = line_on(&world, &plan, path);
    }
    assert!(names(&world, &plan, &completion), "{plan}");
    let line = line_on(&world, &plan, &skill_file(TASKS));
    assert!(line.contains("keep"), "{line}");
    let mut lines = plan.lines();
    let ends = |line: &str| line.contains("script") && line.contains("end");
    assert!(lines.any(ends), "no word on the running scripts in {plan}");
    let output = say_yes(&terminal, 0);
    assert_all_removed(&world, &output);
    assert!(!completion.exists() && !program.exists());
    only_these_skills_stay(&world, &[TASKS, SKILLS[5]]);
    assert_eq!(world.read(&skill_file(TASKS)), own);
    let _ = line_on(&world, &output, &skill_file(TASKS));
    assert_eq!(fs::read_to_string(kept.join("SKILL.md")).unwrap(), guide);
    assert!(rules.is_symlink());
    assert_eq!(world.snapshot("~/.config/agents-army"), configuration);
    assert!(worker.runs());
}

#[track_caller]
fn a_program_that_the_user_copied() {
    let mut world = World::before_setup();
    let program = world.put_the_program_at(OWN, true);
    set_up(&world);
    let own = edit(&world, &skill_file(TASKS));
    let terminal = run_the_script(&world);
    // The command of the program comes first, and it decides about this file.
    let plan = terminal.raw();
    let line = line_on(&world, &plan, &skill_file(TASKS));
    assert!(line.contains("open"), "{line}");
    let output = say_yes(&terminal, 0);
    assert_all_removed(&world, &output);
    assert!(program.exists());
    assert!(names(&world, &output, &program), "{output}");
    only_these_skills_stay(&world, &[TASKS]);
    assert_eq!(world.read(&skill_file(TASKS)), own);
}

/// `cargo install` keeps two lists of what it installed.
#[track_caller]
fn a_program_of_cargo() {
    let mut world = World::before_setup();
    let program = world.put_the_program_at("~/.cargo/bin/agents-army", true);
    let package = "agents-army 1.0.0 (registry+https://github.com/rust-lang/crates.io-index)";
    world.write(
        "~/.cargo/.crates.toml",
        &format!("[v1]\n\"{package}\" = [\"agents-army\"]\n"),
    );
    let entry = serde_json::json!({
        "version_req": null, "bins": ["agents-army"], "features": [], "all_features": false,
        "no_default_features": false, "profile": "release",
        "target": "x86_64-unknown-linux-gnu", "rustc": "rustc 1.90.0\n",
    });
    let list = serde_json::json!({ "installs": { package: entry } });
    world.write("~/.cargo/.crates2.json", &list.to_string());
    let calls = world.path("~/calls");
    let fails = world.path("~/fails");
    world.install_shell_program(
        "cargo",
        &format!(
            "case \"$*\" in\n*--list*) printf '%s\\n' 'agents-army v1.0.0:' '    agents-army' ;;\n\
             uninstall*)\n  printf '%s\\n' \"$*\" >> '{}'\n  [ ! -e '{}' ] || exit 101\n  rm '{}' ;;\n\
             *) exit 1 ;;\nesac\n",
            calls.display(),
            fails.display(),
            program.display()
        ),
    );
    set_up(&world);

    // The command of cargo fails, so the script can run again.
    fs::write(&fails, "").unwrap();
    let output = say_yes(&run_the_script(&world), 1);
    assert!(output.contains("cargo uninstall"), "{output}");
    assert!(program.exists());
    assert!(world.path(SCRIPT).exists() && world.path(RECORD).exists());
    assert_no_service(&world);
    fs::remove_file(&fails).unwrap();
    let output = say_yes(&run_the_script(&world), 0);
    assert_all_removed(&world, &output);
    only_these_skills_stay(&world, &[]);
    assert!(!program.exists());
    let folder = world.path("~/.cargo").display().to_string();
    for call in world.read("~/calls").lines() {
        let words: Vec<&str> = call.split([' ', '=']).collect();
        assert!(words.contains(&"agents-army"), "{call}");
        assert!(words.contains(&folder.as_str()), "{call}");
    }
}

/// The receipt of the shell installer names the folder and the programs.
#[track_caller]
fn a_program_of_the_shell_installer() {
    for (programs, goes) in [
        (&["agents-army"][..], true),
        (&["agents-army", "heron"], false),
    ] {
        let mut world = World::before_setup();
        let program = world.put_the_program_at(OWN, true);
        let receipt = "~/.config/agents-army/agents-army-receipt.json";
        let text = serde_json::json!({
            "binaries": programs, "binary_aliases": {}, "cdylibs": [], "cstaticlibs": [],
            "install_layout": "flat",
            "install_prefix": program.parent().unwrap().display().to_string(),
            "modify_path": true,
            "provider": { "source": "cargo-dist", "version": "0.30.0" },
            "source": { "app_name": "agents-army", "name": "agents-army",
                        "owner": "me", "release_type": "github" },
            "version": "1.0.0",
        });
        world.write(receipt, &text.to_string());
        set_up(&world);
        // The program itself never touches the receipt.
        let _ = world.user(&["uninstall", "--yes"]).ok();
        assert_eq!(world.read(receipt), text.to_string());
        let output = say_yes(&run_the_script(&world), 0);
        assert_all_removed(&world, &output);
        assert_eq!(program.exists(), !goes, "{programs:?}");
        assert_eq!(world.path(receipt).exists(), !goes, "{programs:?}");
        assert!(goes || names(&world, &output, &program), "{output}");
    }
}

#[track_caller]
fn a_unit_that_does_not_stop_in_the_script() {
    let mut world = World::before_setup();
    let program = world.put_the_program_at(OWN, true);
    set_up(&world);
    let record = world.read(RECORD);
    world
        .service
        .does_not_stop("agents-army.service", DOES_NOT_STOP);
    let output = say_yes(&run_the_script(&world), 1);
    assert!(output.contains("agents-army.service"), "{output}");
    assert!(names(&world, &output, &world.path(UNIT)), "{output}");
    for path in [UNIT, WATCH, UPDATE, SCRIPT] {
        assert!(world.path(path).exists(), "{path}");
    }
    only_these_skills_stay(&world, &SKILLS);
    assert_eq!(world.read(RECORD), record);
    assert!(program.exists());
}

/// What put the program there, on a host with Nix.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Nix {
    /// `nix profile`, with its list in `manifest.json`.
    Profile,
    /// `nix-env`, with its list in `manifest.nix`.
    Environment,
    /// The configuration of home-manager, as one entry of the profile.
    HomeManager,
    /// The configuration of NixOS.
    Host,
}

/// The packages of a test, beside the real ones of `/nix/store`.
struct Store(PathBuf);

impl Store {
    /// Make a package. Gives its path in `/nix/store`.
    fn package(&self, letter: &str, name: &str) -> String {
        let name = format!("{}-{name}", letter.repeat(32));
        fs::create_dir_all(self.0.join(&name).join("bin")).unwrap();
        format!("/nix/store/{name}")
    }

    /// The place of a package in the folder of the test.
    fn place(&self, package: &str) -> PathBuf {
        self.0.join(Path::new(package).file_name().unwrap())
    }

    /// Make a package that has the programs of another one.
    fn linked(&self, letter: &str, name: &str, to: &str) -> String {
        let package = self.package(letter, name);
        let link = self.place(&package).join("bin/agents-army");
        symlink(format!("{to}/bin/agents-army"), link).unwrap();
        package
    }
}

/// The list of a profile with two entries, as `nix profile` writes it.
fn list_of_a_profile(name: &str, package: &str) -> String {
    let entry = |package: &str| {
        serde_json::json!({
            "active": true, "attrPath": "packages.x86_64-linux.default",
            "outputs": null, "priority": 5, "storePaths": [package],
            "url": "git+https://forge.example/me/tools?ref=main",
        })
    };
    let heron = format!("/nix/store/{}-heron-1.0.0", "z".repeat(32));
    let entries = serde_json::json!({ name: entry(package), "heron": entry(&heron) });
    serde_json::json!({ "version": 3, "elements": entries }).to_string()
}

/// Put the package into the place that this way uses. Gives the folder of `PATH`
/// with the program.
#[track_caller]
fn install_with_nix(
    world: &World,
    way: Nix,
    store: &Store,
    run: &Path,
    package: String,
) -> PathBuf {
    // Each generation of a profile is a package, and a link names the one that
    // counts.
    let profiles = world.path("~/.local/state/nix/profiles");
    fs::create_dir_all(&profiles).unwrap();
    let old = profiles.join("profile-1-link");
    let next = profiles.join("profile-2-link");
    let profile = profiles.join("profile");
    let empty = store.package("c", "profile");
    let calls = world.path("~/calls");
    let mut folder = world.path("~/.nix-profile/bin");
    match way {
        Nix::Profile | Nix::HomeManager => {
            let (entry, content) = if way == Nix::Profile {
                // The name of an entry comes from its source.
                ("tools", package)
            } else {
                let content = store.linked("d", "home-manager-path", &package);
                ("home-manager-path", content)
            };
            let first = store.linked("b", "profile", &content);
            let list = list_of_a_profile(entry, &content);
            fs::write(store.place(&first).join("manifest.json"), list).unwrap();
            symlink(&first, &old).unwrap();
            let text = format!(
                "printf '%s\\n' \"$*\" >> '{calls}'\ncase \" $* \" in\n\
                 *' profile list '*--json*|*--json*' profile list '*)\n  \
                 cat \"$HOME/.nix-profile/manifest.json\" ;;\n\
                 *' profile list '*) printf '%s\\n' 'Name: {entry}' 'Store paths: {content}' ;;\n\
                 *' profile remove '*' {entry} '*|*' profile remove '*' {content} '*|\
                 *' profile remove {entry} '*|*' profile remove {content} '*)\n  \
                 mv -T '{next}' '{profile}' ;;\n\
                 *) exit 1 ;;\nesac\n",
                calls = calls.display(),
                next = next.display(),
                profile = profile.display(),
            );
            world.install_shell_program("nix", &text);
        }
        Nix::Environment => {
            let first = store.linked("b", "user-environment", &package);
            let list = format!(
                "[ {{ meta = {{ }}; name = \"agents-army-1.0.0\"; out = {{ outPath = \
                 \"{package}\"; }}; outPath = \"{package}\"; outputs = [ \"out\" ]; system = \
                 \"x86_64-linux\"; type = \"derivation\"; }} ]"
            );
            fs::write(store.place(&first).join("manifest.nix"), list).unwrap();
            symlink(&first, &old).unwrap();
            let text = format!(
                "printf '%s\\n' \"$*\" >> '{}'\ncase \"$*\" in\n*-q*) \
                 printf '%s\\n' 'agents-army-1.0.0  {package}' ;;\n*) exit 1 ;;\nesac\n",
                calls.display()
            );
            world.install_shell_program("nix-env", &text);
        }
        Nix::Host => {
            let path = store.linked("e", "system-path", &package);
            let system = store.package("f", "nixos-system-host");
            symlink(&path, store.place(&system).join("sw")).unwrap();
            symlink(&system, run.join("current-system")).unwrap();
            folder = PathBuf::from("/run/current-system/sw/bin");
        }
    }
    if way != Nix::Host {
        symlink("profile-1-link", &profile).unwrap();
        symlink(&empty, &next).unwrap();
        symlink(&profile, world.path("~/.nix-profile")).unwrap();
    }
    folder
}

/// The program is a package of Nix. Only `nix profile` can take it out.
#[track_caller]
fn a_program_of_nix(way: Nix) {
    let mut world = World::before_setup();
    let copy = world.put_the_program_at(OWN, true);
    set_up(&world);
    let store = Store(world.path("~").with_file_name("store"));
    let run = world.path("~").with_file_name("run-of-the-host");
    fs::create_dir_all(&run).unwrap();
    let package = store.package("a", "agents-army-1.0.0");
    fs::rename(&copy, store.place(&package).join("bin/agents-army")).unwrap();

    let folder = install_with_nix(&world, way, &store, &run, package);

    let mut words = World::on_a_host_with_nix(&store.0, &run);
    words.extend(["bash".to_owned(), world.path(SCRIPT).display().to_string()]);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let path = format!("{}:{}", folder.display(), world.env()["PATH"]);
    let variables = [("NO_COLOR", "1"), ("PATH", path.as_str())];
    let terminal = world.in_terminal_with(&words, &world.path("~"), WIDE, &variables);
    terminal.shows(END_OF_ALL);
    let plan = terminal.raw();
    let output = say_yes(&terminal, 0);
    assert_all_removed(&world, &output);
    only_these_skills_stay(&world, &[]);

    let goes = way == Nix::Profile;
    let calls = fs::read_to_string(world.path("~/calls")).unwrap_or_default();
    let changes = [
        "remove",
        "uninstall",
        "-e",
        "install",
        "upgrade",
        "rollback",
    ];
    let changes = calls
        .lines()
        .filter(|call| call.split(' ').any(|word| changes.contains(&word)))
        .count();
    assert_eq!(changes, usize::from(goes), "{way:?}: {calls}");
    let program = folder.join("agents-army");
    let text = as_one_line(&output);
    if goes {
        assert!(plan.contains("nix profile remove"), "{plan}");
        let profile = world.path("~/.local/state/nix/profiles/profile");
        assert_ne!(fs::read_link(profile).unwrap(), Path::new("profile-1-link"));
    } else {
        assert!(names(&world, &output, &program), "{way:?}: {output}");
    }
    let words: &[&str] = match way {
        Nix::Profile => &[],
        Nix::Environment => &["nix-env --uninstall"],
        Nix::HomeManager => &["home-manager", "configuration"],
        Nix::Host => &["NixOS", "configuration"],
    };
    for word in words {
        assert!(text.contains(word), "{way:?}: no `{word}` in {text}");
    }
}

/// The script stops an edited unit and switches it off, and keeps its file.
#[track_caller]
fn a_unit_that_the_user_edited() {
    let mut world = World::before_setup();
    let _ = world.put_the_program_at(OWN, true);
    set_up(&world);
    let own = edit(&world, UNIT);
    world.delete_the_program();
    let terminal = run_the_script(&world);
    let plan = terminal.raw();
    assert!(line_on(&world, &plan, UNIT).contains("keep"), "{plan}");
    let output = say_yes(&terminal, 0);
    assert_nothing_runs(&world);
    assert_eq!(world.read(UNIT), own);
    let _ = line_on(&world, &output, UNIT);
    for path in [WATCH, UPDATE, SCRIPT, RECORD] {
        assert!(!world.path(path).exists(), "{path}");
    }
    only_these_skills_stay(&world, &[]);
}

/// Nothing can stop a unit there, so the script names each one and goes on.
#[track_caller]
fn a_host_with_no_systemctl() {
    let mut world = World::before_setup();
    let _ = world.put_the_program_at(OWN, true);
    set_up(&world);
    world.delete_the_program();
    world.uninstall("systemctl");
    let output = say_yes(&run_the_script(&world), 0);
    for path in [UNIT, WATCH, UPDATE] {
        let unit = path.rsplit('/').next().unwrap();
        let named = output.lines().filter(|line| line.contains(unit)).count();
        assert_eq!(named, 1, "`{unit}` in {output}");
    }
    for path in [UNIT, WATCH, UPDATE, SCRIPT, RECORD] {
        assert!(!world.path(path).exists(), "{path}");
    }
    only_these_skills_stay(&world, &[]);
}

/// Without a sound record, the script deletes nothing and asks nothing.
#[track_caller]
fn a_script_needs_the_record() {
    let world = World::before_setup();
    set_up(&world);
    let service = world.service.pid();
    let record = world.path(RECORD);
    let script = world.path(SCRIPT).display().to_string();
    for damaged in [Some(""), Some("heron\n"), None] {
        match damaged {
            Some(text) => fs::write(&record, text).unwrap(),
            None => fs::remove_file(&record).unwrap(),
        }
        let dir = world.path("~");
        let terminal = world.in_terminal_with(&["bash", &script], &dir, WIDE, &[]);
        assert_eq!(terminal.wait_for_the_end(), 1, "{}", terminal.raw());
        let output = terminal.raw();
        for path in [RECORD, SCRIPT] {
            assert!(names(&world, &output, &world.path(path)), "{output}");
        }
        assert_eq!(world.service.pid(), service);
        for path in [UNIT, WATCH, UPDATE, SCRIPT] {
            assert!(world.path(path).exists(), "{path}");
        }
        only_these_skills_stay(&world, &SKILLS);
    }
}
