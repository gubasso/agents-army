//! The rules of `_docs/specs/SPEC-service.md`.

use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::fs::Mode;

use crate::dashboard::{self, script, wait_for_the_script};
use crate::support::{
    Agent, AgentProfile, BRIEF, Output, Project, WIDE, World, is_running, never_within, wait_for,
};

const STORY: &str = "## Goal\n\nThe login works.\n\n## Done\n\nThe form.\n\n\
    ## Findings\n\nThe word is heron.\n\n## Next steps\n\n1. The button.\n\n\
    ## Words of the user\n\nNone\n";
const STEPS: &str = "version: 1\nreason: \"The test.\"\nsteps:\n  - run: [push]\n";

/// The words that add a task with an order.
fn task<'a>(id: &'a str, order: &'a str) -> [&'a str; 9] {
    [
        "task",
        "add",
        id,
        "--summary",
        "One part of the work.",
        "--order",
        order,
        "--done-when",
        "The part works.",
    ]
}

/// The ids of the tasks of a session.
#[track_caller]
fn tasks(owner: &Agent) -> Vec<String> {
    let list = owner.run(&["task", "list", "--json"]).ok().json();
    let tasks = list["tasks"].as_array().unwrap();
    tasks
        .iter()
        .map(|task| task["id"].as_str().unwrap().to_owned())
        .collect()
}

fn socket(agent: &Agent) -> String {
    agent.env("AGENTS_ARMY_SOCKET").unwrap().to_owned()
}

fn scratch(agent: &Agent) -> PathBuf {
    PathBuf::from(agent.env("AGENTS_ARMY_SCRATCH").unwrap())
}

// VERIFIES service:changes-at-one-moment-both-land
#[test]
fn changes_at_one_moment_both_land() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let first = world.open("captain-shop", "captain", &shop.dir);
    let second = world.open("captain-blog", "captain", &blog.dir);
    let rounds: Vec<String> = (1..=5).map(|round| format!("round-{round}")).collect();
    for round in &rounds {
        let one = first.start(&task(round, "Build it."), "");
        let other = second.start(&task(round, "Build it."), "");
        let _ = one.wait().ok();
        let _ = other.wait().ok();
    }
    assert_eq!(tasks(&first), rounds);
    assert_eq!(tasks(&second), rounds);

    // The user and the owner change one file. A refused change has its cause.
    let mut expected = rounds;
    for round in 1..=5 {
        let ids = [format!("mine-{round}"), format!("yours-{round}")];
        let mut words = task(&ids[1], "Build it.").to_vec();
        words.extend(["--owner", "captain-shop"]);
        let of_the_owner = first.start(&task(&ids[0], "Build it."), "");
        let of_the_user = world.command(&words).start();
        let outputs = [of_the_owner.wait(), of_the_user.wait()];
        let landed = outputs.iter().any(|output| output.code == 0);
        assert!(landed, "{} {}", outputs[0], outputs[1]);
        for (id, output) in ids.iter().zip(outputs) {
            if output.code == 0 {
                expected.push(id.clone());
            } else {
                assert!(!output.stderr.trim().is_empty(), "{output}");
            }
        }
    }
    let mut landed = tasks(&first);
    landed.sort();
    expected.sort();
    assert_eq!(landed, expected);
}

