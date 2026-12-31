//! The rules of `docs/specs/SPEC-service.md`.

use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use rustix::fs::Mode;
use rustix::process::Signal;
use serde_json::{Value, json};

use crate::dashboard::{self, script, wait_for_the_script};
use crate::handoff;
use crate::places::{LATE, the_late_tab_comes};
use crate::program::log_lines;
use crate::soldiers;
use crate::support::{
    Agent, AgentProfile, BRIEF, Output, Project, Pty, Snapshot, UserRun, WIDE, Way, World, family,
    is_running, never_within, processes, signal, wait_for,
};

const STORY: &str = "## Goal\n\nThe login works.\n\n## Done\n\nThe form.\n\n\
    ## Findings\n\nThe word is heron.\n\n\
    ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n\
    ## Words of the user\n\nNone\n";
const STATE: &str = "~/.local/state/agents-army";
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

/// The ids of the tasks of a soldier.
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

#[track_caller]
fn only_the_socket_tells_who_calls(world: &World, dir: &Path, soldiers: [&Agent; 3]) {
    let [general, captain, worker] = soldiers;
    let without = ["env", "-u", "AGENTS_ARMY_SOCKET", "agents-army", "whoami"];
    let _ = worker.run_program(&without).failed();
    assert!(captain.runs());
    assert_eq!(world.soldier("captain-shop")["state"], "idle");

    // Only the socket counts, wherever the request comes from.
    let from_the_user = |words: &[&str]| {
        let command = world.command(words).dir(dir);
        command
            .env("AGENTS_ARMY_SOCKET", &socket(worker))
            .env("AGENTS_ARMY_SCRATCH", &scratch(general).to_string_lossy())
            .run()
    };
    let me = from_the_user(&["whoami", "--json"]).ok().json();
    assert_eq!(me["soldier"]["name"], "worker-shop");
    let question = captain.ask("Which way?");
    let _ = from_the_user(&["answer", &question, "1"]).refused();
    assert_eq!(world.pending()[0]["box"], "inbox");
}

// VERIFIES service:soldier-is-known-by-its-socket
#[test]
fn each_soldier_has_a_socket_of_its_own() {
    let world = World::new();
    let (shop, general, captain, worker) = each_socket_belongs_to_one_soldier(&world);
    only_the_socket_tells_who_calls(&world, &shop.dir, [&general, &captain, &worker]);
}

#[track_caller]
fn each_socket_belongs_to_one_soldier(world: &World) -> (Project, Agent, Agent, Agent) {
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
        let own = world.runtime_dir().join("soldiers").join(name).join("sock");
        assert_eq!(socket(agent), own.display().to_string());
        let me = agent.run(&["whoami", "--json"]).ok().json();
        assert_eq!(me["soldier"]["name"], name);
    }

    // The sandbox opens only the socket of its soldier.
    let user = world.runtime_dir().join("user.sock").display().to_string();
    let _ = worker.run_program(&["test", "-e", &socket(&worker)]).ok();
    for closed in [&socket(&general), &socket(&captain), &user] {
        let _ = worker.run_program(&["test", "-e", closed]).failed();
    }
    (shop, general, captain, worker)
}

// VERIFIES service:soldier-is-known-by-its-socket
#[test]
#[ignore = "A soldier is known by its own socket: needs `agents-army retire`"]
fn soldier_is_known_by_its_socket() {
    let world = World::new();
    let (shop, general, captain, worker) = each_socket_belongs_to_one_soldier(&world);
    // A request that names a closed socket reaches nobody, so its error is the one of
    // a missing service. Each request waits for the service, so all of them run at once.
    let missing = "agents-army doctor service";
    let user = world.runtime_dir().join("user.sock").display().to_string();
    let requests = [socket(&general), socket(&captain), user].map(|closed| {
        let variable = format!("AGENTS_ARMY_SOCKET={closed}");
        let retire = ["agents-army", "retire", "captain-shop", "--now"];
        worker.start_program(&[&["env", &variable][..], &retire].concat())
    });
    for request in requests {
        let _ = request.wait().refused().error_says(missing);
    }
    // Through its own socket, the same request reaches the service, which refuses it.
    let own = worker.run(&["retire", "captain-shop", "--now"]);
    let _ = own.refused().never_says(missing);
    only_the_socket_tells_who_calls(&world, &shop.dir, [&general, &captain, &worker]);
}

/// The name of a file, its text, and the words before and after its path.
type Reading<'a> = (&'a str, String, Vec<&'a str>, Vec<&'a str>);

