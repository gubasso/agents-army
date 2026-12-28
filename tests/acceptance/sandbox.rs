//! The rules of `_docs/specs/SPEC-sandbox.md`.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::support::{Agent, BRIEF, Output, World, wait_for};

const PYTHON_FOLDER: &str = "~/.local/share/agents-army/python";

/// The words of the last start of the sandbox `cage`.
#[track_caller]
fn last_cage(world: &World) -> Vec<String> {
    world.cage_starts().pop().expect("a start of `cage`")
}

/// The user opens one more worker in a folder.
#[track_caller]
fn open_worker(world: &World, dir: &Path, name: &str, more: &[&str]) -> Output {
    let words = [&["open", "worker", "--new", "--name", name][..], more].concat();
    world.user_in(dir, &words)
}

/// Each session of the chain, by its name.
#[track_caller]
fn is_no_session(world: &World, name: &str) {
    assert!(!world.session_names().iter().any(|one| one == name));
}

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

/// The folder of the socket and the scratch folder of a session.
fn folders_of(agent: &Agent) -> (PathBuf, PathBuf) {
    let socket = PathBuf::from(agent.env("AGENTS_ARMY_SOCKET").unwrap());
    let scratch = PathBuf::from(agent.env("AGENTS_ARMY_SCRATCH").unwrap());
    (socket.parent().unwrap().to_owned(), scratch)
}

// VERIFIES sandbox:profile-adds-a-sandbox
#[test]
fn profile_adds_a_sandbox() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    world.write("~/.ssh/id_ed25519", "a key of the user");
    let key = world.path("~/.ssh/id_ed25519").display().to_string();
    world.install_cage(&[]);
    world.configure("[projects.\"~/Projects/shop\"]\nsandbox = \"cage\"\n");

    let inside = world.open("inside", "worker", &shop.dir);
    let words = last_cage(&world);
    assert_eq!(words[0], "cage");
    let command = words.iter().position(|word| word == "--").unwrap() + 1;
    assert_eq!(words[command..], *inside.argv());
    let _ = inside.run_program(&["cat", &key]).failed();
    let _ = world.user(&["restart", "inside"]).ok();
    assert_eq!(world.cage_starts().len(), 2);
    let outside = world.open("outside", "worker", &blog.dir);
    let _ = outside.run_program(&["cat", &key]).ok();
    assert_eq!(world.cage_starts().len(), 2);

    // Another text of the profile, with each word in braces.
    let words = "command = [\"cage\", \"--open={dir}\", \"--open={program}\", \
                 \"--write={socket_dir}\", \"--write={scratch}\", \"--\", \"{agent}\"]\n";
    world.write("~/.config/agents-army/sandboxes/cage.toml", words);
    let second = world.open("second", "worker", &shop.dir);
    let words = last_cage(&world);
    let (sockets, own) = folders_of(&second);
    assert_eq!(words[1], format!("--open={}", shop.dir.display()));
    let opened = words[2].strip_prefix("--open=").unwrap();
    let version = second.run_program(&[opened, "--version"]).ok();
    assert_eq!(version.stdout, second.run(&["--version"]).ok().stdout);
    assert_eq!(words[3], format!("--write={}", sockets.display()));
    assert_eq!(words[4], format!("--write={}", own.display()));

    // The shipped profiles exist, and a file of the user replaces one.
    for (sandbox, tool) in [("agents-bunker", "agents-bunker"), ("bubblewrap", "bwrap")] {
        let error = format!("the wall of {tool} fell");
        world.install_shell_program(tool, &format!("echo '{error}' >&2\nexit 1\n"));
        world.configure(&format!("[sandbox]\ndefault = \"{sandbox}\"\n"));
        let _ = world.user(&["doctor", "config"]).ok();
        let _ = open_worker(&world, &blog.dir, "third", &[])
            .refused()
            .says(&error);
        is_no_session(&world, "third");
    }
    world.configure("[sandbox]\ndefault = \"none\"\n");
    let _ = open_worker(&world, &blog.dir, "free", &[]).ok();
    assert_eq!(world.cage_starts().len(), 3);
    world.write(
        "~/.config/agents-army/sandboxes/bubblewrap.toml",
        "command = [\"cage\", \"--write={socket_dir}\", \"--\", \"{agent}\"]\n",
    );
    world.configure("[sandbox]\ndefault = \"bubblewrap\"\n");
    let _ = open_worker(&world, &blog.dir, "third", &[]).ok();
    assert_eq!(world.cage_starts().len(), 4);
}