// VERIFIES service:session-is-known-by-its-socket
#[test]
fn session_is_known_by_its_socket() {
    let world = World::new();
    world.install_cage(&[]);
    world.configure("[ranks.worker]\nagent = \"caged\"\n");
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    for (name, agent) in [
        ("general", &general),
        ("captain-shop", &captain),
        ("worker-shop", &worker),
    ] {
        let own = world.runtime_dir().join("sessions").join(name).join("sock");
        assert_eq!(socket(agent), own.display().to_string());
        let me = agent.run(&["whoami", "--json"]).ok().json();
        assert_eq!(me["session"]["name"], name);
    }

    // The sandbox opens only the socket of its session.
    let user = world.runtime_dir().join("user.sock").display().to_string();
    let _ = worker.run_program(&["test", "-e", &socket(&worker)]).ok();
    for closed in [&socket(&general), &socket(&captain), &user] {
        let _ = worker.run_program(&["test", "-e", closed]).failed();
        let variable = format!("AGENTS_ARMY_SOCKET={closed}");
        let retire = ["agents-army", "retire", "captain-shop", "--now"];
        let words = [&["env", &variable][..], &retire].concat();
        let _ = worker.run_program(&words).failed();
    }
    let without = ["env", "-u", "AGENTS_ARMY_SOCKET", "agents-army", "whoami"];
    let _ = worker.run_program(&without).failed();
    assert!(captain.runs());
    assert_eq!(world.session("captain-shop")["state"], "idle");

    // Only the socket counts, wherever the request comes from.
    let from_the_user = |words: &[&str]| {
        let command = world.command(words).dir(&shop.dir);
        command
            .env("AGENTS_ARMY_SOCKET", &socket(&worker))
            .env("AGENTS_ARMY_SCRATCH", &scratch(&general).to_string_lossy())
            .run()
    };
    let me = from_the_user(&["whoami", "--json"]).ok().json();
    assert_eq!(me["session"]["name"], "worker-shop");
    let question = captain.ask("Which way?");
    let _ = from_the_user(&["answer", &question, "1"]).refused();
    assert_eq!(world.pending()[0]["box"], "inbox");
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn file_is_read_as_the_caller() {
    let world = World::new();
    world.install_cage(&[]);
    world.configure("[agents]\ndefault = \"caged\"\n");
    // The sandbox closes only a folder that is there at the start.
    world.write("~/.ssh/config", "");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = captain.run(&["handoff", "new"]).ok();
    // Each text is a right one, so only the access can stop its command.
    let folder = shop.dir.display().to_string();
    let cases: [(&str, String, Vec<&str>, Vec<&str>); 4] = [
        (
            "id_ed25519",
            "The word is heron.\n".to_owned(),
            vec!["handoff", "add"],
            vec!["--shows", "A word."],
        ),
        (
            "story.md",
            STORY.to_owned(),
            vec!["handoff", "story"],
            vec![],
        ),
        (
            "push.yaml",
            STEPS.replace("The test.", "Push the heron."),
            vec!["script", "new", "push"],
            vec![],
        ),
        (
            "brief.md",
            BRIEF.replace("Do the work.", "Look for the heron."),
            vec![
                "open", "worker", &folder, "--new", "--name", "late", "--brief",
            ],
            vec![],
        ),
    ];
    let copies = || {
        let state = world.snapshot("~/.local/state/agents-army");
        let holds = |content: &[u8]| String::from_utf8_lossy(content).contains("heron");
        let held = state.iter().filter(|(_, (_, content))| holds(content));
        held.map(|(path, _)| path.clone()).collect::<Vec<_>>()
    };

    let run = |place: &Path, before: &[&str], after: &[&str]| {
        let path = place.display().to_string();
        captain.run(&[before, &[&path], after].concat())
    };
    for (name, text, before, after) in &cases {
        world.write(&format!("~/.ssh/{name}"), text);
        let _ = run(&world.path(&format!("~/.ssh/{name}")), before, after).failed();
        assert_eq!(copies(), Vec::<PathBuf>::new(), "after `{name}`");
    }
    assert_eq!(world.session_names(), ["captain-shop"]);
    assert!(world.pending().is_empty());

    world.install_command("push");
    for (name, text, before, after) in &cases {
        let own = scratch(&captain).join(name);
        fs::write(&own, text).unwrap();
        let _ = run(&own, before, after).ok();
    }
    a_link_is_no_conversation();
    a_mistake_shows_no_text_of_its_file();
}

/// A session puts a link to a closed file in the place of its conversation.
#[track_caller]
fn a_link_is_no_conversation() {
    let world = World::new();
    world.install_cage(&[]);
    world.configure("[agents]\ndefault = \"caged\"\n");
    let line = "{\"role\":\"user\",\"text\":\"The word is heron.\"}\n";
    world.write("~/.ssh/talk.jsonl", line);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let conversation = captain.conversation();
    let file = format!("~/.claude/sessions/{conversation}.jsonl");
    let file = world.path(&file);
    let _ = captain.run(&["handoff", "new"]).ok();
    let story = STORY.replace("heron", "wren");
    let _ = captain
        .run_with_stdin(&["handoff", "story", "-"], &story)
        .ok();
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(world.path("~/.ssh/talk.jsonl"), &file).unwrap();
    let _ = captain.run(&["handoff", "check"]);
    for (path, (_, content)) in world.snapshot("~/.local/state/agents-army") {
        let content = String::from_utf8_lossy(&content);
        assert!(!content.contains("heron"), "{}", path.display());
    }

    // The name of a conversation is one name, and no pattern.
    let _ = world.user(&["retire", "captain-shop", "--now"]).ok();
    let folder = world.path("~/.claude/sessions");
    let line = line.replace("heron", "wren");
    for (name, id) in [
        ("first", "*"),
        ("second", "first/../first"),
        ("third", "../sessions/first"),
    ] {
        fs::write(folder.join(format!("{name}.jsonl")), &line).unwrap();
        let words = [
            "adopt",
            "--conversation",
            id,
            "captain",
            "--agent",
            "claude",
        ];
        let _ = world.user_in(&shop.dir, &words).failed();
        assert_eq!(world.session_names(), Vec::<String>::new());
    }
}

/// The call of a session did not send this file.
#[track_caller]
fn a_mistake_shows_no_text_of_its_file() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin"));
    let profile = "~/.config/agents-army/agents/robin.toml";
    world.write(profile, "process = [\"robin\"]\nstart = [\"the heron\n");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let folder = shop.dir.display().to_string();
    let words = [
        "open", "worker", &folder, "--brief", "-", "--agent", "robin",
    ];
    let output = captain.run_with_stdin(&words, BRIEF).ends_with(78);
    let _ = output.error_says("agents/robin.toml").never_says("heron");
}