/// No command reads the files in `~/.ssh`, and each one reads those of the caller.
#[track_caller]
fn only_a_file_of_the_caller_is_read(world: &World, captain: &Agent, cases: &[Reading<'_>]) {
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
    for (name, text, before, after) in cases {
        world.write(&format!("~/.ssh/{name}"), text);
        let _ = run(&world.path(&format!("~/.ssh/{name}")), before, after).failed();
        assert_eq!(copies(), Vec::<PathBuf>::new(), "after `{name}`");
    }
    assert_eq!(world.soldier_names(), ["captain-shop"]);
    assert!(world.pending().is_empty());

    world.install_command("push");
    for (name, text, before, after) in cases {
        let own = scratch(captain).join(name);
        fs::write(&own, text).unwrap();
        let _ = run(&own, before, after).ok();
    }
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_brief_is_read_as_the_caller() {
    let world = World::new();
    world.install_cage(&[]);
    world.configure("[agents]\ndefault = \"caged\"\n");
    // The sandbox closes only a folder that is there at the start.
    world.write("~/.ssh/config", "");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let folder = shop.dir.display().to_string();
    let words = vec![
        "open", "worker", &folder, "--new", "--name", "late", "--brief",
    ];
    let text = BRIEF.replace("Do the work.", "Look for the heron.");
    only_a_file_of_the_caller_is_read(&world, &captain, &[("brief.md", text, words, vec![])]);
    a_mistake_shows_no_text_of_its_file();
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
#[ignore = "A file is read with the access of the caller: needs `agents-army retire`, `agents-army adopt`, `agents-army handoff`, and `agents-army script`"]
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
    let cases: [Reading<'_>; 4] = [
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
    only_a_file_of_the_caller_is_read(&world, &captain, &cases);
    a_link_is_no_conversation();
    a_mistake_shows_no_text_of_its_file();
}

/// A soldier puts a link to a closed file in the place of its conversation.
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
        assert_eq!(world.soldier_names(), Vec::<String>::new());
    }
}

/// The call of a soldier did not send this file.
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

// VERIFIES service:service-starts-nothing-of-a-soldier
#[test]
#[ignore = "The service starts nothing that a soldier gives: needs `agents-army handoff`, the dashboard, `agents-army script`, and `agents-army run`"]
fn service_starts_nothing_of_a_soldier() {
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

/// A soldier can write in some folders of the program, so it can put a link there.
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

    // A link stands in the place of the scratch folder of a later soldier. The
    // program can open that soldier or refuse it.
    let scratch = world.state_dir().join("scratch");
    fs::create_dir_all(&scratch).unwrap();
    symlink(world.path("~/own/papers"), scratch.join("worker-late")).unwrap();
    let open = ["open", "worker", "--new", "--name", "worker-late"];
    let _ = world.user_in(&shop.dir, &open);
    assert_eq!(world.snapshot("~/own"), before, "after an opening");
}

#[track_caller]
fn half_a_request_stops_nobody(world: &World, captain: &Agent, worker: &Agent) {
    let before = (world.soldiers(), world.pending());
    let service = world.service.pid();
    // One caller sends half a request, and holds its connection open.
    let user = world.runtime_dir().join("user.sock");
    let halves = [PathBuf::from(socket(worker)), user].map(|socket| {
        let mut half = UnixStream::connect(socket).unwrap();
        half.write_all(b"{").unwrap();
        half
    });
    for soldier in [captain, worker] {
        let start = Instant::now();
        let _ = soldier.run(&["whoami"]).ok();
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    assert_eq!((world.soldiers(), world.pending()), before);
    assert_eq!(world.service.pid(), service);
    drop(halves);
    let _ = worker.run(&["whoami"]).ok();
    assert_eq!(world.service.pid(), service);
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn no_soldier_uses_a_command_of_the_user() {
    no_link_leads_the_service_to_another_file();
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let question = worker.ask("Which way?");
    let _ = captain.run(&task("add-login", "Build it.")).ok();
    let before = (world.soldiers(), world.pending());
    let folder = shop.dir.display().to_string();
    let service = world.service.pid();
    let open = [
        "open", "worker", &folder, "--new", "--name", "late", "--brief", "-",
    ];
    for soldier in [&captain, &worker] {
        let output = soldier.run(&["answer", &question, "1"]).refused();
        let text = output.text().to_lowercase();
        assert!(text.contains("only the user"), "{output}");
        for words in [
            &["service", "run"][..],
            &[&open[..], &["--here"]].concat(),
            &[&open[..], &["--superior", "user"]].concat(),
            &[&task("late", "Build it.")[..], &["--owner", "worker-shop"]].concat(),
        ] {
            let _ = soldier.run_with_stdin(words, BRIEF).failed();
        }
    }
    assert_eq!((world.soldiers(), world.pending()), before);
    assert_eq!(world.service.pid(), service);
    assert_eq!(tasks(&captain), ["add-login"]);
    half_a_request_stops_nobody(&world, &captain, &worker);
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
#[ignore = "A soldier has a fixed list of commands: needs `agents-army resume`, `agents-army handoff`, `agents-army recover`, the dashboard, `agents-army script`, `agents-army run`, `agents-army service restart`, `agents-army setup`, and `agents-army skill`"]
fn soldier_has_a_fixed_list() {
    no_link_leads_the_service_to_another_file();
    let world = World::new();
    world.install_command("push");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let ended = world.open_under(&captain, "worker-ended", "worker", &shop.dir);
    ended.kill();
    world.wait_for_soldier("worker-ended", "state", "ended");
    worker.send_script("push", &["push"]);
    let question = worker.ask("Which way?");
    let _ = captain.run(&task("add-login", "Build it.")).ok();
    let before = (world.soldiers(), world.pending());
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
        &["inbox", &question],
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
        for soldier in [&captain, &worker] {
            let output = soldier.run_with_stdin(words, BRIEF).failed();
            if matches!(words[0], "run" | "answer" | "inbox") {
                let text = output.text().to_lowercase();
                assert!(text.contains("only the user"), "{output}");
            }
        }
    }
    assert_eq!((world.soldiers(), world.pending()), before);
    assert_eq!(script(&world, "push")["state"], "waiting");
    assert!(world.command_starts("push").is_empty());
    assert_eq!(world.service.pid(), service);
    assert_eq!(tasks(&captain), ["add-login"]);

    half_a_request_stops_nobody(&world, &captain, &worker);
    a_limit_stops_only_its_caller(&world, &captain, &worker);
}

/// At each limit, only the caller gets the error. Another soldier and the user
/// still get their answers, and the service runs on.
#[track_caller]
fn a_limit_stops_only_its_caller(world: &World, captain: &Agent, worker: &Agent) {
    let service = world.service.pid();
    let others_work = |what: &str| {
        let start = Instant::now();
        let _ = captain.run(&["whoami"]).ok();
        let _ = world.user(&["list"]).ok();
        assert!(start.elapsed() < Duration::from_secs(10), "after {what}");
        assert_eq!(world.service.pid(), service, "after {what}");
    };

    // One byte more than the largest request.
    let large = PathBuf::from(worker.env("AGENTS_ARMY_SCRATCH").unwrap()).join("large");
    let file = fs::File::create(&large).unwrap();
    file.set_len(16 * 1024 * 1024 + 1).unwrap();
    let _ = worker.run(&["handoff", "new"]).ok();
    let words = ["handoff", "add", large.to_str().unwrap(), "--shows", "Why."];
    let refusal = worker.run(&words).refused();
    let _ = refusal.error_says("16 MiB").error_says("story");
    others_work("a large request");
    fs::remove_file(&large).unwrap();

    let list = |count: usize| [&["task", "list"][..], &["--status", "todo"].repeat(count)].concat();
    let _ = captain.run(&list(120)).ok();
    let _ = captain.run(&list(130)).ends_with(2);
    others_work("a request with many arguments");

    // The caller holds every connection of its soldier, and half a request in each.
    let held: Vec<UnixStream> = (0..32)
        .map(|_| {
            let mut half = UnixStream::connect(socket(worker)).unwrap();
            half.write_all(b"{").unwrap();
            half
        })
        .collect();
    let _ = worker.run(&["whoami"]).refused();
    let _ = worker.run_with_stdin(&["event", "turn_ended"], "{}").ok();
    others_work("many connections");

    // The service closes each of them, because no request arrived whole.
    for mut half in held {
        half.set_read_timeout(Some(Duration::from_secs(45)))
            .unwrap();
        let mut rest = Vec::new();
        let end = half.read_to_end(&mut rest);
        let closed = |kind| kind == ErrorKind::ConnectionReset;
        assert!(
            end.as_ref()
                .map_or_else(|error| closed(error.kind()), |_| true),
            "{end:?}"
        );
    }
    let _ = worker.run(&["whoami"]).ok();
    others_work("a request that did not arrive");
}

// VERIFIES service:request-runs-to-its-end
#[test]
#[ignore = "An accepted request runs to its end: needs `agents-army restart`"]
fn request_runs_to_its_end() {
    each_confirmed_request_runs();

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
    world.wait_for_soldier("general", "state", "ended");
    assert!(captain.runs());
    captain.end_turn();

    let next = wait_for("new process of the captain", || {
        let agent = world.agent("captain-shop");
        (agent.pid() != captain.pid()).then_some(agent)
    });
    world.wait_for_soldier("captain-shop", "state", "idle");
    assert!(!is_running(captain.pid()));
    assert_eq!(next.conversation(), captain.conversation());
}

/// The service hangs: it takes each connection, and does nothing.
#[track_caller]
pub fn hangs(world: &World) -> i32 {
    let pid = wait_for("process of the service", || world.service.pid());
    signal(pid, Signal::STOP);
    pid
}

/// The same service goes on.
#[track_caller]
pub fn goes_on(world: &World, pid: i32) {
    assert_eq!(world.service.pid(), Some(pid), "another service runs");
    signal(pid, Signal::CONT);
}

// VERIFIES service:request-runs-to-its-end
#[test]
fn only_a_confirmed_request_runs() {
    each_confirmed_request_runs();
}

#[track_caller]
fn each_confirmed_request_runs() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    a_request_of_a_hanging_service_changes_nothing(&world, &captain, &worker);

    // The service took this request, and its caller goes away before the answer.
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--new", "--name", "worker-first"];
    let open = world.command(&words).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    open.kill();
    opening.go_on();
    world.wait_for_soldier("worker-first", "state", "idle");
    assert!(world.agent("worker-first").runs());

    a_break_before_the_answer_is_named(&world, &captain, &shop);
}

/// A command ended at its limit, and another one by Ctrl-C. The service goes on
/// later, and does nothing of both.
#[track_caller]
fn a_request_of_a_hanging_service_changes_nothing(world: &World, captain: &Agent, worker: &Agent) {
    let order = "order: the bell is red";
    let names = world.soldier_names();
    let service = hangs(world);
    let start = Instant::now();
    let send = captain.start(&["message", "worker-shop", order], "");
    let add = captain.start(&task("add-login", "Build it."), "");
    let open = world.command(&["open", "general"]).start();
    let words = ["agents-army", "message", "worker-shop", "info: the cup"];
    let stopped = world.in_terminal(&words);
    never_within(Duration::from_secs(2), "end of the command", || {
        stopped.end()
    });
    stopped.keys("\x03");
    assert_ne!(stopped.wait_for_the_end(), 0);
    for output in [send.wait(), add.wait(), open.wait()] {
        let output = output.failed();
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
    }
    goes_on(world, service);

    let _ = captain.run(&["message", "worker-shop", order]).ok();
    let _ = worker.wait_for_message(order);
    let count = |text: &str| {
        let context = worker.context();
        let texts = context.iter().filter(|entry| entry.role == "message");
        texts
            .map(|entry| entry.text.matches(text).count())
            .sum::<usize>()
    };
    never_within(Duration::from_secs(2), "work of an old request", || {
        let texts = (count("the bell is red"), count("the cup"));
        let is_old = texts != (1, 0) || world.soldier_names() != names;
        is_old.then_some(texts)
    });
    assert_eq!(tasks(captain), Vec::<String>::new());
}

/// The service ends after it took the request. The command cannot know the
/// result, says so, and does not ask the next service again.
#[track_caller]
fn a_break_before_the_answer_is_named(world: &World, captain: &Agent, shop: &Project) {
    let opening = world.hold_the_next_opening(true);
    let dir = shop.dir.display().to_string();
    let words = ["open", "worker", &dir, "--new", "--name", "worker-second"];
    let words = [&words[..], &["--brief", "-"]].concat();
    let open = captain.start(&words, BRIEF);
    opening.wait_until_it_starts();
    let agents = world.agents().len();
    world.service.crash();
    let output = open.wait().refused().error_says("result");
    let error = output.stderr.to_lowercase();
    assert!(!error.contains("nothing happened"), "{output}");
    assert!(output.stdout.is_empty(), "{output}");
    world.service.wait_until_ready();
    opening.go_on();
    never_within(Duration::from_secs(2), "a second opening", || {
        (world.agents().len() != agents).then_some(())
    });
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

    // Four values never start with `-`, for a soldier and for the user.
    let dir = shop.dir.display().to_string();
    let names = world.soldier_names();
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
            assert_eq!(world.soldier_names(), names, "after {output}");
        }
    }
    // A desktop of the configuration stops only a soldier that needs it.
    world.configure("[places]\ndesktop = \"roost\"\n\n[places.ranks]\nworker = \"--dangerous\"\n");
    let words = ["open", "worker", &dir, "--name", "worker-late"];
    let of_the_user = world.user(&words);
    let words = [&words[..], &["--brief", "-"]].concat();
    for output in [of_the_user, captain.run_with_stdin(&words, BRIEF)] {
        let output = output.ends_with(78).error_says("places.ranks.worker");
        assert_eq!(world.soldier_names(), names, "after {output}");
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
#[ignore = "A failure of the service loses nothing: needs `agents-army retire`, `agents-army script`, and `agents-army message user`"]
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
    let before = (world.soldiers(), world.pending());
    assert_eq!(before.1.len(), 3);
    let _ = captain.run(&task("add-login", "Build it.")).ok();

    let crash = Instant::now();
    world.service.crash();
    assert_eq!(tasks(&captain), ["add-login"]);
    assert!(crash.elapsed() < Duration::from_secs(5));
    assert!(captain.runs() && worker.runs());
    assert_eq!((world.soldiers(), world.pending()), before);

    // A crash right after each answer loses nothing either.
    let mut ids = vec!["add-login".to_owned()];
    for round in 1..=5 {
        let id = format!("round-{round}");
        let _ = captain.run(&task(&id, "Build it.")).ok();
        world.service.crash();
        ids.push(id);
    }
    assert_eq!(tasks(&captain), ids);

    // A command of a soldier waits for the service, up to ten seconds.
    fs::write(&hold, "").unwrap();
    world.service.crash();
    let command = world.command(&["whoami"]);
    let mut whoami = command.env("AGENTS_ARMY_SOCKET", &socket(&captain)).start();
    never_within(Duration::from_secs(5), "the end of the command", || {
        (!whoami.runs()).then_some(())
    });
    fs::remove_file(&hold).unwrap();
    let _ = whoami.wait().ok().says("captain-shop");

    each_session_outlives_the_service();
    a_session_opens_without_systemd_run();
}

// VERIFIES service:failure-loses-nothing
#[test]
fn an_agent_in_the_own_terminal_outlives_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let command = ["sh", "-c", "claude \"$@\"; exit 7", "claude"];
    world.enable_agent("claude", &command, "claude");
    let words = ["agents-army", "open", "worker", "--here", "--name"];
    let words = [&words[..], &["worker-here"]].concat();
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    let agent = world.agent_on(&terminal);
    world.wait_for_soldier("worker-here", "state", "idle");

    world.service.crash();
    world.service.wait_until_ready();
    never_within(Duration::from_secs(1), "end of the command", || {
        terminal.end()
    });
    assert!(agent.runs());
    let _ = agent.run(&["whoami"]).ok().says("worker-here");
    // The command ends with the code of the agent, and not with an error of its own.
    agent.end();
    assert_eq!(terminal.wait_for_the_end(), 7);
}

/// No terminal runs, so the opening starts one, and the service ends then.
#[track_caller]
fn each_session_outlives_the_service() {
    let world = World::new();
    world.each_session_is_a_program();
    let shop = world.project("shop");
    let blog = world.project("blog");
    assert!(world.terminal.sessions().is_empty());
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let beside = world.unsaved_text_beside("captain-shop", "buy red ink");
    // A session with no soldier: its captain retires, and the user goes on there.
    let _ = world.open("captain-blog", "captain", &blog.dir);
    let alone = world.unsaved_text_beside("captain-blog", "buy blue ink");
    let _ = world.user(&["retire", "captain-blog", "--now"]).ok();
    assert_eq!(world.terminal.sessions().len(), 2);
    let programs = || -> Vec<(String, Vec<i32>)> {
        let tabs = world.terminal.tabs().into_iter();
        tabs.map(|tab| (tab.id, tab.panes.iter().map(|pane| pane.pid).collect()))
            .collect()
    };
    let before = programs();
    let soldiers = world.soldiers();

    let restart = || {
        world.service.stop();
        world.start_service();
    };
    for (end, how) in [
        ("crash", None),
        ("restart", Some(&restart)),
        ("crash", None),
    ] {
        how.map_or_else(|| world.service.crash(), |restart| restart());
        assert_eq!(world.soldiers(), soldiers, "after a {end}");
        assert_eq!(programs(), before, "after a {end}");
        assert!(captain.runs() && worker.runs(), "after a {end}");
        assert!(beside.screen().contains("buy red ink"), "after a {end}");
        assert!(alone.screen().contains("buy blue ink"), "after a {end}");
    }
    // Nothing goes away while the service does not run either.
    world.service.stop();
    assert_eq!(programs(), before, "after a stop");
    assert!(captain.runs() && worker.runs(), "after a stop");
    world.start_service();
    captain.start_turn("The word is heron.");
    captain.end_turn();
    world.wait_for_soldier("captain-shop", "state", "idle");
}

#[track_caller]
fn a_session_opens_without_systemd_run() {
    let world = World::without_service();
    world.uninstall("systemd-run");
    world.start_service();
    world.each_session_is_a_program();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.terminal.tab_of("captain-shop");
    assert!(captain.runs());
}

