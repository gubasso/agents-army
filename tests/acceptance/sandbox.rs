//! The rules of `docs/specs/SPEC-sandbox.md`.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;

use crate::support::{
    Agent, AgentProfile, BRIEF, Output, Service, Way, World, never_within, processes, wait_for,
};

const PYTHON_FOLDER: &str = "~/.local/share/agents-army/python";

#[track_caller]
fn add_task(owner: &Agent, id: &str) {
    let words = [
        "task",
        "add",
        id,
        "--summary",
        "One part of the work.",
        "--order",
        "Build that part.",
        "--done-when",
        "The part works.",
    ];
    let _ = owner.run(&words).ok();
}

#[track_caller]
fn task_status(owner: &Agent, id: &str) -> String {
    let task = owner.run(&["task", "show", id, "--json"]).ok().json();
    task["task"]["status"].as_str().unwrap().to_owned()
}

/// The folder of the socket and the scratch folder of a soldier.
fn folders_of(agent: &Agent) -> (PathBuf, PathBuf) {
    let socket = PathBuf::from(agent.env("AGENTS_ARMY_SOCKET").unwrap());
    let scratch = PathBuf::from(agent.env("AGENTS_ARMY_SCRATCH").unwrap());
    (socket.parent().unwrap().to_owned(), scratch)
}

// VERIFIES sandbox:commands-work-the-same-inside
#[test]
#[ignore = "The commands are the same inside and outside: needs `agents-army task start`, `agents-army task show`, `agents-army task report`, `agents-army handoff`, `agents-army script`, `agents-army run`, and `agents-army skill`"]
fn commands_work_the_same_inside() {
    let world = World::new();
    world.install_command_that_ends("tell", 0);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // Only the two folders of the soldier and the program are open.
    let close = format!("--close={}", world.path("~/.config/agents-army").display());
    world.install_cage(&["--no-network", &close]);

    let mut results = Vec::new();
    for (task, agent) in [("outside", "claude"), ("inside", "caged")] {
        world.configure(&format!("[agents]\ndefault = \"{agent}\"\n"));
        add_task(&captain, task);
        let _ = captain.run(&["task", "start", task]).ok();
        let worker = world.agent(&format!("worker-{task}"));
        assert_eq!(world.cage_starts().len(), usize::from(task == "inside"));
        worker.wait_until_idle();
        results.push(each_command(&worker, task));

        let _ = captain.wait_for_message(&format!("info: half of {task}"));
        let words = ["task", "report", "--result", "-"];
        let _ = worker.run_with_stdin(&words, "The part works.").ok();
        assert_eq!(task_status(&captain, task), "review");
        let before = worker.messages().len();
        let _ = world.user(&["run", task, "--yes"]).ok();
        wait_for("result of the script", || {
            let new = worker.messages().split_off(before);
            new.iter()
                .any(|message| message.contains(task) && message.contains("ok"))
                .then_some(())
        });
        assert_eq!(world.command_starts("tell").pop().unwrap().argv()[1], task);
    }
    assert_eq!(results[0], results[1]);
}

/// The results of commands of a soldier, without what belongs to this soldier:
/// its name, its ids, and its times.
#[track_caller]
fn each_command(worker: &Agent, task: &str) -> Vec<String> {
    let script = format!("version: 1\nreason: \"The test.\"\nsteps:\n  - run: [tell, {task}]\n");
    let half = format!("info: half of {task}");
    // The same call has the same output for each worker of the captain.
    let mut results: Vec<String> = [
        &["config", "get", "run.jobs"][..],
        &["rules", "show", "worker"],
        &["skill", "show", "agents-army-scripts"],
        &["agent", "settings", "claude"],
        &["script", "check", "-"],
    ]
    .map(|words| worker.run_with_stdin(words, &script).ok().text())
    .to_vec();

    let _ = worker.run(&["message", "captain-shop", &half]).ok();
    let words = ["script", "new", task, "-"];
    let _ = worker.run_with_stdin(&words, &script).ok();
    for words in [&["script", "show", "no-such-script"][..], &["run", "--yes"]] {
        results.push(worker.run(words).failed().code.to_string());
    }
    assert!(!worker.ask("Which way?").is_empty());

    let shown = |value: &Value, fields: &[&str]| {
        for field in fields {
            assert!(value.get(*field).is_some(), "no `{field}` in {value}");
        }
        let values: Vec<String> = fields.iter().map(|one| value[*one].to_string()).collect();
        let values = values.join(" ").replace(task, "<task>");
        // The two soldiers differ in the command of their agent.
        values.replace("\"caged\"", "\"claude\"")
    };
    let of_a_soldier = ["name", "rank", "superior", "task", "agent", "dir"];
    let own = worker.run(&["whoami", "--json"]).ok().json();
    results.push(shown(&own["soldier"], &of_a_soldier));
    let list = worker.run(&["list", "--json"]).ok().json();
    let mut soldiers = list["soldiers"].as_array().unwrap().iter();
    let entry = soldiers.find(|soldier| soldier["name"] == own["soldier"]["name"]);
    results.push(shown(entry.unwrap(), &of_a_soldier));
    let own = worker.run(&["script", "show", task, "--json"]).ok().json();
    results.push(shown(&own, &["slug", "state", "exit_code", "reason"]));
    let handoffs = worker.run(&["handoff", "list", "--json"]).ok().json();
    assert_eq!(handoffs["handoffs"].as_array().unwrap().len(), 0);
    results
}