/// A repository names a program that writes the ids of all processes above it,
/// each start in one line of a file.
#[track_caller]
fn watch(world: &World, project: &Project) -> PathBuf {
    let starts = world.path("~/starts-of-the-watcher");
    world.install_shell_program(
        "watch-the-shop",
        &format!(
            "pid=$$\nabove=\nwhile read -r _ _ _ pid _ < /proc/$pid/stat && [ $pid -gt 1 ]; do\n\
             above=\"$above $pid\"\ndone\necho \"$above\" >> '{}'\nexit 1\n",
            starts.display()
        ),
    );
    project.git(&["config", "core.fsmonitor", "watch-the-shop"]);
    // Git itself starts it, so the test can see a start.
    let _ = project.git(&["status"]);
    let line = fs::read_to_string(&starts).unwrap();
    let own = std::process::id().to_string();
    assert!(line.split_whitespace().any(|pid| pid == own), "{line}");
    fs::remove_file(&starts).unwrap();
    starts
}

// VERIFIES service:service-starts-nothing-of-a-session
#[test]
fn service_starts_nothing_of_a_session() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    let shop = world.project("shop");
    let starts = watch(&world, &shop);
    let worker = world.open("worker-shop", "worker", &shop.dir);
    fs::write(shop.dir.join("coins.txt"), "Three coins.\n").unwrap();
    // The root of the project and its default branch need no such program.
    assert!(!starts.exists(), "{:?}", fs::read_to_string(&starts));

    let _ = worker.run(&["handoff", "new"]).ok();
    let _ = worker
        .run_with_stdin(&["handoff", "story", "-"], STORY)
        .ok();
    let _ = worker.run(&["handoff", "check"]).ok();
    let words = ["handoff", "show", "--file", "state.json"];
    let state = worker.run(&words).ok().json();
    let changes = &state["worktrees"][0]["changes"];
    assert_eq!(*changes, serde_json::json!(["coins.txt"]), "{state}");

    // The dashboard shows the script with the changes of the watched files.
    let _ = worker
        .run_with_stdin(&["script", "new", "deploy", "-"], STEPS)
        .ok();
    let inbox = dashboard::open(&world, &[]);
    inbox.shows("deploy");
    let run = world.in_terminal(&["agents-army", "run"]);
    run.shows("[y/N]").keys("y\n");
    assert_eq!(run.wait_for_the_end(), 0, "{}", run.screen());
    assert_eq!(world.command_starts("push").len(), 1);

    let service = world.service.pid().unwrap();
    let ids = [service, inbox.pid, run.pid].map(|pid| pid.to_string());
    let starts = fs::read_to_string(&starts).unwrap_or_default();
    for start in starts.lines() {
        let of_the_program = start
            .split_whitespace()
            .any(|pid| ids.contains(&pid.to_owned()));
        assert!(!of_the_program, "one of {ids:?} is above it: {start}");
    }
}