// VERIFIES service:update-waits-for-the-scripts
#[test]
#[ignore = "An update waits for the running scripts: needs `agents-army script`, `agents-army run`, `agents-army service restart`, `agents-army handoff`, `agents-army refresh`, and the dashboard"]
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
    let words = ["agents-army", "run", "push-the-login", "--yes"];
    let push = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    wait_for_the_script(&world, "push-the-login", "queued");
    // The user sees why nothing starts, in both places.
    let inbox = dashboard::open(&world, &[]);
    for place in [&push, &inbox] {
        place.shows("new version").shows("copy-the-disk");
    }
    dashboard::end(&inbox);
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
    push.close();

    // With `--now`, nothing waits.
    let service = world.service.pid();
    let _ = world.user(&["service", "restart", "--now"]).ok();
    assert_ne!(world.service.pid(), service);
    assert!(!login.runs());
    wait_for_the_script(&world, "push-the-login", "interrupted");
    drop(world);
    a_started_change_ends_before_the_restart();
    a_script_restarts_no_service();
    a_stop_ends_only_the_scripts();
    a_restart_works_after_systemd_gave_up();
    a_restart_goes_on_after_a_failed_reset();
    another_version_names_the_restart();
}

/// Systemd refuses the reset, which a service that runs does not need.
#[track_caller]
fn a_restart_goes_on_after_a_failed_reset() {
    let world = World::new();
    let service = world.service.pid();
    let error = "Failed to reset failed state of unit agents-army.service.";
    world.service.refuses_a_reset(error);
    let _ = world.user(&["service", "restart"]).ok();
    let calls = world.systemctl_calls();
    let reset = |call: &Vec<String>| call.iter().any(|word| word == "reset-failed");
    assert!(calls.iter().any(reset), "{calls:?}");
    assert_ne!(world.service.pid(), service);
    let _ = world.user(&["list"]).ok();
}

/// The user installed another version, and the old service runs on. A `message
/// wait` that started before goes on with the new service, and names no restart.
#[track_caller]
fn another_version_names_the_restart() {
    let mut world = World::new();
    let hint = "agents-army service restart";
    let _ = world.user(&["list"]).ok().never_says(hint);
    let shop = world.project("shop");
    // A text reaches this agent only through the command that waits.
    world.install_agent(&AgentProfile::new("robin").way(Way::EventOrWait));
    let words = [
        "open",
        "worker",
        "--name",
        "worker-shop",
        "--agent",
        "robin",
    ];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let worker = world.agent("worker-shop");
    let wait = worker.start(&["message", "wait"], "");
    let goes_on = || {
        never_within(Duration::from_secs(1), "the end of the wait", || {
            wait.ended().then_some(())
        });
    };
    goes_on();
    let service = world.service.pid();
    world.link_to_another_version();
    let _ = world.user(&["list"]).says(hint);
    assert_eq!(world.service.pid(), service);
    let _ = world.user(&["service", "restart"]).ok();
    assert_ne!(world.service.pid(), service);
    let _ = world.user(&["list"]).ok().never_says(hint);
    goes_on();
    let words = ["message", "worker-shop", "info: the bell is red"];
    let _ = world.user(&words).ok();
    let _ = wait.wait().ok().says("the bell is red").never_says(hint);
}

/// `agents-army service restart` in a terminal, which waits for this script.
#[track_caller]
fn restart_behind(world: &World, slug: &str) -> Pty {
    let restart = world.in_terminal(&["agents-army", "service", "restart"]);
    restart.shows(slug);
    restart
}

/// The process of an agent is on its way when the last script ends. A refresh
/// before the end of its turn holds nothing.
#[track_caller]
fn a_started_change_ends_before_the_restart() {
    let world = World::new();
    world.install_command("copy");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let old = world.open("worker-next", "worker", &shop.dir);
    old.start_turn("Go on in a fresh context.");
    let _ = handoff::ready(&old, "refresh");
    let _ = old.run(&["refresh"]).ok();
    worker.send_script("copy-the-disk", &["copy"]);
    let copy = world.command(&["run", "copy-the-disk", "--yes"]).start();
    let disk = world.running_command("copy");

    let service = world.service.pid();
    let restart = restart_behind(&world, "copy-the-disk");
    let opens = |name: &str| {
        let words = ["open", "worker", "--new", "--name", name];
        world.command(&words).dir(&shop.dir).start()
    };
    let opening = world.hold_the_next_opening(true);
    let first = opens("worker-first");
    opening.wait_until_it_starts();
    disk.end(0);
    wait_for_the_script(&world, "copy-the-disk", "ok");
    let second = opens("worker-second");
    let runs = |name: &str| {
        let mut agents = world.agents().into_iter();
        agents.any(|agent| agent.soldier() == Some(name) && agent.runs())
    };
    never_within(Duration::from_secs(1), "a restart or an opening", || {
        let restarted = world.service.pid() != service || restart.end().is_some();
        (restarted || runs("worker-second")).then_some(())
    });
    opening.go_on();
    assert_eq!(restart.wait_for_the_end(), 0);
    assert_ne!(world.service.pid(), service);
    assert!(runs("worker-first"));
    world.wait_for_soldier("worker-first", "state", "idle");
    drop((copy, first, second));

    // The refresh goes on after the restart.
    assert!(old.runs());
    let _ = handoff::after_the_turn(&world, "worker-next", &old);
}

/// The restart would wait for the script that runs it, or end it.
#[track_caller]
fn a_script_restarts_no_service() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let service = world.service.pid();
    for (slug, more) in [("restart-it", &[][..]), ("restart-now", &["--now"])] {
        let words = [&["agents-army", "service", "restart"], more].concat();
        worker.send_script(slug, &words);
        let start = Instant::now();
        let _ = world.user(&["run", slug, "--yes"]).failed();
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "`{slug}` waited");
        let script = script(&world, slug);
        assert_eq!(script["state"], "failed", "{script}");
        let step = &script["steps"][0];
        assert_eq!(step["exit_code"], 1, "{script}");
        assert!(step["stderr"].as_str().unwrap().contains(slug), "{script}");
        assert_eq!(world.service.pid(), service, "after `{slug}`");
    }
    // The service still starts scripts.
    world.install_command_that_ends("tell", 0);
    worker.send_script("tell-it", &["tell"]);
    let _ = world.user(&["run", "tell-it", "--yes"]).ok();
}

/// The user stops the unit during a script, and later also during a restart.
#[track_caller]
fn a_stop_ends_only_the_scripts() {
    let world = World::new();
    world.each_session_is_a_program();
    world.configure("[run]\njobs = 1\n");
    for command in ["copy", "push"] {
        world.install_command(command);
    }
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let editor = world.unsaved_text_beside("worker-shop", "buy red ink");
    let systemctl = |verb: &str| {
        let words = ["systemctl", "--user", verb, "agents-army"];
        assert_eq!(world.in_terminal(&words).wait_for_the_end(), 0);
    };
    worker.send_script("copy-the-disk", &["copy"]);
    worker.send_script("push-the-login", &["push"]);
    let copy = world.command(&["run", "copy-the-disk", "--yes"]).start();
    let disk = world.running_command("copy");
    let push = world.command(&["run", "push-the-login", "--yes"]).start();
    wait_for_the_script(&world, "push-the-login", "queued");

    systemctl("stop");
    assert!(!disk.runs());
    assert!(worker.runs());
    assert!(editor.screen().contains("buy red ink"));
    assert!(world.command_starts("push").is_empty());
    systemctl("start");
    let login = world.running_command("push");
    let results = || {
        let mut messages = worker.messages();
        messages.retain(|text| text.contains("copy-the-disk"));
        messages
    };
    let result = worker.wait_for_message("copy-the-disk");
    assert!(result.contains("interrupted"), "{result}");
    drop((copy, push));

    // The restart waits for the second script, and the stop ends this wait.
    let restart = restart_behind(&world, "push-the-login");
    systemctl("stop");
    assert!(!login.runs());
    assert_eq!(restart.wait_for_the_end(), 1);
    never_within(Duration::from_secs(1), "a service", || world.service.pid());
    systemctl("start");
    wait_for_the_script(&world, "push-the-login", "interrupted");
    let _ = worker.wait_for_message("push-the-login");
    assert_eq!(results().len(), 1, "{:?}", results());
    assert_eq!(world.command_starts("copy").len(), 1);
    assert_eq!(world.command_starts("push").len(), 1);
}

/// The program was gone for a while, and systemd starts the service no more.
#[track_caller]
fn a_restart_works_after_systemd_gave_up() {
    let world = World::without_service();
    let unit = "~/.config/systemd/user/agents-army.service";
    let right = world.read(unit);
    let gone = world.path("~/gone").display().to_string();
    let line = right.lines().find(|line| line.starts_with("ExecStart="));
    let wrong = format!("ExecStart={gone} service run");
    world.write(unit, &right.replace(line.unwrap(), &wrong));
    let words = ["systemctl", "--user", "start", "agents-army"];
    let _ = world.in_terminal(&words).wait_for_the_end();
    wait_for("end of the tries", || world.service.gave_up().then_some(()));

    world.write(unit, &right);
    let before = world.systemctl_calls().len();
    let _ = world.user(&["service", "restart"]).ok();
    let _ = world.user(&["list"]).ok();
    let calls = world.systemctl_calls().split_off(before);
    let place = |verb: &str| {
        let has = |call: &Vec<String>| call.iter().any(|word| word == verb);
        calls.iter().position(has)
    };
    let reset = place("reset-failed").unwrap_or_else(|| panic!("no reset in {calls:?}"));
    for unit in [
        "agents-army.service",
        "agents-army-update.path",
        "agents-army-update.service",
    ] {
        assert!(calls[reset].iter().any(|word| word == unit), "{calls:?}");
    }
    let start = place("restart").or_else(|| place("start"));
    assert!(start.is_some_and(|start| reset < start), "{calls:?}");
}

/// A whole command ends before this time, also where no service runs. The rule
/// promises ten seconds, and the wait for the service takes nine of them. The rest is
/// room for a busy computer. This limit finds a command that takes five seconds more
/// after its wait, and one that waits twice. It does not find a smaller delay.
const ONE_WAIT_WITH_ROOM: Duration = Duration::from_secs(14);

/// Each command ends in time, and names this next step.
#[track_caller]
fn in_time(world: &World, names: &str) {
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
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
        assert!(output.stderr.contains(names), "no `{names}` in {output}");
        assert!(output.stderr.contains("service"), "{output}");
    }
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_stopped_service_is_named_at_once() {
    each_missing_service_is_named();
}

#[track_caller]
fn each_missing_service_is_named() {
    let world = World::before_setup();
    in_time(&world, "agents-army setup");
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
    in_time(&world, "agents-army service restart");
    starts_no_unit(&world);
}

// VERIFIES service:missing-service-is-named
#[test]
#[ignore = "A missing service is named at once: needs `agents-army service restart`, `agents-army setup`, `agents-army script`, and `agents-army run`"]
fn missing_service_is_named() {
    each_missing_service_is_named();

    // Only these two commands start the unit.
    let world = World::without_service();
    let _ = world.user(&["service", "restart"]).ok();
    let _ = world.user(&["list"]).ok();
    drop(world);
    let world = World::before_setup();
    // A check of this small host fails, and the service runs in each case.
    let _ = world.user(&["setup", "--yes"]);
    let _ = world.user(&["list"]).ok();

    // This service takes each connection, and confirms no request.
    world.service.stop();
    let socket = world.runtime_dir().join("user.sock");
    let _ = fs::remove_file(&socket);
    fs::create_dir_all(world.runtime_dir()).unwrap();
    let _deaf = UnixListener::bind(&socket).unwrap();
    in_time(&world, "agents-army service restart --now");
    drop(world);

    a_hanging_service_is_named();
    a_wait_goes_on();
    the_event_of_another_agent_waits_a_second();
    the_user_ends_a_hanging_service();
    the_check_names_the_steps();
    no_restart_without_systemd(true);
}