/// The entries of the needs with this kind.
fn of_kind<'a>(needs: &'a [Value], kind: &str) -> Vec<&'a Value> {
    needs.iter().filter(|need| need["kind"] == kind).collect()
}

// VERIFIES sandbox:needs-are-few-and-printed
#[test]
#[ignore = "The program states what a sandbox must open: needs `agents-army sandbox needs`"]
fn needs_are_few_and_printed() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let (socket_dir, scratch) = folders_of(&worker);
    let python = world.path(PYTHON_FOLDER);

    let needs = worker.run(&["sandbox", "needs", "--json"]).ok().json();
    assert_eq!(needs["schema_version"], 1);
    let needs = needs["needs"].as_array().unwrap();
    let of_path = |path: &Path| {
        let mut paths = needs.iter().filter(|need| need["kind"] != "variable");
        paths.find(|need| {
            need["value"]
                .as_str()
                .is_some_and(|value| Path::new(value) == path)
        })
    };
    for need in needs {
        assert!(!need["why"].as_str().unwrap().is_empty(), "{need}");
        assert!(need["write"].is_boolean(), "{need}");
        if need["only_for"] == "agent-plugin" || need["only_for"] == "agent-rules" {
            is_a_folder_to_read(&world, need);
            continue;
        }
        let for_python = need["only_for"] == "python-scripts";
        assert!(for_python || need["only_for"].is_null(), "{need}");
        // There is no other part of the state, no `uv`, and no network.
        let value = need["value"].as_str().unwrap();
        let known = match need["kind"].as_str().unwrap() {
            "folder" | "socket" => {
                let path = Path::new(value);
                [&socket_dir, &scratch, &python]
                    .iter()
                    .any(|folder| path.starts_with(folder))
            }
            "program" => {
                let version = worker.run_program(&[value, "--version"]).ok();
                version.stdout == worker.run(&["--version"]).ok().stdout
            }
            kind => kind == "variable",
        };
        assert!(known, "{need}");
    }
    assert!(of_path(&socket_dir).is_some(), "{needs:?}");
    let own = of_path(&scratch).unwrap();
    assert_eq!(own["write"], true);
    assert!(own["only_for"].is_null());
    let environment = of_path(&python).unwrap();
    assert_eq!(environment["write"], false);
    assert_eq!(environment["only_for"], "python-scripts");
    assert_eq!(of_kind(needs, "program").len(), 1);
    // The other two variables serve the agent and the tool around it.
    let variables = of_kind(needs, "variable");
    let names: Vec<_> = variables.iter().map(|need| &need["value"]).collect();
    assert_eq!(names, ["AGENTS_ARMY_SOCKET"]);

    // The same as text, also for a user who writes a profile.
    let output = worker.run(&["sandbox", "needs"]).ok();
    for need in needs {
        let line = output.stdout.lines().find(|line| {
            line.contains(need["value"].as_str().unwrap())
                && line.contains(need["why"].as_str().unwrap())
        });
        let line = line.unwrap_or_else(|| panic!("no line for {need} in {output}"));
        let for_python = need["only_for"] == "python-scripts";
        assert_eq!(line.contains("for scripts in Python"), for_python);
        // The reason can hold the same word.
        let rest = line.replace(need["why"].as_str().unwrap(), "");
        let denied = ["not ", "no ", "without "];
        let writes = rest.contains("writ") && !denied.iter().any(|word| rest.contains(word));
        assert_eq!(writes, need["write"] == true, "{line}");
    }
    let output = world.user(&["sandbox", "needs"]).ok();
    let _ = output
        .says("AGENTS_ARMY_SOCKET")
        .never_says("AGENTS_ARMY_SCRATCH")
        .never_says("AGENTS_ARMY_SOCKET_DIR")
        .says("for scripts in Python")
        .says(&python.display().to_string());

    // The shipped profile of this agent has a plugin.
    fs::remove_file(world.path("~/.config/agents-army/agents/claude.toml")).unwrap();
    let needs = world.user(&["sandbox", "needs", "--json"]).ok().json();
    let mut plugins = needs["needs"].as_array().unwrap().clone();
    plugins.retain(|need| need["only_for"] == "agent-plugin");
    assert!(!plugins.is_empty(), "{needs}");
    for need in &plugins {
        is_a_folder_to_read(&world, need);
    }
}