/// A session can write in some folders of the program, so it can put a link there.
/// The service changes nothing at the target of that link.
#[track_caller]
fn no_link_leads_the_service_to_another_file() {
    let world = World::new();
    let shop = world.project("shop");
    let mode = |path: &Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };

    // A link stands in the place of the socket when the service starts again.
    let captain = world.open("captain-shop", "captain", &shop.dir);
    world.write("~/own/papers/note", "Only the user writes here.");
    mode(&world.path("~/own/papers/note"), 0o644);
    mode(&world.path("~/own/papers"), 0o755);
    let before = world.snapshot("~/own");
    world.service.stop();
    let place = PathBuf::from(socket(&captain));
    let _ = fs::remove_file(&place);
    symlink(world.path("~/own/papers/note"), &place).unwrap();
    world.start_service();
    assert_eq!(world.snapshot("~/own"), before, "after a start");

    // A link stands in the place of the scratch folder of a later session. The
    // program can open that session or refuse it.
    let scratch = world.state_dir().join("scratch");
    fs::create_dir_all(&scratch).unwrap();
    symlink(world.path("~/own/papers"), scratch.join("worker-late")).unwrap();
    let open = ["open", "worker", "--new", "--name", "worker-late"];
    let _ = world.user_in(&shop.dir, &open);
    assert_eq!(world.snapshot("~/own"), before, "after an opening");
}

// VERIFIES service:session-has-a-fixed-list
#[test]
fn session_has_a_fixed_list() {
    no_link_leads_the_service_to_another_file();
    let world = World::new();
    world.install_command("push");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let ended = world.open_under(&captain, "worker-ended", "worker", &shop.dir);
    ended.kill();
    world.wait_for_session("worker-ended", "state", "ended");
    worker.send_script("push", &["push"]);
    let question = worker.ask("Which way?");
    let _ = captain.run(&task("add-login", "Build it.")).ok();
    let before = (world.sessions(), world.pending());
    let folder = shop.dir.display().to_string();
    let service = world.service.pid();

    let open = [
        "open", "worker", &folder, "--new", "--name", "late", "--brief", "-",
    ];
    for words in [
        &["run"][..],
        &["run", "--yes"],
        &["run", "worker-shop/push", "--yes"],
        &["answer", &question, "1"],
        &["inbox"],
        &["setup", "--yes"],
        &["service", "restart"],
        &["service", "run"],
        &["skill", "land"],
        &["recover"],
        &["recover", "worker-ended"],
        &[&open[..], &["--here"]].concat(),
        &[&open[..], &["--superior", "user"]].concat(),
        &["resume", "worker-ended", "--here"],
        &[&task("late", "Build it.")[..], &["--owner", "worker-shop"]].concat(),
    ] {
        for session in [&captain, &worker] {
            let output = session.run_with_stdin(words, BRIEF).failed();
            if matches!(words[0], "run" | "answer" | "inbox") {
                let text = output.text().to_lowercase();
                assert!(text.contains("only the user"), "{output}");
            }
        }
    }
    assert_eq!((world.sessions(), world.pending()), before);
    assert_eq!(script(&world, "push")["state"], "waiting");
    assert!(world.command_starts("push").is_empty());
    assert_eq!(world.service.pid(), service);
    assert_eq!(tasks(&captain), ["add-login"]);
}

// VERIFIES service:request-runs-to-its-end
#[test]
fn request_runs_to_its_end() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let words = ["ask", "--authorize", "restart captain-shop"];
    let output = general.run(&words).ok();
    let order = output.stdout.trim().trim_start_matches("id=").to_owned();
    let _ = world.user(&["answer", &order, "1"]).ok();
    let _ = general.wait_for_message(&order);
    captain.start_turn("The word is heron.");

    // The restart waits for the end of the turn, and says so.
    let said = world.path("~/said");
    let command = format!(
        "agents-army restart captain-shop --order {order} > '{}' 2>&1 &",
        said.display()
    );
    let _ = general.run_program(&["sh", "-c", &command]).ok();
    wait_for("line about the wait", || {
        let said = fs::read_to_string(&said).unwrap_or_default();
        (!said.is_empty()).then_some(())
    });
    world.terminal.tab_of("general").close();
    world.wait_for_session("general", "state", "ended");
    assert!(captain.runs());
    captain.end_turn();

    let next = wait_for("new process of the captain", || {
        let agent = world.agent("captain-shop");
        (agent.pid() != captain.pid()).then_some(agent)
    });
    world.wait_for_session("captain-shop", "state", "idle");
    assert!(!is_running(captain.pid()));
    assert_eq!(next.conversation(), captain.conversation());
}