/// A command that ends at once does not wait for the service.
const AT_ONCE: Duration = Duration::from_secs(5);

// VERIFIES service:missing-service-is-named
#[test]
fn a_service_that_confirms_nothing_is_missing() {
    a_hanging_service_is_named();
}

#[track_caller]
fn a_hanging_service_is_named() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let service = hangs(&world);
    let start = Instant::now();
    let of_the_soldier = [&["list"][..], &["whoami"]].map(|words| worker.start(words, ""));
    in_time(&world, "agents-army service restart --now");
    for command in of_the_soldier {
        let output = command.wait().refused();
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
        let output = output.error_says("agents-army doctor service");
        let output = output.never_says("agents-army service restart");
        assert!(output.stderr.contains("user"), "{output}");
    }
    starts_no_unit(&world);
    goes_on(&world, service);
    let _ = world.user(&["list"]).ok();
    let _ = worker.run(&["list"]).ok();

    // The service took this request, and only the answer is late.
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--new", "--name", "worker-late"];
    let mut open = world.command(&words).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    let late = Duration::from_secs(12);
    never_within(late, "end of the command", || (!open.runs()).then_some(()));
    opening.go_on();
    let _ = open.wait().ok();
    assert!(world.agent("worker-late").runs());
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_wait_outlives_a_service_that_hangs() {
    a_wait_goes_on();
}