/// A soldier reads its plugin in the state of the program, and changes nothing.
#[track_caller]
fn is_a_folder_to_read(world: &World, need: &Value) {
    let path = Path::new(need["value"].as_str().unwrap());
    assert_eq!(need["kind"], "folder", "{need}");
    assert_eq!(need["write"], false, "{need}");
    assert!(path.starts_with(world.state_dir()), "{need}");
}

// VERIFIES sandbox:needs-are-few-and-printed
#[test]
#[ignore = "The program states what a sandbox must open: needs `agents-army retire` and `agents-army sandbox needs`"]
fn rules_in_a_file_are_a_need() {
    let world = World::new();
    let robin = AgentProfile::new("robin").with_rules_from_its_hook();
    world.install_agent(&robin);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = [
        "open",
        "worker",
        &dir,
        "--new",
        "--name",
        "worker-hook",
        "--agent",
        "robin",
        "--brief",
        "-",
    ];
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let worker = world.agent("worker-hook");
    let of_the_rules = |agent: &Agent| {
        let needs = agent.run(&["sandbox", "needs", "--json"]).ok().json();
        let mut needs = needs["needs"].as_array().unwrap().clone();
        needs.retain(|need| need["only_for"] == "agent-rules");
        needs
    };
    // The hook of the agent brings the rules, so it needs no file.
    assert!(of_the_rules(&worker).is_empty());

    let needs = of_the_rules(&captain);
    let [need] = needs.as_slice() else {
        panic!("not one need: {needs:?}");
    };
    is_a_folder_to_read(&world, need);
    let words = captain.argv().iter();
    let mut files = words.filter_map(|word| word.strip_prefix("--rules="));
    let file = Path::new(files.next().unwrap());
    let folder = Path::new(need["value"].as_str().unwrap());
    assert_eq!(file.parent(), Some(folder));
    assert!(!captain.rules().is_empty());
    let mode = fs::metadata(file).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "others can use {}", file.display());

    // Nothing of the rules stays after the retirement.
    let _ = world.user(&["retire", "worker-hook", "--now"]).ok();
    let _ = world.user(&["retire", "captain-shop", "--now"]).ok();
    assert!(!file.exists(), "{}", file.display());
}

/// The tool of the test saw the folders of the soldier, and they are there.
#[track_caller]
fn fits(world: &World, worker: &Agent) -> PathBuf {
    let seen = world.read("~/seen");
    let seen: Vec<&Path> = seen.lines().map(Path::new).collect();
    assert_eq!(seen[2].parent(), Some(seen[0]));
    assert_eq!(seen[3], seen[1]);
    assert_eq!(seen[4], seen[0]);
    for path in &seen {
        let real = path.canonicalize().unwrap();
        assert_eq!(real.as_os_str(), path.as_os_str());
    }
    let (socket_dir, scratch) = folders_of(worker);
    assert_eq!(seen[..2], [socket_dir.as_path(), &scratch]);
    assert!(socket_dir.is_dir() && scratch.is_dir());
    scratch
}

// VERIFIES sandbox:folders-exist-before-the-start
#[test]
fn an_opening_makes_the_folders_first() {
    let world = World::new();
    openings_make_the_folders_first(&world);
}