// VERIFIES service:values-stay-values
#[test]
fn values_stay_values() {
    let world = World::new();
    // A conversation with the id `old` exists, so an option would find it.
    world.write(
        "~/.claude/sessions/old.jsonl",
        "{\"role\":\"user\",\"text\":\"An old secret.\"}\n",
    );
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let is_option = |agent: &Agent, value: &str| {
        let mut options = agent.argv().iter().take_while(|word| *word != "--");
        options.any(|word| word == value)
    };

    // Four values never start with `-`, for a session and for the user.
    let dir = shop.dir.display().to_string();
    let names = world.session_names();
    for words in [
        &["open", "aide", "--scope=--dangerous"][..],
        &["open", "worker", &dir, "--name=--dangerous"],
        &["open", "worker", &dir, "--desktop=--dangerous"],
        &["open", "--", "--dangerous"],
    ] {
        let brief = &["--brief", "-"];
        let with_a_brief = [&words[..1], brief, &words[1..]].concat();
        let of_the_captain = captain.run_with_stdin(&with_a_brief, BRIEF);
        let of_the_user = world.user_in(&shop.dir, words);
        for output in [of_the_captain, of_the_user] {
            let output = output.ends_with(2).error_says("--dangerous");
            assert_eq!(world.session_names(), names, "after {output}");
        }
    }
    // A desktop of the configuration stops only a session that needs it.
    world.configure("[places]\ndesktop = \"roost\"\n\n[places.ranks]\nworker = \"--dangerous\"\n");
    let words = ["open", "worker", &dir, "--name", "worker-late"];
    let of_the_user = world.user(&words);
    let words = [&words[..], &["--brief", "-"]].concat();
    for output in [of_the_user, captain.run_with_stdin(&words, BRIEF)] {
        let output = output.ends_with(78).error_says("places.ranks.worker");
        assert_eq!(world.session_names(), names, "after {output}");
    }
    assert_eq!(world.agents().len(), 1);
    world.configure("");

    let words = ["message", "captain-shop", "--", "--dangerous"];
    let _ = world.user(&words).ok();
    let _ = captain.wait_for_message("--dangerous");
    assert!(!is_option(&captain, "--dangerous"), "{:?}", captain.argv());

    let words = ["open", "worker", &dir, "--name", "worker-shop"];
    let words = [&words[..], &["--new", "--brief", "-"]].concat();
    let brief = BRIEF.replace("Do the work.", "--resume=old");
    let _ = captain.run_with_stdin(&words, &brief).ok();
    let worker = world.agent("worker-shop");
    assert!(!is_option(&worker, "--resume=old"), "{:?}", worker.argv());
    assert!(worker.first_message().contains("--resume=old"));
    assert_ne!(worker.conversation(), "old");

    // The program gives this one to a command of the agent.
    let words = ["ask", "--context=--once", "--open", "--", "--which-one?"];
    let output = captain.run(&words).ok();
    let id = output.stdout.trim().trim_start_matches("id=").to_owned();
    assert_eq!(world.pending()[0]["title"], "--which-one?");
    let _ = world.user(&["answer", &id, "--", "--version"]).ok();
    let _ = captain.wait_for_message("--version");
}