#[track_caller]
fn a_wait_goes_on() {
    let world = World::new();
    // A text reaches this agent only through the command that waits.
    world.install_agent(&AgentProfile::new("robin").way(Way::EventOrWait));
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let words = ["open", "worker", "--name", "worker-shop", "--agent=robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let worker = world.agent("worker-shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let prompt = json!({ "hook": "prompt", "session_id": captain.conversation() });

    let service = hangs(&world);
    let start = Instant::now();
    let wait = worker.start(&["message", "wait"], "");
    let of_a_soldier = captain.start(&["event", "prompt"], &prompt.to_string());
    let output = by_hand.run(&["message", "wait"]).ok();
    assert!(start.elapsed() < AT_ONCE, "{output}");
    // The event ends with 0, also when nobody took it.
    let output = of_a_soldier.wait().ok();
    assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
    assert!(output.stderr.contains("service"), "{output}");
    assert!(output.stdout.is_empty(), "{output}");
    let rest = Duration::from_secs(12).saturating_sub(start.elapsed());
    never_within(rest, "end of the wait", || wait.ended().then_some(()));
    goes_on(&world, service);

    // The lost event starts no turn, and the next one does.
    never_within(Duration::from_secs(1), "the lost event", || {
        (world.soldier("captain-shop")["state"] == "working").then_some(())
    });
    let _ = event(&captain, "prompt", &captain.conversation());
    world.wait_for_soldier("captain-shop", "state", "working");

    assert!(!wait.ended(), "the wait ended with no text");
    let words = ["message", "worker-shop", "info: the bell is red"];
    let _ = world.user(&words).ok();
    let output = wait.wait().ok();
    let count = output.stdout.matches("the bell is red").count();
    assert_eq!(count, 1, "{output}");
}

// VERIFIES service:missing-service-is-named
#[test]
fn an_agent_that_is_no_soldier_waits_for_no_service() {
    let world = World::new();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let name = world.unknown_soldier(&blog.dir);
    world.wait_for_soldier(&name, "state", "idle");
    let waits = || {
        let start = Instant::now();
        let output = by_hand.run(&["message", "wait"]).ok();
        assert!(start.elapsed() < AT_ONCE, "{output}");
        assert!(output.stdout.is_empty(), "{output}");
    };
    waits();

    world.service.stop();
    waits();
    let conversation = by_hand.conversation();
    let start = Instant::now();
    let output = event(&by_hand, "prompt", &conversation);
    assert!(start.elapsed() < AT_ONCE, "{output}");
    assert!(output.stderr.contains("service"), "{output}");
    assert!(output.stdout.is_empty(), "{output}");

    // The event of a soldier waits, and the service gets it.
    let prompt = json!({ "hook": "prompt", "session_id": worker.conversation() });
    let waiting = worker.start(&["event", "prompt"], &prompt.to_string());
    never_within(Duration::from_secs(2), "end of the event", || {
        waiting.ended().then_some(())
    });
    world.start_service();
    let output = waiting.wait().ok().error_says("service");
    assert!(output.stdout.is_empty(), "{output}");
    world.wait_for_soldier("worker-shop", "state", "working");

    // The lost event of the other agent does not count, and its next one does.
    let name = world.unknown_soldier(&blog.dir);
    never_within(Duration::from_secs(1), "the lost event", || {
        (world.soldier(&name)["state"] == "working").then_some(())
    });
    let _ = event(&by_hand, "prompt", &conversation);
    world.wait_for_soldier(&name, "state", "working");
    assert_eq!(world.pending(), Vec::<Value>::new());
}

/// The time of the event of an agent that is no soldier, while the service hangs:
/// the one second of the rule, and two seconds for the start and the end of the
/// process on a busy host.
const ONE_SECOND_WITH_ROOM: Duration = Duration::from_secs(3);

// VERIFIES service:missing-service-is-named
#[test]
fn an_event_of_another_agent_waits_only_a_second() {
    the_event_of_another_agent_waits_a_second();
}

#[track_caller]
fn the_event_of_another_agent_waits_a_second() {
    let world = World::new();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let name = world.unknown_soldier(&blog.dir);
    world.wait_for_soldier(&name, "state", "idle");
    let prompt = json!({ "hook": "prompt", "session_id": captain.conversation() });
    let conversation = by_hand.conversation();
    let in_the_log = || log_lines(&world, "agents-army event");
    assert_eq!(in_the_log(), Vec::<String>::new());

    let service = hangs(&world);
    let of_a_soldier = captain.start(&["event", "prompt"], &prompt.to_string());
    let start = Instant::now();
    let output = event(&by_hand, "prompt", &conversation);
    assert!(start.elapsed() < ONE_SECOND_WITH_ROOM, "{output}");
    assert!(output.stderr.contains("service"), "{output}");
    assert!(output.stdout.is_empty(), "{output}");
    // The event of the soldier waits longer, and only this one counts as failed.
    assert!(!of_a_soldier.ended());
    assert_eq!(in_the_log(), Vec::<String>::new());
    let _ = of_a_soldier.wait().ok().error_says("service");
    let failed = in_the_log();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(failed[0].contains("captain-shop"), "{failed:?}");
    goes_on(&world, service);

    never_within(Duration::from_secs(2), "work of the lost event", || {
        let mut items = world.pending().into_iter();
        let item = items.find(|item| item["soldier"] != "captain-shop");
        let works = world.soldier(&name)["state"] != "idle";
        (item.is_some() || works || in_the_log() != failed).then_some(item)
    });
    let _ = event(&by_hand, "prompt", &conversation);
    world.wait_for_soldier(&name, "state", "working");
}

/// No systemd of the user answers, and the user runs the service by hand. Gives the
/// process of the service.
#[track_caller]
fn service_by_hand(world: &World) -> (UserRun, i32) {
    world.without_systemd();
    let run = world.command(&["service", "run"]).start();
    world.service.wait_until_ready();
    let all = processes().into_iter();
    let all: Vec<_> = all
        .filter(|one| one.argv.ends_with(&["service".into(), "run".into()]))
        .collect();
    let has_a_child = |pid: i32| all.iter().any(|one| one.parent == pid);
    let service = all.iter().find(|one| !has_a_child(one.pid));
    let pid = service.expect("no process of the service").pid;
    (run, pid)
}

/// A soldier runs already, and then no systemd of the user answers. Its service runs
/// on. Gives the process of the service.
#[track_caller]
fn systemd_goes_away(world: &World) -> (Agent, i32) {
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    world.without_systemd();
    let pid = wait_for("process of the service", || world.service.pid());
    (worker, pid)
}

/// The steps with which the user ends a service by hand, in their order.
#[track_caller]
fn names_the_steps(output: &Output, pid: i32) {
    let text = output.text();
    let steps = [
        format!("kill {pid}"),
        format!("kill -KILL {pid}"),
        "agents-army service run".to_owned(),
    ];
    let mut rest = text.as_str();
    for step in &steps {
        let place = rest.find(step.as_str());
        let place = place.unwrap_or_else(|| panic!("no `{step}` in its place in {output}"));
        rest = &rest[place + step.len()..];
    }
    assert!(text.contains("interrupted"), "{output}");
    assert!(
        !text.contains("agents-army service restart --now"),
        "{output}"
    );
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_hanging_service_without_systemd_ends_by_hand() {
    the_user_ends_a_hanging_service();
}

#[track_caller]
fn the_user_ends_a_hanging_service() {
    let world = World::new();
    let (worker, pid) = systemd_goes_away(&world);
    signal(pid, Signal::STOP);
    let start = Instant::now();
    let of_the_soldier = worker.start(&["list"], "");
    let of_the_user = [
        &["list"][..],
        &["pending"],
        &["message", "worker-shop", "info: it works"],
    ]
    .map(|words| world.command(words).start());
    for command in of_the_user {
        let output = command.wait().refused();
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
        names_the_steps(&output, pid);
    }
    let output = of_the_soldier.wait().refused();
    assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
    let output = output.error_says("agents-army doctor service");
    let _ = output.never_says("kill").never_says("service run");
    assert!(is_running(pid));
    signal(pid, Signal::CONT);
    let _ = world.user(&["list"]).ok();
}

// VERIFIES service:missing-service-is-named
#[test]
fn the_check_of_a_hanging_service_names_the_steps() {
    the_check_names_the_steps();
}

#[track_caller]
fn the_check_names_the_steps() {
    let world = World::without_service();
    let (_run, pid) = service_by_hand(&world);
    signal(pid, Signal::STOP);
    let output = world.user(&["doctor", "service"]).refused();
    names_the_steps(&output, pid);
    assert!(is_running(pid));
    signal(pid, Signal::CONT);
}

// VERIFIES service:missing-service-is-named
#[test]
#[ignore = "A missing service is named at once: needs `agents-army service restart`"]
fn a_restart_without_systemd_changes_nothing() {
    no_restart_without_systemd(false);
}

/// Without a systemd of the user, `agents-army service restart` ends nothing, and
/// only names the steps of the user.
#[track_caller]
fn no_restart_without_systemd(during_a_script: bool) {
    let restarts = [
        &["service", "restart"][..],
        &["service", "restart", "--now"],
    ];
    let world = if during_a_script {
        World::new()
    } else {
        World::without_service()
    };
    world.install_command("copy");
    let (service, script, pid) = if during_a_script {
        let (worker, pid) = systemd_goes_away(&world);
        worker.send_script("copy-the-disk", &["copy"]);
        let run = world.command(&["run", "copy-the-disk", "--yes"]).start();
        (None, Some((run, world.running_command("copy"))), pid)
    } else {
        let (run, pid) = service_by_hand(&world);
        (Some(run), None, pid)
    };
    for sent in [Signal::CONT, Signal::STOP] {
        signal(pid, sent);
        for run in restarts.map(|words| world.command(words).start()) {
            names_the_steps(&run.wait().refused(), pid);
        }
        assert!(is_running(pid));
    }
    signal(pid, Signal::CONT);
    let _ = world.user(&["list"]).ok();
    if let Some((run, disk)) = script {
        disk.end(0);
        wait_for_the_script(&world, "copy-the-disk", "ok");
        drop(run);
    }
    drop((service, world));

    // No service runs, so nothing ends.
    let world = World::without_service();
    world.without_systemd();
    for words in restarts {
        let output = world.user(words).refused();
        let output = output.error_says("agents-army service run");
        let output = output.never_says("kill").never_says("interrupted");
        let _ = output.never_says("agents-army service restart --now");
    }
}

/// No command until now asked systemd to start something.
#[track_caller]
fn starts_no_unit(world: &World) {
    let calls = world.systemctl_calls();
    let starts = |word: &String| {
        let verbs = [
            "start",
            "restart",
            "try-restart",
            "reload-or-restart",
            "--now",
        ];
        verbs.contains(&word.as_str())
    };
    assert!(!calls.iter().flatten().any(starts), "{calls:?}");
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_soldier_names_the_way_to_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    world.service.stop();
    let in_time = |words: &[&str]| {
        let start = Instant::now();
        let output = worker.start(words, "").wait().refused();
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
        output
    };
    let output = in_time(&["list"]);
    assert!(
        output.stderr.contains("agents-army doctor service"),
        "{output}"
    );
    assert!(output.stderr.contains("user"), "{output}");
    let output = in_time(&["service", "run"]);
    assert!(!world.service.is_active());
    let _ = world.user(&["list"]).failed();
    assert!(output.stdout.is_empty(), "{output}");
    starts_no_unit(&world);
}

// VERIFIES service:missing-service-is-named
#[test]
#[ignore = "A missing service is named at once: needs `agents-army service restart` and `agents-army setup`"]
fn no_soldier_starts_the_unit() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    world.service.stop();
    // The two commands that start the unit are for the user only.
    for words in [&["service", "restart"][..], &["setup"]] {
        let start = Instant::now();
        let output = worker.run(words).refused();
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
        assert!(!world.service.is_active(), "{words:?}");
    }
    starts_no_unit(&world);
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_host_with_no_systemd_runs_the_service_by_hand() {
    // The cause is the missing systemd, with a unit and with none.
    for world in [World::before_setup(), World::without_service()] {
        world.without_systemd();
        let start = Instant::now();
        let output = world.user(&["list"]).refused();
        assert!(start.elapsed() < ONE_WAIT_WITH_ROOM, "{output}");
        assert!(
            output.stderr.contains("agents-army service run"),
            "{output}"
        );
        let mut service = world.command(&["service", "run"]).start();
        let _ = world.user(&["list"]).ok();
        assert!(service.runs());
    }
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

#[track_caller]
fn nothing_is_open_to_others(world: &World, captain: &Agent) {
    let state = world.state_dir();
    for folder in [
        state.clone(),
        state.join("log"),
        scratch(captain),
        world.runtime_dir(),
    ] {
        assert!(folder.is_dir(), "no folder {}", folder.display());
    }
    assert_eq!(scratch(captain), state.join("scratch/captain-shop"));
    for path in [
        world.runtime_dir().join("user.sock"),
        socket(captain).into(),
    ] {
        let kind = fs::metadata(&path).unwrap().file_type();
        assert!(kind.is_socket(), "no socket {}", path.display());
    }
    for folder in [state, world.runtime_dir()] {
        assert_eq!(open_to_others(&folder), Vec::<PathBuf>::new());
    }
}

// VERIFIES service:state-is-private
#[test]
fn a_new_file_is_closed_to_others() {
    // The host lets others read a new file, so the program has to close it.
    rustix::process::umask(Mode::from_raw_mode(0o022));
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let _ = captain.run(&task("add-login", "Build it.")).ok();
    let _ = worker.ask("Which way?");
    let line = ["message", "captain-shop", "info: the form is red"];
    let _ = worker.run(&line).ok();
    nothing_is_open_to_others(&world, &captain);
}

// VERIFIES service:state-is-private
#[test]
#[ignore = "The state belongs to the user alone: needs `agents-army handoff`, `agents-army script`, and `agents-army run`"]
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

    nothing_is_open_to_others(&world, &captain);
}

/// The words of a user who opens a worker.
const OPENS_A_WORKER: [&str; 5] = ["open", "worker", "--new", "--name", "worker-shop"];
/// A value of the environment of the user that nobody else has to see.
const KEY: &str = "blue-ink-27";

/// The files of the starts that wait, with their content: each plain file beside the
/// sockets that belongs to no soldier.
#[track_caller]
fn starts(world: &World) -> BTreeMap<PathBuf, String> {
    let soldiers = world.runtime_dir().join("soldiers");
    let files = world.snapshot(&world.runtime_dir().display().to_string());
    let plain = |mode: u32| mode & 0o170_000 == 0o100_000;
    files
        .into_iter()
        .filter(|(path, (mode, _))| plain(*mode) && !path.starts_with(&soldiers))
        .map(|(path, (_, content))| (path, String::from_utf8_lossy(&content).into_owned()))
        .collect()
}

/// The waiting file whose path stands in a command, with its content. Several starts
/// can wait at one time, and the names of their files tell nothing.
#[track_caller]
fn start_in(world: &World, command: &[String]) -> (PathBuf, String) {
    let waiting = starts(world);
    let names: Vec<PathBuf> = waiting.keys().cloned().collect();
    let mut waiting = waiting.into_iter();
    let start = waiting.find(|(path, _)| {
        let path = path.to_str().unwrap();
        command.iter().any(|word| word.contains(path))
    });
    start.unwrap_or_else(|| panic!("no waiting file of {names:?} stands in {command:?}"))
}

/// Open the first captain of a project. Each start of this opening is over, also the
/// one of the first tab with the programs of the user.
#[track_caller]
fn open_the_captain(world: &World, project: &Project) -> Agent {
    let captain = world.open("captain-shop", "captain", &project.dir);
    wait_for("end of the first starts", || {
        starts(world).is_empty().then_some(())
    });
    captain
}

/// No log and no item holds the value.
#[track_caller]
fn no_record_holds_the_key(world: &World) {
    for folder in ["log", "items"] {
        let folder = format!("{STATE}/{folder}");
        for (path, (_, content)) in world.snapshot_if_any(&folder).unwrap_or_default() {
            let holds = String::from_utf8_lossy(&content).contains(KEY);
            assert!(!holds, "`{KEY}` in {}", path.display());
        }
    }
    assert!(!world.read("~/../service.log").contains(KEY));
}

/// The environment of each new soldier holds the value.
#[track_caller]
fn the_login_shell_sets_the_key(world: &World) {
    let login = world.read("~/.bash_profile");
    let text = format!("{login}export SHOP_KEY={KEY}\n");
    world.write("~/.bash_profile", &text);
}

// VERIFIES service:state-is-private
#[test]
fn a_start_is_private_and_goes_with_its_tab() {
    // The host lets others read a new file, so the program has to close it.
    rustix::process::umask(Mode::from_raw_mode(0o022));
    let world = World::new();
    the_login_shell_sets_the_key(&world);
    let shop = world.project("shop");
    let captain = open_the_captain(&world, &shop);

    let opening = world.hold_the_next_opening(true);
    let words = [&OPENS_A_WORKER[..], &["--brief", "-"]].concat();
    let open = captain.start(&words, BRIEF);
    opening.wait_until_it_starts();
    assert!(!starts(&world).is_empty(), "no file of the start");
    assert_eq!(open_to_others(&world.runtime_dir()), Vec::<PathBuf>::new());

    opening.go_on();
    let output = open.wait().ok();
    assert!(!output.text().contains(KEY), "{output}");
    // The tab deletes the file before its agent runs.
    let worker = world.agent("worker-shop");
    assert_eq!(starts(&world), BTreeMap::new());
    assert_eq!(worker.env("SHOP_KEY"), Some(KEY));
    no_record_holds_the_key(&world);
}

// VERIFIES service:state-is-private
#[test]
#[ignore = "The state belongs to the user alone: needs a first message that comes as a notice, by `message.args`"]
fn a_start_holds_no_text() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = open_the_captain(&world, &shop);
    let opening = world.hold_the_next_opening(true);
    let words = [&OPENS_A_WORKER[..], &["--brief", "-"]].concat();
    let brief = "## Order\n\nThe heron sings.\n\n## Done when\n\nIt sings at noon.\n";
    let open = captain.start(&words, brief);
    opening.wait_until_it_starts();
    let waiting = starts(&world);
    assert!(!waiting.is_empty(), "no file of the start");
    opening.go_on();
    let _ = open.wait().ok();
    let worker = world.agent("worker-shop");
    for text in [brief.to_owned(), worker.first_message(), worker.rules()] {
        for line in text.lines().filter(|line| line.len() > 12) {
            for (path, start) in &waiting {
                assert!(!start.contains(line), "`{line}` in {}", path.display());
            }
        }
    }
}

// VERIFIES service:state-is-private
#[test]
fn a_start_goes_with_its_opening() {
    let world = World::new();
    the_login_shell_sets_the_key(&world);
    let shop = world.project("shop");
    // The session exists, so the next tab is the one of the worker.
    let captain = open_the_captain(&world, &shop);
    let opens = || world.command(&OPENS_A_WORKER).dir(&shop.dir).start();

    let opening = world.hold_the_next_opening(false);
    let open = opens();
    opening.wait_until_it_starts();
    assert!(!starts(&world).is_empty(), "no file of the start");
    opening.go_on();
    let output = open.wait().refused();
    assert!(!output.text().contains(KEY), "{output}");
    assert_eq!(starts(&world), BTreeMap::new());

    // The service cannot delete it at a crash, so the next one does.
    let opening = world.hold_the_next_opening(true);
    let open = opens();
    opening.wait_until_it_starts();
    assert!(!starts(&world).is_empty(), "no file of the start");
    world.service.crash();
    world.service.wait_until_ready();
    wait_for("end of the earlier start", || {
        starts(&world).is_empty().then_some(())
    });
    // The tab comes only now, and its start is gone.
    opening.go_on();
    never_within(Duration::from_millis(500), "an agent in the tab", || {
        (world.agents().len() != 1).then_some(())
    });
    assert!(captain.runs());
    open.kill();
    no_record_holds_the_key(&world);
}

/// A `kitty` that opens its window only when the test removes `~/hold`. With
/// `~/broken`, it ends then with no window. Else it runs the command of its first
/// tab and writes the exit code to `~/end`. Its arguments stand in `~/asked`. It
/// answers no remote control.
const SLOW_KITTY: &str = "case $1 in --version) echo 'kitty 0.43.1'; exit 0;; @|+*) exit 1;; esac\n\
    printf '%s\\0' \"$@\" > ~/asked.new\n\
    mv ~/asked.new ~/asked\n\
    while [ -e ~/hold ]; do sleep 0.05; done\n\
    [ -e ~/broken ] && exit 1\n\
    while [ $# -gt 0 ]; do\n\
    case $1 in */agents-army) break;; esac\n\
    shift\n\
    done\n\
    \"$@\"\n\
    echo $? > ~/end\n";

/// The first tab of a project in `kitty` is still to come, and its start waits in
/// this file. Its program is `monitor`.
#[track_caller]
fn a_first_tab_that_waits() -> (World, Project, UserRun, PathBuf) {
    // The host lets others read a new file, so the program has to close it.
    rustix::process::umask(Mode::from_raw_mode(0o022));
    let mut world = World::new();
    world.start_a_window_system();
    the_login_shell_sets_the_key(&world);
    world.install_command("monitor");
    world.install_command_that_ends("kitten", 1);
    world.install_shell_program("kitty", SLOW_KITTY);
    world.configure("[places]\nterminal = \"kitty\"\nfirst_tab = [\"monitor\"]\n");
    let shop = world.project("shop");
    world.write("~/hold", "");
    let open = world.command(&["open", "captain"]).dir(&shop.dir).start();
    let asked = world.path("~/asked");
    let asked = wait_for("start of `kitty`", || fs::read_to_string(&asked).ok());
    let command: Vec<String> = asked.split('\0').map(str::to_owned).collect();
    let (file, _) = start_in(&world, &command);
    assert_eq!(open_to_others(&world.runtime_dir()), Vec::<PathBuf>::new());
    (world, shop, open, file)
}

/// The window comes now, and its first tab ends at once with no program.
#[track_caller]
fn the_first_tab_ends_at_once(world: &World) {
    fs::remove_file(world.path("~/hold")).unwrap();
    let code = wait_for("end of the first tab", || {
        let code = fs::read_to_string(world.path("~/end")).ok()?;
        code.ends_with('\n').then_some(code)
    });
    assert_eq!(code.trim(), "1");
    assert!(world.command_starts("monitor").is_empty());
}

// VERIFIES service:state-is-private
#[test]
fn a_first_tab_takes_its_start() {
    let (world, shop, open, file) = a_first_tab_that_waits();
    fs::remove_file(world.path("~/hold")).unwrap();
    let monitor = world.running_command("monitor");
    // The tab deletes the file before its programs run.
    assert!(!file.exists(), "{} stays", file.display());
    assert_eq!(monitor.env("SHOP_KEY"), Some(KEY));
    assert_eq!(monitor.dir(), shop.dir);
    no_record_holds_the_key(&world);
    open.kill();
}

// VERIFIES service:state-is-private
#[test]
fn a_start_goes_with_the_end_of_its_terminal() {
    let (world, _shop, open, _file) = a_first_tab_that_waits();
    world.write("~/broken", "");
    fs::remove_file(world.path("~/hold")).unwrap();
    let output = open.wait().refused();
    assert!(!output.text().contains(KEY), "{output}");
    assert_eq!(starts(&world), BTreeMap::new());
    assert!(world.command_starts("monitor").is_empty());
    no_record_holds_the_key(&world);
}

// VERIFIES service:state-is-private
#[test]
fn a_first_tab_that_comes_too_late_ends() {
    // More than 10 minutes after the writing of the file.
    let (world, _shop, open, file) = a_first_tab_that_waits();
    let old = SystemTime::now() - Duration::from_mins(11);
    let start = fs::File::open(&file).unwrap();
    start.set_modified(old).unwrap();
    the_first_tab_ends_at_once(&world);
    let _ = open.wait().refused();
    assert_eq!(starts(&world), BTreeMap::new());

    // After the service ran again.
    let (world, _shop, open, file) = a_first_tab_that_waits();
    world.service.crash();
    world.service.wait_until_ready();
    wait_for("end of the earlier start", || {
        (!file.exists()).then_some(())
    });
    the_first_tab_ends_at_once(&world);
    open.kill();
}

// VERIFIES service:state-is-private
#[test]
fn a_late_first_tab_of_another_terminal_keeps_its_programs() {
    let world = World::new();
    the_login_shell_sets_the_key(&world);
    world.install_command("monitor");
    world.configure("[places]\nfirst_tab = [\"monitor\"]\n");
    world.script_the_actions();
    let shop = world.project("shop");
    world.write("~/late", "");
    world.before_the_action("lark-open", LATE);
    let output = world.user_in(&shop.dir, &["open", "captain"]).refused();
    assert!(!output.text().contains(KEY), "{output}");
    // No file holds the programs, so no time ends the wait for their tab.
    assert_eq!(starts(&world), BTreeMap::new());
    the_late_tab_comes(&world);
    let monitor = world.running_command("monitor");
    assert_eq!(monitor.env("SHOP_KEY"), Some(KEY));
    assert_eq!(monitor.dir(), shop.dir);
    assert!(world.agents().is_empty());
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn a_tab_takes_only_a_start_that_waits() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = open_the_captain(&world, &shop);
    let opening = world.hold_the_next_opening(true);
    let open = world.command(&OPENS_A_WORKER).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    // The command of the tab, from the request to the terminal.
    let mut requests = world.actions_of("lark").into_iter();
    let (_, request) = requests.rfind(|(action, _)| action == "open").unwrap();
    let command: Vec<String> = serde_json::from_value(request["commands"][0].clone()).unwrap();
    let (file, content) = &start_in(&world, &command);
    let names_it = |word: &String| Path::new(word) == file.as_path();
    let place = command.iter().rposition(names_it);
    let place = place.unwrap_or_else(|| panic!("no word of its own for {file:?} in {command:?}"));
    // It works for each caller, so a soldier and the user get the same answer.
    let starts_nothing = |command: &[String]| {
        let words: Vec<&str> = command.iter().map(String::as_str).collect();
        let _ = captain.run_program(&words).refused();
        assert_eq!(world.in_terminal(&words).wait_for_the_end(), 1);
    };

    // Nobody prepared these files, also not the one that looks like a start. Each
    // one stands in the folder of this test.
    let folder = file.parent().unwrap();
    let name = file.file_name().unwrap().display();
    let copy = folder.join(format!("copy-{name}"));
    let link = folder.join(format!("link-{name}"));
    let beside = folder.with_file_name("letter");
    let [letter, target] = ["~/letter", "~/target"].map(|path| world.path(path));
    for path in [&copy, &beside, &letter, &target] {
        fs::write(path, content).unwrap();
    }
    symlink(&target, &link).unwrap();
    let below = folder.join("../letter");
    let own = fs::canonicalize(world.path("~/..")).unwrap();
    for path in [&copy, &link, &letter, &below] {
        assert!(fs::canonicalize(path).unwrap().starts_with(&own));
        let mut other = command.clone();
        other[place] = path.display().to_string();
        starts_nothing(&other);
    }
    for path in [&copy, &link, &beside, &letter, &target] {
        assert_eq!(&fs::read_to_string(path).unwrap(), content);
    }
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(&fs::read_to_string(file).unwrap(), content);
    assert_eq!(world.agents().len(), 1);

    // The start still waits for its tab, and it works one time.
    opening.go_on();
    let _ = open.wait().ok();
    let worker = world.agent("worker-shop");
    starts_nothing(&command);
    assert!(worker.runs());
    assert_eq!(world.agents().len(), 2);
}

// VERIFIES service:soldier-has-a-fixed-list
// VERIFIES soldiers:unknown-soldier-is-offered-first
#[test]
fn a_soldier_opens_in_a_terminal_of_another_soldier() {
    let world = World::new();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let other = world.open("captain-blog", "captain", &blog.dir);
    world.the_next_session_starts_in(&other);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let below = family(other.pid());
    assert!(below.iter().any(|process| process.pid == captain.pid()));

    // Its agent is the one of its own soldier, and no part of the other one.
    assert_eq!(world.soldier_names().len(), 2);
    for (agent, name) in [(&captain, "captain-shop"), (&other, "captain-blog")] {
        let own = agent.run(&["whoami", "--json"]).ok().json();
        assert_eq!(own["soldier"]["name"], name);
    }
    captain.start_turn("The word is heron.");
    world.wait_for_soldier("captain-shop", "state", "working");
    assert_eq!(world.soldier("captain-blog")["state"], "idle");
    captain.end_turn();
    world.wait_for_soldier("captain-shop", "state", "idle");
    captain.kill();
    world.wait_for_soldier("captain-shop", "state", "ended");
    assert_eq!(world.soldier("captain-blog")["state"], "idle");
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

    let mut names = world.soldier_names();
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

/// Put each file of the state back as it was in `state`, and take each other one
/// away. The service must not run.
#[track_caller]
fn restore(world: &World, state: &Snapshot) {
    for (path, now) in world.snapshot(STATE) {
        let is_file = fs::symlink_metadata(&path).is_ok_and(|data| data.is_file());
        if is_file && state.get(&path) != Some(&now) {
            fs::remove_file(&path).unwrap();
        }
    }
    for (path, (mode, content)) in state {
        if !path.exists() && mode & 0o170_000 == 0o100_000 {
            fs::write(path, content).unwrap();
            fs::set_permissions(path, Permissions::from_mode(mode & 0o7777)).unwrap();
        }
    }
}

/// The names beside a file whose content is this one. The file itself is none.
#[track_caller]
fn kept_beside(file: &Path, content: &[u8]) -> Vec<PathBuf> {
    let folder = fs::read_dir(file.parent().unwrap()).unwrap();
    let mut others: Vec<PathBuf> = folder.map(|entry| entry.unwrap().path()).collect();
    others.retain(|other| other != file && fs::read(other).is_ok_and(|own| own == content));
    others
}

/// The number of the message with this text, by the list of its sender. A list
/// that the program refuses gives none.
#[track_caller]
fn number_of(sender: &Agent, text: &str) -> Option<u64> {
    let list = sender.run(&["message", "list", "--json"]);
    if list.code != 0 {
        return None;
    }
    let list = list.json();
    let mut messages = list["messages"].as_array().unwrap().iter();
    let id = messages.rfind(|message| message["first_line"] == text)?["id"].as_str()?;
    id.strip_prefix('m')?.parse().ok()
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_number_comes_back() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let send = |text: &str| worker.run(&["message", "captain-shop", text]);
    let _ = send("info: the first heron").ok();
    let _ = captain.wait_for_message("the first heron");
    captain.wait_until_idle();
    world.service.stop();
    let before = world.snapshot(STATE);
    world.start_service();
    let _ = send("info: the last heron").ok();
    let _ = captain.wait_for_message("the last heron");
    captain.wait_until_idle();
    let last = number_of(&worker, "info: the last heron").unwrap();
    world.service.stop();
    let state = world.snapshot(STATE);

    // No contract gives the place of the record. It is a file that changed with the
    // last message, and only of this file the program keeps a damaged one aside.
    let mut changed: Vec<&PathBuf> = state
        .keys()
        .filter(|path| before.get(*path) != state.get(*path) && path.is_file())
        .collect();
    changed.sort_by_key(|path| state[*path].1.len());
    let first_damage = b"\0\"[{ one";
    let record = changed.into_iter().find(|file| {
        restore(&world, &state);
        fs::write(file, first_damage).unwrap();
        world.start_service();
        let _ = send("info: the next heron");
        let next = number_of(&worker, "info: the next heron");
        let found = !kept_beside(file, first_damage).is_empty() && next == Some(last + 1);
        if !found {
            world.service.stop();
        }
        found
    });
    let record = record.expect("a file with the last number of a message");
    let first = kept_beside(record, first_damage);

    // The new record is damaged too. Each damaged file keeps its content and gets
    // a name of its own, and the log names each file.
    world.service.stop();
    let second_damage = b"\0\"[{ two";
    fs::write(record, second_damage).unwrap();
    world.start_service();
    let _ = send("info: one more heron").ok();
    assert_eq!(number_of(&worker, "info: one more heron"), Some(last + 2));
    let second = kept_beside(record, second_damage);
    assert_eq!((first.len(), second.len()), (1, 1), "{first:?} {second:?}");
    assert_eq!(kept_beside(record, first_damage), first);
    let log = world.snapshot(&format!("{STATE}/log"));
    let log: Vec<_> = log
        .values()
        .map(|(_, text)| String::from_utf8_lossy(text))
        .collect();
    for kept in [&first[0], &second[0]] {
        let names = [record.display().to_string(), kept.display().to_string()];
        // The name of the record is possibly the start of the other name.
        let line = |line: &str| {
            let rest = line.replace(&names[1], "");
            line.contains(&names[1]) && rest.contains(&names[0])
        };
        let found = log.iter().any(|text| text.lines().any(line));
        assert!(found, "no line with {names:?} in {log:#?}");
    }
    let _ = captain.wait_for_message("one more heron");

    // Where the program cannot read each message, a number that it finds can be too
    // low. So it gives none, and the damaged record stays.
    world.service.stop();
    let state = world.snapshot(STATE);
    let holds = |content: &[u8]| String::from_utf8_lossy(content).contains("one more heron");
    let mut places: Vec<&PathBuf> = state
        .iter()
        .filter(|(path, (_, content))| holds(content) && !path.starts_with(scratch(&captain)))
        .map(|(path, _)| path)
        .collect();
    places.sort_by_key(|path| state[*path].1.len());
    let gives_none = places.into_iter().any(|place| {
        restore(&world, &state);
        fs::write(record, first_damage).unwrap();
        fs::write(place, first_damage).unwrap();
        world.start_service();
        let refused = send("info: no heron").code == 1;
        let doctor = world.user(&["doctor", "service"]);
        world.service.stop();
        let names = |path: &Path| doctor.stdout.contains(&path.display().to_string());
        let stays = fs::read(record).unwrap() == first_damage;
        refused && stays && doctor.code == 1 && names(record) && names(place)
    });
    assert!(gives_none, "each damaged place gave a new number");
}

/// The program calls `agents-army event` for the agent with this conversation.
#[track_caller]
pub fn event(agent: &Agent, kind: &str, conversation: &str) -> Output {
    let event = json!({ "hook": kind, "session_id": conversation });
    agent
        .run_with_stdin(&["event", kind], &event.to_string())
        .ok()
}

/// A conversation of an agent that no soldier had, in its own file.
#[track_caller]
fn talk(world: &World, id: &str) -> String {
    let line = "{\"role\":\"user\",\"text\":\"The word is heron.\"}\n";
    let path = format!("~/.claude/sessions/{id}.jsonl");
    let mut text = fs::read_to_string(world.path(&path)).unwrap_or_default();
    text += line;
    world.write(&path, &text);
    id.to_owned()
}

/// The note of `doctor service` on a conversation that is not an own one.
#[track_caller]
fn has_a_note(world: &World, soldier: &str, other: Option<&str>, next: &str) {
    let (found, result) = note(world, soldier, other, next);
    assert!(found, "no note on {soldier} and {other:?} in {result}");
}

/// Whether `doctor service` has this note now, and what it printed.
#[track_caller]
fn note(world: &World, soldier: &str, other: Option<&str>, next: &str) -> (bool, Value) {
    let result = world.user(&["doctor", "service", "--json"]).json();
    let checks = result["checks"].as_array().unwrap();
    let found = checks.iter().any(|check| {
        let text = check["text"].as_str().unwrap();
        let step = check["next"].as_str().unwrap_or_default();
        check["result"] == "note"
            && text.contains(soldier)
            && other.is_none_or(|other| text.contains(other))
            && step.contains(next)
    });
    (found, result)
}

/// A worker, and a note on its event with the conversation of the general.
#[track_caller]
fn worker_with_a_note(world: &World) -> (Agent, String) {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let worker = world.open("worker-shop", "worker", &shop.dir);
    for agent in [&general, &worker] {
        agent.start_turn("Look at the door.");
        agent.end_turn();
    }
    world.wait_for_soldier("worker-shop", "state", "idle");
    let there = general.conversation();
    gives_a_note(world, &worker, &there);
    (worker, there)
}

const RESUME_THE_GENERAL: &str = "agents-army resume general";

#[track_caller]
fn gives_a_note(world: &World, worker: &Agent, there: &str) {
    let _ = event(worker, "started", there);
    has_a_note(world, "worker-shop", Some("general"), RESUME_THE_GENERAL);
}

#[track_caller]
fn the_note_goes_away(world: &World) {
    wait_for("end of the note", || {
        let (found, _) = note(world, "worker-shop", Some("general"), RESUME_THE_GENERAL);
        (!found).then_some(())
    });
}

// VERIFIES service:file-is-read-as-the-caller
// VERIFIES doctor:category-runs-alone
#[test]
fn a_note_stays_until_an_own_conversation() {
    let world = World::new();
    let (worker, there) = worker_with_a_note(&world);
    let stays = || {
        has_a_note(&world, "worker-shop", Some("general"), RESUME_THE_GENERAL);
    };
    // This event names no conversation.
    let nothing = json!({ "hook": "on_stop" }).to_string();
    let _ = worker
        .run_with_stdin(&["event", "turn_ended"], &nothing)
        .ok();
    stays();
    world.service.stop();
    world.start_service();
    stays();
    let _ = event(&worker, "started", &worker.conversation());
    the_note_goes_away(&world);

    gives_a_note(&world, &worker, &there);
    worker.kill();
    world.wait_for_soldier("worker-shop", "state", "ended");
    the_note_goes_away(&world);
}

// VERIFIES service:file-is-read-as-the-caller
// VERIFIES doctor:category-runs-alone
#[test]
#[ignore = "A file is read with the access of the caller: needs `agents-army restart`, `agents-army handoff`, and `agents-army refresh`"]
fn a_note_ends_with_its_process() {
    let world = World::new();
    let (worker, there) = worker_with_a_note(&world);
    let _ = world.user(&["restart", "worker-shop"]).ok();
    assert!(!worker.runs());
    the_note_goes_away(&world);

    let worker = world.agent("worker-shop");
    world.wait_for_soldier("worker-shop", "state", "idle");
    let _ = handoff::ready(&worker, "refresh");
    worker.start_turn("Go on in a fresh context.");
    gives_a_note(&world, &worker, &there);
    let _ = handoff::refresh(&world, "worker-shop", &worker);
    the_note_goes_away(&world);
}

#[track_caller]
fn has(world: &World, id: &str) {
    assert_eq!(world.soldier("worker-shop")["conversation"], id);
}

/// `other` is the soldier that has the conversation `id`.
#[track_caller]
fn a_start_elsewhere_changes_nothing(
    world: &World,
    worker: &Agent,
    own: &str,
    id: &str,
    other: Option<&str>,
) {
    let output = event(worker, "started", id);
    has(world, own);
    assert_eq!(output.stderr.lines().count(), 1, "{output}");
    assert_eq!(output.stdout.trim(), "", "{output}");
    let next = other.map_or_else(
        || "agents-army adopt --conversation".to_owned(),
        |other| format!("agents-army resume {other}"),
    );
    if other.is_none() {
        let _ = output.error_says(&next);
    }
    has_a_note(world, "worker-shop", other, &next);
}

/// The conversation `there` belongs to another soldier, and `own` to the worker.
#[track_caller]
fn the_rest_of_the_event_counts(world: &World, worker: &Agent, own: &str, there: &str) {
    // The rest of such an event counts.
    let _ = event(worker, "prompt", there);
    world.wait_for_soldier("worker-shop", "state", "working");
    let output = event(worker, "turn_ended", there);
    // A line on stdout could begin the next turn, again and again.
    assert_eq!(output.stdout.trim(), "", "{output}");
    assert_eq!(output.stderr.lines().count(), 1, "{output}");
    world.wait_for_soldier("worker-shop", "state", "idle");
    has(world, own);

    // The empty session of the retired captain can have a question of its own.
    let mut items = world.pending();
    items.retain(|item| item["soldier"] == "worker-shop");
    assert!(items.is_empty(), "{items:?}");

    // A new conversation is an own one, with a file and before it has one.
    let next = talk(world, "1c6f3a8b-2d4e-4f60-9bac-1d2e3f4a5b6c");
    for id in [
        &next,
        "2d704b9c-3e5f-4071-8cbd-2e3f4a5b6c7d",
        own,
        &next,
        own,
    ] {
        let _ = event(worker, "started", id);
        has(world, id);
    }
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn an_event_takes_no_conversation_of_another_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let old = talk(&world, "0b5e2f7a-1c3d-4e5f-8a9b-0c1d2e3f4a5b");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("Look at the door.");
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let general = world.open("general", "general", &shop.dir);
    general.start_turn("The word is heron.");
    general.end_turn();
    let own = worker.conversation();
    has(&world, &own);
    let _ = talk(&world, &old);
    let there = general.conversation();
    for (id, other) in [(&there, Some("general")), (&old, None)] {
        a_start_elsewhere_changes_nothing(&world, &worker, &own, id, other);
    }
    the_rest_of_the_event_counts(&world, &worker, &own, &there);
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
#[ignore = "A file is read with the access of the caller: needs `agents-army retire`, `agents-army handoff`, and `agents-army refresh`"]
fn an_event_gives_only_an_own_conversation() {
    let world = World::new();
    let [shop, blog, wiki] = ["shop", "blog", "wiki"].map(|name| world.project(name));
    let old = talk(&world, "0b5e2f7a-1c3d-4e5f-8a9b-0c1d2e3f4a5b");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("Look at the door.");
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");
    // Each other conversation began after the start of the worker.
    let general = world.open("general", "general", &shop.dir);
    general.start_turn("The word is heron.");
    general.end_turn();
    let first = world.open("captain-blog", "captain", &blog.dir);
    let _ = handoff::ready(&first, "refresh");
    first.start_turn("Go on in a fresh context.");
    let _ = handoff::refresh(&world, "captain-blog", &first);
    let gone = world.open("captain-wiki", "captain", &wiki.dir);
    let _ = world.user(&["retire", "captain-wiki", "--now"]).ok();
    let own = worker.conversation();
    has(&world, &own);

    // The file of the old conversation changed after the start of the worker.
    let _ = talk(&world, &old);
    for (id, other) in [
        (general.conversation(), Some("general")),
        (first.conversation(), Some("captain-blog")),
        (gone.conversation(), Some("captain-wiki")),
        (old, None),
    ] {
        a_start_elsewhere_changes_nothing(&world, &worker, &own, &id, other);
    }

    let there = general.conversation();
    the_rest_of_the_event_counts(&world, &worker, &own, &there);
    nothing_of_the_others_is_kept(&world, &worker, &there);
}

/// The worker refreshes after an event with the conversation of the general.
#[track_caller]
fn nothing_of_the_others_is_kept(world: &World, worker: &Agent, there: &str) {
    let own = worker.conversation();
    let _ = event(worker, "started", there);
    let with_the_word = || {
        let mut paths = Vec::new();
        for (path, (_, content)) in world.snapshot(STATE) {
            if String::from_utf8_lossy(&content).contains("The word is heron.") {
                paths.push(path);
            }
        }
        paths
    };
    let id = handoff::ready(worker, "refresh");
    let known = with_the_word();
    worker.start_turn("Go on in a fresh context.");
    let next = handoff::refresh(world, "worker-shop", worker);
    assert_eq!(with_the_word(), known, "a copy of another conversation");
    // The copy goes up to the last turn.
    let copy = next.run(&["handoff", "show", &id, "--file", "conversation"]);
    let _ = copy
        .ok()
        .says("Look at the door.")
        .says("Go on in a fresh context.")
        .never_says("The word is heron.");
    // The first conversation still belongs to this soldier.
    assert_ne!(next.conversation(), own);
    let _ = event(&next, "started", &own);
    assert_eq!(world.soldier("worker-shop")["conversation"], own);
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn the_first_event_gives_no_conversation_of_another() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let there = captain.conversation();
    let words = [
        "open",
        "worker",
        "--new",
        "--name",
        "worker-new",
        "--agent",
        "robin",
    ];
    let opening = world.command(&words).dir(&shop.dir).start();
    let worker = world.agent("worker-new");
    let _ = event(&worker, "started", &there);
    let _ = opening.wait().ok();
    let conversation = || world.soldier("worker-new")["conversation"].clone();
    assert_ne!(conversation(), json!(there));
    assert_eq!(world.soldier("captain-shop")["conversation"], json!(there));
    let _ = event(&worker, "started", &worker.conversation());
    assert_eq!(conversation(), json!(worker.conversation()));
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
#[ignore = "A file is read with the access of the caller: needs `agents-army resume`"]
fn a_conversation_in_another_soldier_does_not_come_back() {
    let world = World::new();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let captain = world.open("captain-shop", "captain", &shop.dir);
    captain.start_turn("Look at the door.");
    captain.end_turn();
    let own = captain.conversation();
    let other = world.open("captain-blog", "captain", &blog.dir);
    other.start_turn("The word is heron.");
    other.end_turn();
    let there = other.conversation();
    world.wait_for_soldier("captain-blog", "state", "idle");
    other.end();
    world.wait_for_soldier("captain-blog", "state", "ended");

    // The user goes on with that conversation inside the agent of the captain.
    let _ = event(&captain, "started", &there);
    let _ = event(&captain, "prompt", &there);
    world.wait_for_soldier("captain-shop", "state", "working");
    let _ = event(&captain, "turn_ended", &there);
    world.wait_for_soldier("captain-shop", "state", "idle");
    let known = world.agents().len();
    let resume = ["resume", "captain-blog"];
    let _ = world.user(&resume).refused().error_says("captain-shop");
    assert_eq!(world.agents().len(), known);
    assert!(captain.runs());
    assert_eq!(world.soldier("captain-shop")["conversation"], own);
    assert_eq!(world.soldier("captain-blog")["state"], "ended");
}

/// The user continues a conversation in an agent of their own.
#[track_caller]
pub fn continues(world: &World, dir: &Path, conversation: &str) -> Agent {
    let resume = format!("--resume={conversation}");
    let tab = world.in_lark(dir, &["claude", &resume]);
    let agent = world.agent_on(tab.main());
    agent.wait_until_idle();
    agent.start_turn("Where were we?");
    agent.end_turn();
    agent
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
#[ignore = "A file is read with the access of the caller: needs `agents-army retire`, `agents-army resume`, `agents-army adopt`, `agents-army handoff`, and `agents-army refresh`"]
fn an_agent_of_the_user_has_each_conversation() {
    let world = World::new();
    let [shop, blog, wiki] = ["shop", "blog", "wiki"].map(|name| world.project(name));
    let old = talk(&world, "0b5e2f7a-1c3d-4e5f-8a9b-0c1d2e3f4a5b");
    let has = |name: &str, id: &str| assert_eq!(world.soldier(name)["conversation"], id);

    // The user goes on with a conversation from last week.
    let by_hand = continues(&world, &wiki.dir, &old);
    let name = world.unknown_soldier(&wiki.dir);
    has(&name, &old);
    let _ = world
        .user(&["adopt", &name, "worker", "--name", "worker-wiki"])
        .ok();
    assert_eq!(world.agent("worker-wiki").conversation(), old);
    has("worker-wiki", &old);
    assert!(!by_hand.runs());

    // A running soldier has the conversation.
    let first = world.open("captain-shop", "captain", &shop.dir);
    first.start_turn("The word is wren.");
    first.end_turn();
    let one = first.conversation();
    let by_hand = continues(&world, &blog.dir, &one);
    let name = world.unknown_soldier(&blog.dir);
    let adopt = ["adopt", &name, "worker", "--name", "worker-blog"];
    let _ = world.user(&adopt).refused().error_says("captain-shop");
    assert!(first.runs() && by_hand.runs());

    // An agent of the user runs it, so its ended soldier does not come back.
    first.end();
    world.wait_for_soldier("captain-shop", "state", "ended");
    let known = world.agents().len();
    let resume = ["resume", "captain-shop"];
    let _ = world.user(&resume).refused().error_says(&name);
    assert_eq!(world.agents().len(), known);
    assert!(by_hand.runs());
    let _ = world
        .user(&adopt)
        .refused()
        .error_says("agents-army resume");
    by_hand.end();
    wait_for("end of the agent", || (!by_hand.runs()).then_some(()));
    let _ = world.user(&resume).ok();

    // It goes to an adopted soldier, after the captain began another one.
    let captain = world.agent("captain-shop");
    world.wait_for_soldier("captain-shop", "state", "idle");
    let _ = handoff::ready(&captain, "refresh");
    captain.start_turn("Go on in a fresh context.");
    let captain = handoff::refresh(&world, "captain-shop", &captain);
    let two = captain.conversation();
    captain.end_turn();
    let _ = continues(&world, &blog.dir, &one);
    let name = world.unknown_soldier(&blog.dir);
    let adopt = ["adopt", &name, "worker", "--name", "worker-blog"];
    let _ = world.user(&adopt).ok().says("captain-shop");
    has("worker-blog", &one);
    has("captain-shop", &two);
    let _ = event(&captain, "started", &one);
    has("captain-shop", &two);
    has("worker-blog", &one);

    let worker = world.agent("worker-blog");
    world.wait_for_soldier("worker-blog", "state", "idle");
    let _ = handoff::ready(&worker, "refresh");
    worker.start_turn("Go on in a fresh context.");
    let worker = handoff::refresh(&world, "worker-blog", &worker);
    let _ = event(&captain, "started", &one);
    has("captain-shop", &two);
    has("worker-blog", &worker.conversation());

    let _ = world.user(&["retire", "captain-shop", "--now"]).ok();
    let _ = world.user(&resume).ok();
    assert_eq!(world.agent("captain-shop").conversation(), two);
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn two_conversations_that_the_user_had_by_hand() {
    let world = World::new();
    let [shop, blog, wiki] = ["shop", "blog", "wiki"].map(|name| world.project(name));
    let old = talk(&world, "0b5e2f7a-1c3d-4e5f-8a9b-0c1d2e3f4a5b");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("Look at the door.");
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let first = worker.conversation();
    let refused = |id: &str, own: &str| {
        let output = event(&worker, "started", id);
        assert_eq!(world.soldier("worker-shop")["conversation"], own);
        assert_eq!(output.stdout.trim(), "", "{output}");
        assert_eq!(output.stderr.lines().count(), 1, "{output}");
        output
    };

    // This conversation is older than the worker, and its file changed since then.
    let adopt = "agents-army adopt --conversation";
    let _ = talk(&world, &old);
    let _ = refused(&old, &first).error_says(adopt);

    // Each agent of the user begins after the worker, so its file is newer.
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let there = by_hand.conversation();
    let name = world.unknown_soldier(&blog.dir);
    let _ = refused(&there, &first);
    // The agent goes on with another conversation, and then it ends.
    by_hand.open_conversation(None);
    by_hand.start_turn("The word is wren.");
    by_hand.end_turn();
    let next = by_hand.conversation();
    assert_ne!(next, there);
    world.wait_for_soldier(&name, "conversation", &next);
    let _ = refused(&there, &first).error_says(adopt);
    by_hand.end();
    wait_for("end of the agent", || (!by_hand.runs()).then_some(()));
    let _ = refused(&there, &first).error_says(adopt);
    world.service.stop();
    world.start_service();
    for id in [&there, &next] {
        let _ = refused(id, &first).error_says(adopt);
    }

    // An earlier conversation of the worker stays its own one, also after the user
    // went on with it in another agent.
    let second = talk(&world, "1c6f3a8b-2d4e-4f60-9bac-1d2e3f4a5b6c");
    let goes_to = |id: &str| {
        let output = event(&worker, "started", id);
        assert_eq!(output.stderr, "", "{output}");
        assert_eq!(world.soldier("worker-shop")["conversation"], id);
    };
    goes_to(&second);
    let _ = continues(&world, &wiki.dir, &first);
    let name = world.unknown_soldier(&wiki.dir);
    assert_eq!(world.soldier(&name)["conversation"], first);
    goes_to(&first);
}

// VERIFIES service:file-is-read-as-the-caller
// VERIFIES doctor:category-runs-alone
#[test]
fn an_agent_by_hand_is_named_with_its_place() {
    let world = World::new();
    world.configure("[places]\ndesktop = \"roost\"\n");
    let [shop, blog, wiki] = ["shop", "blog", "wiki"].map(|name| world.project(name));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    world.wait_for_soldier("worker-shop", "state", "idle");
    let own = worker.conversation();
    let line = |id: &str| {
        let output = event(&worker, "started", id);
        assert_eq!(world.soldier("worker-shop")["conversation"], own);
        assert_eq!(output.stderr.lines().count(), 1, "{output}");
        output
    };
    // A number in the name or in the id is no place.
    let holds = |output: &Output, name: &str, id: &str, part: &str| {
        let text = output.stderr.replace(name, "").replace(id, "");
        let mut words = text.split(|letter: char| !letter.is_alphanumeric());
        assert!(words.any(|word| word == part), "no `{part}` in {output}");
    };

    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let there = by_hand.conversation();
    let name = world.unknown_soldier(&blog.dir);
    let tabs = world.terminal.tabs();
    let tab = tabs.iter().find(|tab| tab.dir == blog.dir).unwrap();
    world.desktop.move_window(&tab.desktop_window, Some("7"));
    let focus = format!("agents-army focus {name}");
    let output = line(&there).error_says(&focus);
    for part in [&tab.session, &tab.id, "7"] {
        holds(&output, &name, &there, part);
    }
    has_a_note(&world, "worker-shop", Some(&name), &focus);
    // The user can take this step.
    let _ = world.user(&["focus", &name]).ok();
    assert_eq!(world.terminal.front().unwrap().id, tab.id);

    // The agent goes on with another conversation.
    by_hand.open_conversation(None);
    by_hand.start_turn("The word is wren.");
    by_hand.end_turn();
    world.wait_for_soldier(&name, "conversation", &by_hand.conversation());
    let adopt = "agents-army adopt --conversation";
    let output = line(&there).error_says(adopt);
    assert!(!output.stderr.contains("agents-army focus"), "{output}");
    has_a_note(&world, "worker-shop", Some(&name), adopt);
    by_hand.end();
    wait_for("end of the agent", || (!by_hand.runs()).then_some(()));
    // An ended agent has no name that the user could still use.
    wait_for("note with no name", || {
        let (found, _) = note(&world, "worker-shop", Some(&name), "");
        (!found).then_some(())
    });
    has_a_note(&world, "worker-shop", None, adopt);
    let output = line(&there).error_says(adopt);
    assert!(!output.stderr.contains("agents-army focus"), "{output}");
    has_a_note(&world, "worker-shop", None, adopt);

    // No profile knows this terminal, so the program finds no tab.
    let terminal = world.in_terminal_with(&["claude"], &wiki.dir, WIDE, &[]);
    let by_hand = world.agent_on(&terminal);
    by_hand.wait_until_idle();
    by_hand.start_turn("The word is wren.");
    by_hand.end_turn();
    let there = by_hand.conversation();
    let name = world.unknown_soldier(&wiki.dir);
    let output = line(&there).error_says(&name).error_says("Projects/wiki");
    let process = by_hand.pid().to_string();
    holds(&output, &name, &there, &process);
    assert!(!output.stderr.contains("agents-army focus"), "{output}");
    let result = world.user(&["doctor", "service", "--json"]).json();
    let mut checks = result["checks"].as_array().unwrap().iter();
    let found = checks.any(|check| {
        let text = format!("{} {}", check["text"], check["next"]);
        let parts = ["worker-shop", &name, "Projects/wiki", &process];
        check["result"] == "note"
            && parts.iter().all(|part| text.contains(part))
            && !text.contains("agents-army focus")
    });
    assert!(found, "no note with the process in {result}");
}