// VERIFIES sandbox:sandbox-comes-from-the-configuration
#[test]
fn sandbox_comes_from_the_configuration() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    world.install_cage(&[]);
    // Each profile opens a folder with its own name.
    let sandboxes = ["by-default", "by-rank", "by-project", "by-both"];
    for name in sandboxes {
        world.write(&format!("~/marks/{name}/mark"), "");
        let folder = world.path(&format!("~/marks/{name}"));
        world.write(
            &format!("~/.config/agents-army/sandboxes/{name}.toml"),
            &format!(
                "command = [\"cage\", \"--open={}\", \"--\", \"{{agent}}\"]\n",
                folder.display()
            ),
        );
    }
    let levels = [
        "[sandbox]\ndefault = \"by-default\"\n",
        "[ranks.worker]\nsandbox = \"by-rank\"\n",
        "[projects.\"~/Projects/shop\"]\nsandbox = \"by-project\"\n",
        "[projects.\"~/Projects/shop\".ranks.worker]\nsandbox = \"by-both\"\n",
    ];
    let used = || {
        let words = last_cage(&world);
        words[1].rsplit('/').next().unwrap().to_owned()
    };
    for (number, sandbox) in sandboxes.iter().enumerate() {
        world.configure(&levels[..=number].concat());
        let name = format!("level-{number}");
        let _ = open_worker(&world, &shop.dir, &name, &[]).ok();
        assert_eq!(used(), *sandbox);
        assert_eq!(world.cage_starts().len(), number + 1);
    }
    let _ = open_worker(&world, &blog.dir, "of-the-blog", &[]).ok();
    assert_eq!(used(), "by-rank");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    assert_eq!(used(), "by-project");

    // Only the user picks another one.
    let starts = world.cage_starts().len();
    let names = world.session_names();
    for sandbox in ["none", "by-default"] {
        let words = ["open", "worker", "--brief", "-", "--sandbox", sandbox];
        let _ = captain
            .run_with_stdin(&words, BRIEF)
            .refused()
            .error_says("user");
        assert_eq!(world.session_names(), names);
    }
    let worker = world.open_under(&captain, "of-the-captain", "worker", &shop.dir);
    assert_eq!(used(), "by-both");
    let words = ["restart", "of-the-captain", "--sandbox", "none"];
    let _ = captain.run(&words).refused().error_says("user");
    assert!(worker.runs());
    assert_eq!(world.cage_starts().len(), starts + 1);

    let _ = open_worker(&world, &shop.dir, "free", &["--sandbox", "none"]).ok();
    assert_eq!(world.cage_starts().len(), starts + 1);
    let _ = open_worker(&world, &shop.dir, "picked", &["--sandbox", "by-default"]).ok();
    assert_eq!(used(), "by-default");
    let words = ["restart", "of-the-captain", "--sandbox", "by-rank"];
    let _ = world.user(&words).ok();
    assert_eq!(used(), "by-rank");
    let _ = world.user(&["retire", "picked", "--now"]).ok();
    let _ = world
        .user(&["resume", "picked", "--sandbox", "by-both"])
        .ok();
    assert_eq!(used(), "by-both");
}