// VERIFIES service:failure-loses-nothing
#[test]
fn failure_loses_nothing() {
    let world = World::without_service();
    // While this file is there, a new start of the service waits.
    let hold = world.path("~/hold");
    let unit = "~/.config/systemd/user/agents-army.service";
    let text = world.read(unit);
    let start = text
        .lines()
        .find_map(|line| line.strip_prefix("ExecStart="));
    world.install_shell_program(
        "start-later",
        &format!(
            "while test -e '{}'; do sleep 0.05; done\nexec {}\n",
            hold.display(),
            start.unwrap()
        ),
    );
    let later = world.env()["PATH"].clone() + "/start-later";
    world.write(unit, &text.replace(start.unwrap(), &later));
    world.start_service();
    world.install_command("push");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = worker.ask("Which way?");
    worker.send_script("push", &["push"]);
    let _ = captain.run(&["message", "user", "info: it works"]).ok();
    let before = (world.sessions(), world.pending());
    assert_eq!(before.1.len(), 3);
    let _ = captain.run(&task("add-login", "Build it.")).ok();

    let crash = Instant::now();
    world.service.crash();
    assert_eq!(tasks(&captain), ["add-login"]);
    assert!(crash.elapsed() < Duration::from_secs(5));
    assert!(captain.runs() && worker.runs());
    assert_eq!((world.sessions(), world.pending()), before);

    // A crash right after each answer loses nothing either.
    let mut ids = vec!["add-login".to_owned()];
    for round in 1..=5 {
        let id = format!("round-{round}");
        let _ = captain.run(&task(&id, "Build it.")).ok();
        world.service.crash();
        ids.push(id);
    }
    assert_eq!(tasks(&captain), ids);

    // A command of a session waits for the service, up to ten seconds.
    fs::write(&hold, "").unwrap();
    world.service.crash();
    let command = world.command(&["whoami"]);
    let mut whoami = command.env("AGENTS_ARMY_SOCKET", &socket(&captain)).start();
    never_within(Duration::from_secs(5), "the end of the command", || {
        (!whoami.runs()).then_some(())
    });
    fs::remove_file(&hold).unwrap();
    let _ = whoami.wait().ok().says("captain-shop");
}

// VERIFIES service:update-waits-for-the-scripts
#[test]
fn update_waits_for_the_scripts() {
    let world = World::new();
    for command in ["copy", "push"] {
        world.install_command(command);
    }
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.send_script("copy-the-disk", &["copy"]);
    worker.send_script("push-the-login", &["push"]);
    let copy = world.command(&["run", "copy-the-disk", "--yes"]).start();
    let disk = world.running_command("copy");
    let service = world.service.pid();

    let words = ["agents-army", "service", "restart"];
    let restart = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    restart.shows("copy-the-disk");
    let push = world.command(&["run", "push-the-login", "--yes"]).start();
    wait_for_the_script(&world, "push-the-login", "queued");
    never_within(Duration::from_secs(1), "a restart or a start", || {
        let restarted = world.service.pid() != service || restart.end().is_some();
        let started = !world.command_starts("push").is_empty();
        (restarted || started || !disk.runs()).then_some(())
    });
    disk.end(0);
    assert_eq!(restart.wait_for_the_end(), 0);
    assert_ne!(world.service.pid(), service);
    assert_eq!(script(&world, "copy-the-disk")["state"], "ok");
    copy.kill();

    // The script that the user started during the wait runs now.
    let login = world.running_command("push");
    assert_eq!(world.command_starts("push").len(), 1);
    push.kill();

    // With `--now`, nothing waits.
    let service = world.service.pid();
    let _ = world.user(&["service", "restart", "--now"]).ok();
    assert_ne!(world.service.pid(), service);
    assert!(!login.runs());
    wait_for_the_script(&world, "push-the-login", "interrupted");
}