#[track_caller]
fn openings_make_the_folders_first(world: &World) {
    let shop = world.project("shop");
    world.install_shell_program(
        "strict",
        "for folder in \"$1\" \"$2\"; do\n  if ! [ -d \"$folder\" ]; then\n    \
         echo \"$folder is missing\" >&2\n    exit 1\n  fi\ndone\n\
         case \"$5\" in\n  queue | --version) ;;\n  *) printf '%s\\n' \"$1\" \"$2\" \
         \"$AGENTS_ARMY_SOCKET\" \"$AGENTS_ARMY_SCRATCH\" \"$AGENTS_ARMY_SOCKET_DIR\" \
         > \"$HOME/seen\" ;;\nesac\n\
         shift 3\nexec \"$@\"\n",
    );
    let words = ["strict", "{socket_dir}", "{scratch}", "--", "claude"];
    world.enable_agent("limited", &words, "claude");
    world.configure("[agents]\ndefault = \"limited\"\n");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let first = fits(world, &worker);
    let other = world.open("worker-other", "worker", &shop.dir);
    assert_ne!(fits(world, &other), first);
}

// VERIFIES sandbox:folders-exist-before-the-start
#[test]
#[ignore = "The folders exist before the agent starts: needs `agents-army retire` and `agents-army resume`"]
fn folders_exist_before_the_start() {
    let world = World::new();
    openings_make_the_folders_first(&world);
    // The scratch folder of a retired soldier is gone, and comes back.
    let _ = world.user(&["retire", "worker-shop", "--now"]).ok();
    let _ = world.user(&["resume", "worker-shop"]).ok();
    let _ = fits(&world, &world.agent("worker-shop"));
    folders_stay_the_same();
}

/// A new folder at the same path does not show in a sandbox that opened the
/// first one.
#[track_caller]
fn folders_stay_the_same() {
    let world = World::new();
    world.install_cage(&[]);
    world.configure("[agents]\ndefault = \"caged\"\n");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let (socket_dir, scratch) = folders_of(&worker);
    let folders = || {
        [&socket_dir, &scratch].map(|folder| {
            let folder = fs::metadata(folder).unwrap();
            (folder.dev(), folder.ino())
        })
    };
    let before = folders();
    let _ = worker.run(&["whoami"]).ok();
    for end in [Service::stop, Service::crash] {
        end(&world.service);
        world.start_service();
        assert_eq!(folders(), before);
        let _ = worker.run(&["whoami"]).ok().says("worker-shop");
    }
    assert_eq!(world.cage_starts().len(), 1);
}