// VERIFIES sandbox:no-start-without-the-sandbox
#[test]
fn no_start_without_the_sandbox() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open("worker-old", "worker", &shop.dir);
    let _ = world.user(&["retire", "worker-old", "--now"]).ok();
    add_task(&captain, "add-login");
    world.install_cage(&[]);
    world.configure("[projects.\"~/Projects/shop\"]\nsandbox = \"cage\"\n");
    let names = world.session_names();
    let agents = world.agents().len();
    let starts_nothing = |error: &str| {
        let words = ["task", "start", "add-login"];
        let _ = captain.run(&words).refused().error_says(error);
        assert_eq!(task_status(&captain, "add-login"), "todo");
        let _ = open_worker(&world, &shop.dir, "late", &[])
            .refused()
            .error_says(error);
        let _ = world
            .user(&["resume", "worker-old"])
            .refused()
            .error_says(error);
        assert_eq!(world.session_names(), names);
        assert_eq!(world.agents().len(), agents);
    };

    world.uninstall("cage");
    starts_nothing("cage");
    // The check of its profile works, and only the start fails.
    world.install_shell_program(
        "cage",
        "if [ \"$1\" = --version ]; then exit 0; fi\n\
         echo 'no user namespaces here' >&2\nexit 1\n",
    );
    starts_nothing("no user namespaces here");

    world.install_cage(&[]);
    let _ = captain.run(&["task", "start", "add-login"]).ok();
    assert_eq!(task_status(&captain, "add-login"), "doing");
    missing_profile_stops_only_its_own_openings();
    session_comes_back_only_with_its_sandbox();
}

/// A resume and a restart take the sandbox from the key, and keep the agent.
#[track_caller]
fn session_comes_back_only_with_its_sandbox() {
    let world = World::new();
    let shop = world.project("shop");
    let runs = world.open("worker-runs", "worker", &shop.dir);
    world.open("worker-ended", "worker", &shop.dir).end();
    world.wait_for_session("worker-ended", "state", "ended");
    let restart = ["restart", "worker-runs"];
    let resume = ["resume", "worker-ended"];

    world.configure("[ranks.worker]\nsandbox = \"nowhere\"\n");
    let before = world.sessions();
    for words in [restart, resume] {
        let output = world.user(&words).ends_with(78);
        let _ = output.says("ranks.worker.sandbox").says("nowhere");
        assert_eq!(world.sessions(), before, "after {words:?}");
        assert_eq!(world.agents().len(), 1, "after {words:?}");
        assert!(runs.runs(), "after {words:?}");
    }

    world.configure("[ranks.worker]\nagent = \"nowhere\"\n");
    for words in [restart, resume] {
        let _ = world.user(&words).ok();
        world.wait_for_session(words[1], "state", "idle");
        assert_eq!(world.agent(words[1]).program(), "claude");
    }
}