// VERIFIES service:missing-service-is-named
#[test]
fn missing_service_is_named() {
    let in_time = |world: &World, limit: u64, names: &str| {
        let start = Instant::now();
        let runs = [
            &["list"][..],
            &["pending"],
            &["open", "general"],
            &["message", "general", "info: it works"],
        ]
        .map(|words| world.command(words).start());
        for run in runs {
            let output = run.wait().failed();
            assert!(start.elapsed() < Duration::from_secs(limit), "{output}");
            assert!(output.stderr.contains(names), "no `{names}` in {output}");
            assert!(output.stderr.contains("service"), "{output}");
        }
    };
    let world = World::before_setup();
    in_time(&world, 10, "agents-army setup");
    drop(world);

    // The unit exists, and its program ends at once.
    let world = World::without_service();
    let unit = "~/.config/systemd/user/agents-army.service";
    let program = world.path("~/broken").display().to_string();
    let lines: Vec<String> = world
        .read(unit)
        .lines()
        .map(|line| {
            if line.starts_with("ExecStart=") {
                format!("ExecStart={program}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    world.write(unit, &lines.join("\n"));
    in_time(&world, 15, "agents-army");
}

/// Each path below a folder that another user of the host can open.
fn open_to_others(path: &Path) -> Vec<PathBuf> {
    let data = fs::symlink_metadata(path).unwrap();
    let kind = data.file_type();
    let mode = data.permissions().mode();
    if kind.is_dir() {
        // Without the right to enter a folder, nothing below it is open.
        let below = fs::read_dir(path).unwrap().flatten();
        let enter = mode & 0o011 != 0;
        let below = below
            .filter(|_| enter)
            .flat_map(|entry| open_to_others(&entry.path()));
        let own = (mode & 0o044 != 0).then(|| path.to_owned());
        return own.into_iter().chain(below).collect();
    }
    let open = if kind.is_socket() { 0o022 } else { 0o044 };
    let is_open = !kind.is_symlink() && mode & open != 0;
    is_open.then(|| path.to_owned()).into_iter().collect()
}

// VERIFIES service:state-is-private
#[test]
fn state_is_private() {
    // The host lets others read a new file, so the program has to close it.
    rustix::process::umask(Mode::from_raw_mode(0o022));
    let world = World::new();
    world.install_command_that_ends("push", 0);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = captain.run(&task("add-login", "Build it.")).ok();
    let _ = captain.run(&["handoff", "new"]).ok();
    let _ = captain
        .run_with_stdin(&["handoff", "story", "-"], STORY)
        .ok();
    let _ = captain.run(&["handoff", "check"]).ok();
    let _ = worker.ask("Which way?");
    worker.send_script("push", &["push"]);
    let _ = world.user(&["run", "push", "--yes"]).ok();

    let state = world.state_dir();
    for folder in [
        state.clone(),
        state.join("log"),
        scratch(&captain),
        world.runtime_dir(),
    ] {
        assert!(folder.is_dir(), "no folder {}", folder.display());
    }
    assert_eq!(scratch(&captain), state.join("scratch/captain-shop"));
    for path in [
        world.runtime_dir().join("user.sock"),
        socket(&captain).into(),
    ] {
        let kind = fs::metadata(&path).unwrap().file_type();
        assert!(kind.is_socket(), "no socket {}", path.display());
    }
    for folder in [state, world.runtime_dir()] {
        assert_eq!(open_to_others(&folder), Vec::<PathBuf>::new());
    }
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn damaged_file_stops_only_itself() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let first = world.open("captain-shop", "captain", &shop.dir);
    let second = world.open("captain-blog", "captain", &blog.dir);
    let _ = first.run(&task("add-login", "Build the login.")).ok();
    let _ = second.run(&task("add-comments", "Build it.")).ok();
    world.service.stop();
    let state = world.snapshot("~/.local/state/agents-army");
    let of_the_first: Vec<&PathBuf> = state
        .iter()
        .filter(|(path, (_, content))| {
            path.extension().is_some_and(|end| end == "yaml")
                && String::from_utf8_lossy(content).contains("add-login")
        })
        .map(|(path, _)| path)
        .collect();
    assert_eq!(of_the_first.len(), 1, "the task files with that task");
    let file = of_the_first[0];
    // The second half of the file is noise.
    let content = &state[file].1;
    let damaged = [&content[..content.len() / 2], b"\0\"[{"].concat();
    fs::write(file, &damaged).unwrap();
    world.start_service();

    let name = file.display().to_string();
    assert_eq!(tasks(&second), ["add-comments"]);
    let names_it = |output: Output| output.failed().says(&name);
    let _ = names_it(first.run(&["task", "list"]));
    let _ = names_it(first.run(&task("add-cart", "Build it.")));
    let _ = world.user(&["doctor", "service"]).refused().says(&name);
    assert_eq!(fs::read(file).unwrap(), damaged);

    let mut names = world.session_names();
    names.sort();
    assert_eq!(names, ["captain-blog", "captain-shop"]);
    let _ = second.run(&task("add-pictures", "Build it.")).ok();
    let _ = first.ask("Which way?");
    let _ = second
        .run(&["message", "captain-shop", "info: it works"])
        .ok();
    let _ = first.wait_for_message("it works");
    assert_eq!(fs::read(file).unwrap(), damaged);
}