// VERIFIES sandbox:sandbox-is-checked-from-inside
#[test]
#[ignore = "A check from the inside names what is closed: needs `agents-army doctor sandbox`"]
fn sandbox_is_checked_from_inside() {
    let world = World::new();
    let shop = world.project("shop");
    world.write(&format!("{PYTHON_FOLDER}/mark"), "");
    world.install_cage(&[]);
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let (socket_dir, scratch) = folders_of(&worker);
    let socket_dir = socket_dir.display().to_string();
    let scratch = scratch.display().to_string();
    let python = world.path(PYTHON_FOLDER).display().to_string();
    let state = world.state_dir().display().to_string();
    let sockets = world.runtime_dir().display().to_string();
    let user = world.runtime_dir().join("user.sock").display().to_string();
    let runtime = format!("--close={sockets}");
    let data = format!("--close={}", world.path("~/.local/share").display());
    let whole_state = format!("--close={state}");
    let socket = format!("--write={socket_dir}");
    let own = format!("--write={scratch}");
    let environment = format!("--open={python}");
    let rules = format!("--open={}", folder_of_the_rules(&worker).display());
    // A sandbox that opens each need, and nothing else.
    let right = [
        &runtime,
        &data,
        &whole_state,
        &socket,
        &own,
        &environment,
        &rules,
    ];
    let without = |closed: &[&String]| -> Vec<&String> {
        let options = right.iter().copied();
        options.filter(|option| !closed.contains(option)).collect()
    };
    let check = |options: &[&String], more: &[&str]| {
        let mut words = vec!["cage"];
        words.extend(options.iter().map(|option| option.as_str()));
        words.push("--");
        words.extend(more);
        words.extend(["agents-army", "doctor", "sandbox"]);
        worker.run_program(&words)
    };

    let good = check(&right, &[]).ok();
    // No socket: nothing works.
    let output = check(&without(&[&socket]), &[]).refused();
    let said = |output: &Output| output.stdout.to_lowercase().contains("no command");
    assert!(output.stdout.contains(&socket_dir), "{output}");
    assert!(said(&output) && !said(&good), "{output}");

    // Each other need that is closed, or that the soldier cannot write.
    let names = |output: &Output, name: &str| {
        let mut lines = output.stdout.lines();
        let new = lines.any(|line| line.contains(name) && !good.stdout.contains(line));
        assert!(new, "no `{name}` in {output}");
    };
    names(&check(&without(&[&own]), &[]).refused(), &scratch);
    let read_only = format!("--open={scratch}");
    let options = [&without(&[&own])[..], &[&read_only]].concat();
    names(&check(&options, &[]).refused(), &scratch);
    names(&check(&without(&[&environment]), &[]).ok(), &python);
    // This variable is no need, so a soldier without it lacks nothing.
    let words = ["env", "-u", "AGENTS_ARMY_SCRATCH"];
    let _ = check(&right, &words).ok();

    // What is open without a need is a note and no failure: the state, one
    // part of it, and the socket of the user.
    names(&check(&without(&[&whole_state]), &[]).ok(), &state);
    world.write(&format!("{state}/log/mark"), "");
    let log = format!("--open={state}/log");
    let options = [&right[..], &[&log]].concat();
    names(&check(&options, &[]).ok(), &format!("{state}/log"));
    let output = check(&without(&[&runtime]), &[]).ok();
    names(&output, &user);

    // Nothing is closed. The program cannot know that no sandbox exists.
    let free = worker.run(&["doctor", "sandbox", "--json"]).ok().json();
    let checks = free["checks"].as_array().unwrap();
    let holds = |check: &&Value, name: &str| check["text"].as_str().unwrap().contains(name);
    let open = checks.iter().filter(|check| holds(check, &user));
    let open: Vec<_> = open.collect();
    assert_eq!(open.len(), 1, "{free}");
    assert_eq!(open[0]["result"], "note", "{free}");
    assert!(holds(&open[0], &state), "{free}");
    assert!(checks.iter().all(|check| check["result"] != "failed"));

    // Outside a soldier, nothing can be tried from the inside.
    let outside = world.user(&["doctor", "sandbox", "--json"]).ok().json();
    let checks = outside["checks"].as_array().unwrap();
    let skipped = checks.iter().any(|check| check["result"] == "skipped");
    assert!(skipped, "{outside}");
}

/// The folder of the file from which an agent takes its rules.
#[track_caller]
fn folder_of_the_rules(agent: &Agent) -> PathBuf {
    let mut words = agent.argv().iter();
    let file = words
        .find_map(|word| word.strip_prefix("--rules="))
        .unwrap();
    Path::new(file).parent().unwrap().to_owned()
}

// VERIFIES sandbox:sandbox-is-checked-from-inside
#[test]
#[ignore = "A check from the inside names what is closed: needs `agents-army doctor sandbox`"]
fn closed_rules_fail_only_for_an_agent_that_reads_them() {
    let world = World::new();
    let robin = AgentProfile::new("robin").with_rules_from_its_hook();
    world.install_agent(&robin);
    world.install_cage(&[]);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = ["open", "worker", &dir, "--new", "--name", "worker-hook"];
    let words = [&words[..], &["--agent", "robin", "--brief", "-"]].concat();
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let worker = world.agent("worker-hook");

    let folder = folder_of_the_rules(&captain).display().to_string();
    let close = format!("--close={folder}");
    let words = ["cage", &close, "--", "agents-army", "doctor", "sandbox"];
    let words = [&words[..], &["--json"]].concat();
    for (agent, code, result) in [(&captain, 1, "failed"), (&worker, 0, "note")] {
        let output = agent.run_program(&words).ends_with(code);
        let checks = output.json();
        let checks = checks["checks"].as_array().unwrap();
        let named = checks.iter().any(|check| {
            check["result"] == result && check["text"].as_str().unwrap().contains(&folder)
        });
        assert!(named, "no `{result}` with {folder} in {output}");
    }
}

/// The commands `agents-army message wait` that run now, without what starts them.
fn waits() -> Vec<i32> {
    let is_one = |argv: &[String]| {
        let starts = ["--own-processes", "first-process"];
        let waits = argv.windows(2).any(|two| two == ["message", "wait"]);
        waits && !argv.iter().any(|word| starts.contains(&word.as_str()))
    };
    let all = processes().into_iter();
    all.filter(|process| is_one(&process.argv))
        .map(|process| process.pid)
        .collect()
}