/// A key that names a sandbox that does not exist never means no sandbox.
#[track_caller]
fn missing_profile_stops_only_its_own_openings() {
    let world = World::new();
    world.install_cage(&[]);
    let shop = world.project("shop");
    let file = world.path("~/.config/agents-army/config.toml");
    let file = file.display().to_string();
    let open = |rank: &str, name: &str, more: &[&str]| {
        let words = [&["open", rank, "--new", "--name", name][..], more].concat();
        world.user_in(&shop.dir, &words)
    };
    for (number, (configuration, key)) in [
        (
            "[ranks.captain]\nsandbox = \"nowhere\"\n",
            "ranks.captain.sandbox",
        ),
        (
            "[sandbox]\ndefault = \"nowhere\"\n\n[ranks.worker]\nsandbox = \"cage\"\n",
            "sandbox.default",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        world.configure(configuration);
        // The worker takes its sandbox from another key.
        let _ = open("worker", &format!("worker-{number}"), &[]).ok();
        assert_eq!(world.cage_starts().len(), number);
        let names = world.session_names();
        let agents = world.agents().len();
        let output = open("captain", "late", &[]).ends_with(78);
        let _ = output.says(&file).says(key).says("nowhere");
        assert_eq!(world.session_names(), names, "with {key}");
        assert_eq!(world.agents().len(), agents, "with {key}");
        // The user picks another one for this session.
        let name = format!("captain-{number}");
        let _ = open("captain", &name, &["--sandbox", "none"]).ok();
        assert_eq!(world.cage_starts().len(), number);
    }
}

// VERIFIES sandbox:commands-work-the-same-inside
#[test]
fn commands_work_the_same_inside() {
    let world = World::new();
    world.install_command_that_ends("tell", 0);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // Only the two folders of the session and the program are open.
    let close = format!("--close={}", world.path("~/.config/agents-army").display());
    world.install_cage(&["--no-network", &close]);

    let mut results = Vec::new();
    for (task, sandbox) in [("outside", "none"), ("inside", "cage")] {
        world.configure(&format!("[sandbox]\ndefault = \"{sandbox}\"\n"));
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

/// The results of commands of a session, without what belongs to this session:
/// its name, its ids, and its times.
#[track_caller]
fn each_command(worker: &Agent, task: &str) -> Vec<String> {
    let script = format!("version: 1\nreason: \"The test.\"\nsteps:\n  - run: [tell, {task}]\n");
    let half = format!("info: half of {task}");
    // The same call has the same output for each worker of the captain.
    let mut results: Vec<String> = [
        &["config", "get", "run.jobs"][..],
        &["rules", "show", "worker"],
        &["skill", "show", "scripts"],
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
        values.join(" ").replace(task, "<task>")
    };
    let of_a_session = ["name", "rank", "superior", "task", "agent", "dir"];
    let own = worker.run(&["whoami", "--json"]).ok().json();
    results.push(shown(&own["session"], &of_a_session));
    let list = worker.run(&["list", "--json"]).ok().json();
    let mut sessions = list["sessions"].as_array().unwrap().iter();
    let entry = sessions.find(|session| session["name"] == own["session"]["name"]);
    results.push(shown(entry.unwrap(), &of_a_session));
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
    let variables = of_kind(needs, "variable");
    for name in ["AGENTS_ARMY_SOCKET", "AGENTS_ARMY_SCRATCH"] {
        assert!(variables.iter().any(|need| need["value"] == name), "{name}");
    }

    // The same as text, also for a user who writes a profile.
    let output = worker.run(&["sandbox", "needs"]).ok();
    for need in needs {
        let line = output.stdout.lines().find(|line| {
            line.contains(need["value"].as_str().unwrap())
                && line.contains(need["why"].as_str().unwrap())
        });
        let line = line.unwrap_or_else(|| panic!("no line for {need} in {output}"));
        let for_python = !need["only_for"].is_null();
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
        .says("AGENTS_ARMY_SCRATCH")
        .says("for scripts in Python")
        .says(&python.display().to_string());
}

// VERIFIES sandbox:folders-exist-before-the-start
#[test]
fn folders_exist_before_the_start() {
    let world = World::new();
    let shop = world.project("shop");
    world.install_shell_program(
        "strict",
        "for folder in \"$1\" \"$2\"; do\n  if ! [ -d \"$folder\" ]; then\n    \
         echo \"$folder is missing\" >&2\n    exit 1\n  fi\ndone\n\
         printf '%s\\n' \"$1\" \"$2\" \"$AGENTS_ARMY_SOCKET\" \"$AGENTS_ARMY_SCRATCH\" > \"$HOME/seen\"\n\
         shift 3\nexec \"$@\"\n",
    );
    world.write(
        "~/.config/agents-army/sandboxes/strict.toml",
        "command = [\"strict\", \"{socket_dir}\", \"{scratch}\", \"--\", \"{agent}\"]\n",
    );
    world.configure("[sandbox]\ndefault = \"strict\"\n");
    let fits = |worker: &Agent| {
        let seen = world.read("~/seen");
        let seen: Vec<&Path> = seen.lines().map(Path::new).collect();
        assert_eq!(seen[2].parent(), Some(seen[0]));
        assert_eq!(seen[3], seen[1]);
        let (socket_dir, scratch) = folders_of(worker);
        assert_eq!(seen[..2], [socket_dir.as_path(), &scratch]);
        assert!(socket_dir.is_dir() && scratch.is_dir());
        scratch
    };
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let first = fits(&worker);
    let other = world.open("worker-other", "worker", &shop.dir);
    assert_ne!(fits(&other), first);

    // The scratch folder of a retired session is gone, and comes back.
    let _ = world.user(&["retire", "worker-shop", "--now"]).ok();
    let _ = world.user(&["resume", "worker-shop"]).ok();
    let _ = fits(&world.agent("worker-shop"));
}

// VERIFIES sandbox:sandbox-is-checked-from-inside
#[test]
fn sandbox_is_checked_from_inside() {
    let world = World::new();
    let shop = world.project("shop");
    world.write(&format!("{PYTHON_FOLDER}/mark"), "");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    world.install_cage(&[]);
    let (socket_dir, scratch) = folders_of(&worker);
    let (socket_dir, scratch) = (
        socket_dir.display().to_string(),
        scratch.display().to_string(),
    );
    let python = world.path(PYTHON_FOLDER).display().to_string();
    let state = world.state_dir().display().to_string();
    let closed = [
        format!("--close={}", world.runtime_dir().display()),
        format!("--close={}", world.path("~/.local/share").display()),
        format!("--close={state}"),
    ];
    let socket = format!("--write={socket_dir}");
    let own = format!("--write={scratch}");
    let environment = format!("--open={python}");
    let check = |options: &[&String], more: &[&str]| {
        let mut words = vec!["cage"];
        words.extend(options.iter().map(|option| option.as_str()));
        words.push("--");
        words.extend(more);
        words.extend(["agents-army", "doctor", "sandbox"]);
        worker.run_program(&words)
    };
    let [runtime, data, whole_state] = &closed;

    let good = check(
        &[runtime, data, whole_state, &socket, &own, &environment],
        &[],
    )
    .ok();
    // No socket: nothing works.
    let output = check(&[runtime, data, whole_state, &own, &environment], &[]).refused();
    let said = |output: &Output| output.stdout.to_lowercase().contains("no command");
    assert!(output.stdout.contains(&socket_dir), "{output}");
    assert!(said(&output) && !said(&good), "{output}");

    // Each other need that is closed, or that the session cannot write.
    let names = |output: &Output, name: &str| {
        let mut lines = output.stdout.lines();
        let new = lines.any(|line| line.contains(name) && !good.stdout.contains(line));
        assert!(new, "no `{name}` in {output}");
    };
    names(
        &check(&[runtime, data, whole_state, &socket, &environment], &[]).refused(),
        &scratch,
    );
    let read_only = format!("--open={scratch}");
    let options = [
        runtime,
        data,
        whole_state,
        &socket,
        &read_only,
        &environment,
    ];
    names(&check(&options, &[]).refused(), &scratch);
    names(
        &check(&[runtime, data, whole_state, &socket, &own], &[]).ok(),
        &python,
    );
    let options = [runtime, data, whole_state, &socket, &own, &environment];
    for variable in ["AGENTS_ARMY_SCRATCH", "AGENTS_ARMY_SOCKET"] {
        names(
            &check(&options, &["env", "-u", variable]).refused(),
            variable,
        );
    }

    // An open part of the state that no session needs.
    names(
        &check(&[runtime, data, &socket, &own, &environment], &[]).refused(),
        &state,
    );
    world.write(&format!("{state}/log/mark"), "");
    let log = format!("--open={state}/log");
    let options = [
        runtime,
        data,
        whole_state,
        &socket,
        &own,
        &environment,
        &log,
    ];
    names(&check(&options, &[]).refused(), &format!("{state}/log"));
}