/// A captain whose one command waits where its agent does not show, and a worker.
#[track_caller]
fn waits_unseen(world: &World) -> (Agent, Agent, i32) {
    world.install_caged_wait();
    let robin = AgentProfile::new("robin").way(Way::EventOrWait);
    world.install_agent(&robin.with_waits_in_a_cage());
    let shop = world.project("shop");
    let words = [
        "open",
        "captain",
        "--agent",
        "robin",
        "--name",
        "captain-shop",
    ];
    let _ = world.user_in(&shop.dir, &words).ok();
    let captain = world.agent("captain-shop");
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = captain.wait_until_idle();
    world.wait_for_soldier("captain-shop", "state", "idle");
    // The command of the last turn takes the place of each earlier one.
    let wait = wait_for("one command that waits", || {
        let ended = world.caged_waits().len();
        let all = waits();
        (all.len() == 1 && ended == usize::try_from(captain.turns()).ok()?).then(|| all[0])
    });
    (captain, worker, wait)
}

#[track_caller]
fn sends(worker: &Agent, text: &str) {
    let _ = worker.run(&["message", "captain-shop", text]).ok();
}

// VERIFIES sandbox:commands-work-the-same-inside
#[test]
fn a_hidden_agent_gets_its_message() {
    let world = World::new();
    let (captain, worker, wait) = waits_unseen(&world);
    let known = world.caged_waits().len();
    world.service.stop();
    world.start_service();
    never_within(Duration::from_secs(2), "end of the command", || {
        (waits() != [wait]).then_some(())
    });
    assert_eq!(world.caged_waits().len(), known);

    let text = "info: the door is open";
    sends(&worker, text);
    let _ = captain.wait_for_message(text);
    wait_for("output of the command", || {
        let ended = world.caged_waits();
        let mut ended = ended.iter();
        ended
            .any(|(code, output)| code == "7" && output.contains(text))
            .then_some(())
    });
    assert!(!waits().contains(&wait));
}

// VERIFIES sandbox:commands-work-the-same-inside
#[test]
#[ignore = "The commands are the same inside and outside: needs `agents-army resume`"]
fn a_hidden_command_ends_with_its_agent() {
    let world = World::new();
    let (captain, worker, wait) = waits_unseen(&world);
    let known = world.caged_waits().len();
    world.service.stop();
    captain.kill();
    never_within(Duration::from_secs(1), "end of the command", || {
        (waits() != [wait]).then_some(())
    });
    // The command looks for the service again only after the next process waits.
    let earlier = Pid::from_raw(wait).unwrap();
    kill_process(earlier, Signal::STOP).unwrap();
    world.start_service();
    world.wait_for_soldier("captain-shop", "state", "ended");
    let _ = world.user(&["resume", "captain-shop"]).ok();
    let next = world.agent("captain-shop");
    world.wait_for_soldier("captain-shop", "state", "idle");
    let of_the_next = || {
        let mut all = waits();
        all.retain(|pid| *pid != wait);
        all
    };
    let new = wait_for("command of the next process", || {
        let ended = world.caged_waits().len() - known;
        let all = of_the_next();
        (all.len() == 1 && ended == usize::try_from(next.turns()).ok()?).then(|| all[0])
    });
    kill_process(earlier, Signal::CONT).unwrap();
    wait_for("end of the earlier command", || {
        (!waits().contains(&wait)).then_some(())
    });
    never_within(Duration::from_secs(1), "end of the new command", || {
        (of_the_next() != [new]).then_some(())
    });
    let text = "info: the door is open";
    sends(&worker, text);
    let _ = next.wait_for_message(text);

    let with_the_text = || {
        let ended = world.caged_waits();
        let holds = |(_, output): &&(String, String)| output.contains(text);
        ended.iter().filter(holds).count()
    };
    wait_for("output of the new command", || {
        (with_the_text() == 1).then_some(())
    });
    let ended = world.caged_waits();
    let silent = |(code, output): &&(String, String)| code == "0" && output.is_empty();
    assert_eq!(
        ended.len(),
        ended.iter().filter(silent).count() + 1,
        "{ended:?}"
    );
    assert!(ended.len() > known + 1, "{ended:?}");
}
