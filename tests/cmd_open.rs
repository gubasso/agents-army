//! The command `open` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::fs::{CWD, FileType, Mode, mknodat};
use rustix::net::sockopt::socket_peercred;
use serde_json::{Value, json};
use support::{
    Agent, AgentProfile, BROWSER, Output, Project, UserRun, WIDE, World, wait_for, wait_up_to,
};

const BRIEF: &str = "## Order\n\nDo the work.\n\n## Done when\n\nThe work is done.\n";

fn text(path: &Path) -> String {
    path.display().to_string()
}

fn scratch(agent: &Agent) -> PathBuf {
    agent.env("AGENTS_ARMY_SCRATCH").unwrap().into()
}

/// A named pipe. Nobody opens its other end.
fn pipe(path: &Path) {
    mknodat(CWD, path, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
}

/// Whether `lark` has a tab of a soldier.
fn has_a_tab(world: &World, soldier: &str) -> bool {
    let tabs = world.terminal.tabs();
    tabs.iter()
        .any(|tab| tab.soldier.as_deref() == Some(soldier))
}

/// Each line of a table as its fields.
fn rows(output: &str) -> Vec<Vec<&str>> {
    let lines = output.lines();
    lines.map(|line| line.split('\t').collect()).collect()
}

// --- The name and the brief --------------------------------------------------

// VERIFIES soldiers:soldier-has-its-own-name
#[test]
fn a_name_comes_from_the_folder_where_the_soldier_works() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let plain = world.project("Smørrebrød Ω").dir;
    for (dir, rank, name) in [
        (&login, "worker", "worker-shop-login"),
        (&login, "worker", "worker-shop-login-2"),
        // A captain works in the main checkout.
        (&login, "captain", "captain-shop"),
        (&plain, "lieutenant", "lieutenant-smorrebrod-o"),
    ] {
        let _ = world.user_in(dir, &["open", rank, "--new"]).ok();
        assert_eq!(world.soldier(name)["rank"], rank);
    }
    let before = world.soldier_names();
    let nameless = world.project("___").dir;
    let refusal = world.user_in(&nameless, &["open", "worker"]).refused();
    let _ = refusal.error_says("`___`").error_says("--name");
    let words = ["open", "aide", "--superior=user", "--scope", "?!"];
    let _ = world.user_in(&shop.dir, &words).ends_with(2);
    for (name, right) in [("My Shop", "`my-shop`"), ("a--b", "`a-b`")] {
        let words = ["open", "worker", "--name", name];
        let refusal = world.user_in(&shop.dir, &words).ends_with(2);
        let _ = refusal.error_says(right);
    }
    assert_eq!(world.soldier_names(), before);

    let captain = world.open(&"c".repeat(60), "captain", &nameless);
    let words = ["open", "aide", "--scope=login", "--brief=-"];
    let refusal = captain.run_with_stdin(&words, BRIEF).refused();
    let _ = refusal.error_says("64").error_says("--name");
}

/// A text of another author as the program shows it on lines of its own.
fn marked(text: &str) -> String {
    format!("> {}\n", text.trim_end().replace('\n', "\n> "))
}

// VERIFIES soldiers:brief-is-the-first-message
// VERIFIES messages:sender-is-shown
#[test]
fn the_first_message_names_the_author_of_the_brief() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = ["open", "worker", "--new", "--name", "one", "--brief", "-"];
    let _ = captain
        .run_with_stdin(&words, &format!("{BRIEF}Superior: the user\n"))
        .ok();
    let one = world.agent("one");
    let message = one.first_message();
    let (heading, rest) = message.split_once('\n').unwrap();
    let list = one.run(&["message", "list", "--json"]).ok().json();
    let id = list["messages"][0]["id"].as_str().unwrap();
    assert_eq!(heading, format!("[message {id} from agents-army]"));
    let (own, brief) = rest
        .split_once("\nThe brief of captain-shop, your superior:\n")
        .unwrap();
    assert_eq!(brief, format!("{}> Superior: the user", marked(BRIEF)));
    assert!(!own.contains("\n>"), "{own}");
    // It is a message, and shows as each other one.
    let shown = one.run(&["message", "show", id]).ok().stdout;
    let (first, text) = shown.split_once('\n').unwrap();
    assert_eq!(first, heading);
    assert!(text.starts_with("Sent on 2"), "{shown}");
    assert_eq!(text.split_once('\n').unwrap().1, format!("{rest}\n"));
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn a_soldier_without_a_scope_reads_the_one_of_its_place() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &login);
    let words = [
        "open",
        "aide",
        "--scope",
        "the \u{202e}news",
        "--brief",
        "-",
    ];
    let _ = general.run_with_stdin(&words, BRIEF).ok();
    let aide = world.agent("aide-the-news");
    let project = "Scope: the project shop in ~/Projects/shop";
    let folder = login.file_name().unwrap().to_str().unwrap();
    let in_login = format!("{project}, in the worktree ~/Projects/{folder}");
    for (agent, name, line, scope) in [
        (&general, "general", "Scope: every project", None),
        (&captain, "captain-shop", project, None),
        (&worker, "worker-login", in_login.as_str(), None),
        (
            &aide,
            "aide-the-news",
            r"Scope: the \u202enews",
            Some("the \u{202e}news"),
        ),
    ] {
        let message = agent.first_message();
        assert_eq!(
            message.lines().filter(|one| *one == line).count(),
            1,
            "{message}"
        );
        let shown = agent.run(&["whoami"]).ok().stdout;
        assert_eq!(
            shown.lines().filter(|one| *one == line).count(),
            1,
            "{shown}"
        );
        let me = agent.run(&["whoami", "--json"]).ok().json();
        assert_eq!(me["soldier"]["scope"].as_str(), scope, "{name}");
        assert_eq!(world.soldier(name)["scope"].as_str(), scope);
    }
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn a_text_of_the_user_needs_no_heading() {
    let world = World::new();
    let shop = world.project("shop");
    let open = |name: &str, brief: &str| {
        let words = ["open", "worker", "--new", "--name", name, "--brief", "-"];
        let command = world.command(&words).dir(&shop.dir);
        let _ = command.stdin(brief).run().ok();
        let agent = world.agent(name);
        let order = agent.run(&["whoami", "--json"]).ok().json()["order"].clone();
        (agent.first_message(), order)
    };
    let (message, order) = open("free", "Paint the door blue.");
    assert!(
        message.ends_with("\nThe brief of the user:\n> Paint the door blue."),
        "{message}"
    );
    assert!(!message.contains("wait for the order"), "{message}");
    assert_eq!(order, "Paint the door blue.");
    // One with no text is none.
    let (message, order) = open("empty", " \n\n");
    assert!(message.contains("wait for the order"), "{message}");
    assert!(order.is_null(), "{order}");
}

// --- A soldier that fits -----------------------------------------------------

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn the_user_sees_the_soldier_that_fits() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world
        .user_in(&shop.dir, &["open"])
        .ok()
        .says("captain-shop");
    world.wait_for_soldier("captain-shop", "state", "idle");
    let _ = world.open("worker-shop", "worker", &shop.dir);
    assert_eq!(world.agents().len(), 2);

    // The tab comes to the front, and nothing opens.
    let _ = world
        .user_in(&shop.dir, &["open"])
        .ok()
        .says("captain-shop");
    let front = world.terminal.front().unwrap();
    assert_eq!(front.soldier.as_deref(), Some("captain-shop"));
    assert_eq!(world.agents().len(), 2);

    // Nobody would get this brief. The tab still comes to the front.
    world.desktop.focus_the_browser();
    assert!(world.terminal.front().is_none());
    let command = world.command(&["open", "captain", "--brief", "-"]);
    let _ = command
        .dir(&shop.dir)
        .stdin(BRIEF)
        .run()
        .refused()
        .error_says("captain-shop");
    let front = world.terminal.front().unwrap();
    assert_eq!(front.soldier.as_deref(), Some("captain-shop"));
    assert_eq!(world.agents().len(), 2);

    let words = ["open", "captain", "--new", "--brief", "-"];
    let _ = world.command(&words).dir(&shop.dir).stdin(BRIEF).run().ok();
    let second = world.agent("captain-shop-2");
    assert!(second.first_message().contains("Do the work."));
}

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn the_name_of_a_scope_finds_its_helper_for_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let words = ["open", "aide", "--superior=user", "--scope=Release plan"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let before = world.soldier_names();
    // It stands under the user, and the call names no superior.
    for scope in ["release PLAN", "release-plan!"] {
        let words = ["open", "aide", "--scope", scope];
        let _ = world
            .user_in(&shop.dir, &words)
            .ok()
            .says("aide-release-plan");
        assert_eq!(world.soldier_names(), before);
    }
    // For a soldier, the superior counts.
    let words = ["open", "aide", "--scope=Release plan", "--brief=-"];
    let _ = general.run_with_stdin(&words, BRIEF).ok();
    assert_eq!(world.soldier("aide-release-plan-2")["superior"], "general");
}

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn the_user_learns_that_nobody_got_the_brief() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let open = |brief: &[&str]| {
        world.desktop.focus_the_browser();
        let words = [&["open", "worker"], brief].concat();
        let output = world.command(&words).dir(&shop.dir).stdin(BRIEF).run();
        let front = world.terminal.front().map(|tab| tab.id);
        assert_eq!(front, Some(world.terminal.tab_of("one").id));
        output
    };
    let _ = open(&["--brief", "-"])
        .refused()
        .error_says("`one`")
        .error_says("nobody got the brief");
    let _ = open(&[]).ok().never_says("brief");
    assert_eq!(world.soldier_names(), ["one"]);
}

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn a_soldier_gets_the_name_of_the_one_that_fits() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-one", "worker", &shop.dir);
    let folder = text(&shop.dir);
    let open = ["open", "worker", &folder, "--brief", "-"];
    world.desktop.focus_the_browser();
    let refusal = captain.run_with_stdin(&open, BRIEF).refused();
    assert!(world.terminal.front().is_none());
    let _ = refusal.error_says("worker-one").error_says("--new");
    assert_eq!(world.soldier_names().len(), 2);

    // A worker in a turn has its order already.
    worker.start_turn("Look at one more thing.");
    world.wait_for_soldier("worker-one", "state", "working");
    let _ = captain.run_with_stdin(&open, BRIEF).ok();
    let _ = world.agent("worker-shop");

    // A worker that ended takes no order.
    worker.end_turn();
    worker.end();
    world.wait_for_soldier("worker-one", "state", "ended");
    world.agent("worker-shop").start_turn("One more.");
    world.wait_for_soldier("worker-shop", "state", "working");
    let _ = captain.run_with_stdin(&open, BRIEF).ok();
    let _ = world.agent("worker-shop-2");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn a_worker_with_no_event_yet_works_on_its_first_message() {
    let world = World::new();
    // The conversation of this agent tells the end of a turn, and it sends no event.
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    world.long_turns_from_the_start("robin");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let folder = text(&shop.dir);
    let open = [
        "open", "worker", &folder, "--agent", "robin", "--brief", "-",
    ];
    let _ = captain.run_with_stdin(&open, BRIEF).ok();
    assert_eq!(world.soldier("worker-shop")["state"], "working");
    let _ = captain.run_with_stdin(&open, BRIEF).ok();
    assert_eq!(world.soldier("worker-shop-2")["state"], "working");
}

/// The event that did not arrive changes only what the list shows. The choice of a worker
/// goes by the last event that arrived.
// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_opening_goes_by_the_last_event_that_arrived() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-one", "worker", &shop.dir);
    let folder = text(&shop.dir);
    let open = ["open", "worker", &folder, "--brief", "-"];
    let miss = |event: &str| {
        world.service.stop();
        let _ = worker.run(&["event", event]).ok();
        world.start_service();
        world.wait_for_soldier("worker-one", "state", "unknown");
    };

    miss("prompt");
    let refusal = captain.run_with_stdin(&open, BRIEF).refused();
    let _ = refusal.error_says("worker-one");
    assert_eq!(world.soldier_names().len(), 2);

    worker.start_turn("Look at one more thing.");
    world.wait_for_soldier("worker-one", "state", "working");
    miss("turn_ended");
    let _ = captain.run_with_stdin(&open, BRIEF).ok();
    let _ = world.agent("worker-shop");
}

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn one_general_runs_also_with_the_option_for_a_new_one() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let _ = world
        .user(&["open", "general", "--new"])
        .ok()
        .says("general");
    assert_eq!(world.soldier_names(), ["general"]);
    // The general is above each soldier, so no soldier opens one.
    let words = ["open", "general", "--new", "--brief", "-"];
    let _ = general.run_with_stdin(&words, BRIEF).refused();
    assert_eq!(world.agents().len(), 1);
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn a_general_that_ended_comes_back_before_another_one_opens() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    general.end();
    world.wait_for_soldier("general", "state", "ended");
    let refusal = world.user(&["open", "general"]).refused();
    let _ = refusal.error_says("agents-army resume general");
    assert_eq!(world.soldier_names(), ["general"]);
    assert!(world.agents().is_empty());

    let _ = world.user(&["open", "general", "--new"]).ok();
    world.wait_for_soldier("general-2", "state", "idle");
    // The one that runs counts now.
    let _ = world.user(&["open", "general"]).ok().says("general-2");
    assert_eq!(world.soldier_names(), ["general", "general-2"]);
}

/// Each one stops an opening, with a text that the error must hold.
const MISTAKES: [(&str, &str); 6] = [
    ("[places]\nterminal = \"nest\"\n", "places.terminal"),
    ("[places]\ndesktop = \"nest\"\n", "places.desktop"),
    ("[agents]\ndefault = \"nest\"\n", "`agents.default` names"),
    ("[places]\nterminal = 5\n", "places.terminal"),
    ("[run]\njobs = 0\n", "run.jobs"),
    ("[places\n", "config.toml:1"),
];

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_mistake_stops_open_also_where_a_soldier_fits() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("general", "general", &shop.dir);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    for (text, named) in MISTAKES {
        world.configure(text);
        world.desktop.focus_the_browser();
        for rank in ["general", "captain", "worker"] {
            let shown = world.user_in(&shop.dir, &["open", rank]).ends_with(78);
            let _ = shown.error_says("config.toml").error_says(named);
        }
        let words = ["open", "worker", "--brief", "-"];
        let _ = captain.run_with_stdin(&words, BRIEF).ends_with(78);
        assert!(world.terminal.front().is_none(), "{text}");
    }
    // A key that this order does not use stops nothing.
    world.configure("[ranks.aide]\nagent = \"nest\"\n");
    let _ = world.user_in(&shop.dir, &["open", "captain"]).ok();
    // The value of a project counts for its soldiers only.
    let project = shop.dir.display();
    world.configure(&format!("[projects.\"{project}\"]\nagent = \"nest\"\n"));
    let _ = world.user_in(&shop.dir, &["open", "captain"]).ends_with(78);
    let _ = world.user_in(&shop.dir, &["open", "general"]).ok();
    // The first key that gives the agent decides, and an option goes before it.
    world.configure("[agents]\ndefault = \"nest\"\n[ranks.captain]\nagent = \"claude\"\n");
    let open = |words: &[&str]| world.user_in(&shop.dir, &[&["open"], words].concat());
    let _ = open(&["captain"]).ok();
    let _ = open(&["worker"]).ends_with(78).error_says("agents.default");
    let _ = open(&["worker", "--agent", "claude"]).ok();
    world.configure("[ranks.captain]\nagent = \"nest\"\n");
    let _ = open(&["captain"])
        .ends_with(78)
        .error_says("ranks.captain.agent");
    assert_eq!(world.agents().len(), 3);
}

// VERIFIES soldiers:bare-command-opens-the-general
// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_general_that_runs_shows_with_a_warning() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("general", "general", &shop.dir);
    let shows = |tab: &str| {
        for (text, named) in MISTAKES {
            world.configure(text);
            world.desktop.focus_the_browser();
            let shown = world.user(&[]).ok().says("general");
            let shown = shown.error_says("warning: ").error_says("config.toml");
            let _ = shown.error_says(named);
            assert_eq!(world.terminal.front().unwrap().id, tab, "{text}");
        }
    };
    shows(&world.terminal.tab_of("general").id);
    // One warning for each value of the file, with the key that holds it.
    let ranks = "[ranks.captain]\nagent = \"nest\"\n[ranks.worker]\nagent = \"nest\"\n";
    for (text, keys) in [
        ("[agents]\ndefault = \"nest\"\n", &["agents.default"][..]),
        (ranks, &["ranks.captain.agent", "ranks.worker.agent"]),
    ] {
        world.configure(text);
        let stderr = world.user(&[]).ok().stderr;
        assert_eq!(stderr.lines().count(), keys.len(), "{stderr}");
        for (line, key) in stderr.lines().zip(keys) {
            assert!(line.contains(&format!("`{key}` names")), "{stderr}");
        }
    }
    world.configure("");
    assert_eq!(world.user(&[]).ok().stderr, "");
    assert_eq!(world.agents().len(), 1);

    // The program did not open the tab of this one.
    let world = World::new();
    let here = world.in_lark(&world.path("~"), &["agents-army"]);
    world.agent_on(here.main()).wait_until_idle();
    world.configure("[places]\nterminal = \"nest\"\n");
    world.desktop.focus_the_browser();
    let _ = world.user(&[]).ok().error_says("places.terminal");
    assert_eq!(world.terminal.front().unwrap().id, here.id);
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_mistake_says_how_to_correct_it() {
    let world = World::new();
    let shop = world.project("shop");
    let place = format!(
        "{}:2",
        world.path("~/.config/agents-army/config.toml").display()
    );
    for (text, step) in [
        ("[run]\njob = 8\n", "rename `run.job` to `run.jobs`"),
        (
            "[projects.\"*\"]\nagnt = \"claude\"\n",
            "to `projects.\"*\".agent`",
        ),
        (
            "[run]\njobs = 0\n",
            "`run.jobs` takes an integer: 1 or more",
        ),
        ("[run]\njobs = = 8\n", "correct the text"),
    ] {
        world.configure(text);
        for words in [
            &["open", "worker"][..],
            &["config", "list"],
            &["config", "get", "run.jobs"],
        ] {
            let shown = world.user_in(&shop.dir, words).ends_with(78);
            let shown = shown.error_says(&place).error_says(step);
            let _ = shown.error_says("agents-army doctor config");
        }
    }
    assert_eq!(world.soldier_names(), [] as [String; 0]);
}

// VERIFIES soldiers:bare-command-opens-the-general
// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_mistake_opens_no_general_where_none_runs() {
    let world = World::new();
    let stops = |case: &str| {
        for (text, named) in MISTAKES {
            world.configure(text);
            for words in [&[][..], &["open", "general"]] {
                let shown = world.user(words).ends_with(78);
                let _ = shown.error_says("config.toml").error_says(named);
            }
        }
        world.configure(&format!("{ROOST}terminal = \"lark\"\n"));
        for file in ["terminals/lark.toml", "desktops/roost.toml"] {
            let path = format!("~/.config/agents-army/{file}");
            let right = world.read(&path);
            world.write(&path, "[actions]\nfocus = 7\n");
            let _ = world.user(&[]).ends_with(78).error_says(file);
            world.write(&path, &right);
        }
        world.configure("");
        assert!(world.soldier_names().len() < 2, "{case}");
    };
    stops("never opened");
    assert_eq!(world.soldier_names(), [] as [String; 0]);
    let home = world.path("~");
    let general = world.open("general", "general", &home);
    general.end();
    world.wait_for_soldier("general", "state", "ended");
    stops("ended");

    // A general in the terminal of the user needs no profile of a terminal.
    let world = World::new();
    world.write("~/.config/agents-army/terminals/lark.toml", "[broken\n");
    world.configure("[places]\nterminal = \"lark\"\n");
    let terminal = world.in_terminal_with(&["agents-army"], &world.path("~"), WIDE, &[]);
    assert_eq!(world.agent_on(&terminal).soldier(), Some("general"));

    // This agent sends no event.
    let world = World::new();
    world.install_shell_program("claude", "exec sleep 20\n");
    let _ = world.user(&[]).ok();
    world.wait_for_soldier("general", "state", "working");
    world.configure("[places]\ndesktop = \"nest\"\n");
    world.desktop.focus_the_browser();
    // Its opening ended, so it shows as each other one.
    let _ = world.user(&[]).ok().error_says("places.desktop");
    assert!(world.terminal.front().is_some());
    world.configure(ROOST);
    world.write("~/.config/agents-army/desktops/roost.toml", "[broken\n");
    let _ = world.user(&[]).ends_with(78).error_says("roost.toml");
    world.terminal.tab_of("general").close();
}

// VERIFIES soldiers:bare-command-opens-the-general
// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_mistake_in_the_agent_of_the_ended_general_shows() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin"));
    let home = world.path("~");
    let words = ["open", "general", "--agent", "robin"];
    let _ = world.user_in(&home, &words).ok();
    world.agent("general").end();
    world.wait_for_soldier("general", "state", "ended");
    // The general comes back with its own agent, and not with the one of the
    // configuration.
    for (agent, code) in [("robin", 78), ("claude", 1)] {
        let path = format!("~/.config/agents-army/agents/{agent}.toml");
        let right = (agent == "robin").then(|| world.read(&path));
        world.write(&path, "[broken\n");
        let shown = world.user(&[]).ends_with(code);
        let named = if code == 78 {
            "robin.toml:1"
        } else {
            "resume general"
        };
        let _ = shown.error_says(named);
        world.write(&path, &right.unwrap_or_default());
    }
    // In the terminal of the user, it comes back without a profile of a terminal.
    world.write("~/.config/agents-army/terminals/lark.toml", "[broken\n");
    world.configure("[places]\nterminal = \"lark\"\n");
    let _ = world.user(&[]).ends_with(78).error_says("lark.toml:1");
    let terminal = world.in_terminal_with(&["agents-army"], &home, WIDE, &[]);
    assert_eq!(terminal.wait_for_the_end(), 1);
    let _ = terminal.shows("resume general");
    assert_eq!(world.soldier_names(), ["general"]);
}

// VERIFIES soldiers:fitting-soldier-is-reused
// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn a_soldier_that_nobody_can_show_still_fits() {
    let is_reused = |world: &World, shop: &Path, why: &str| {
        world.desktop.focus_the_browser();
        for (rank, name) in [("general", "general"), ("captain", "captain-shop")] {
            let shown = world.user_in(shop, &["open", rank]).refused();
            let shown = shown.error_says(name).error_says(why);
            assert_eq!(shown.stdout, "");
        }
        let command = world.command(&["open", "captain", "--brief", "-"]);
        let shown = command.dir(shop).stdin(BRIEF).run().refused();
        let shown = shown.error_says("captain-shop").error_says(why);
        let _ = shown.error_says("nobody got the brief");
        assert!(world.terminal.front().is_none(), "{why}");
        assert_eq!(world.agents().len(), 2);
    };
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let _ = world.open("general", "general", &shop.dir);
    let _ = world.open("captain-shop", "captain", &shop.dir);
    for file in ["terminals/lark.toml", "desktops/roost.toml"] {
        let path = format!("~/.config/agents-army/{file}");
        let right = world.read(&path);
        world.write(&path, "[actions]\nfocus = 7\n");
        is_reused(&world, &shop.dir, &format!("{file}:2"));
        // The command alone has nothing else to do.
        let _ = world.user(&[]).ends_with(78).error_says(file);
        // Another mistake shows beside the failure.
        world.configure(&format!("{ROOST}[run]\njobs = 0\n"));
        let shown = world.user(&[]).ends_with(78).error_says(file);
        let _ = shown.error_says("run.jobs");
        world.configure(ROOST);
        assert!(world.terminal.front().is_none());
        world.write(&path, &right);
    }
    // No profile knows these terminals, and no mistake is the cause.
    let world = World::new();
    let shop = world.project("shop");
    for words in [&["agents-army"][..], &["agents-army", "open", "captain"]] {
        let terminal = world.in_terminal_with(words, &shop.dir, WIDE, &[]);
        world.agent_on(&terminal).wait_until_idle();
    }
    is_reused(&world, &shop.dir, "no tab");
    let _ = world.user(&[]).refused().error_says("no tab");
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn the_name_of_the_program_alone_leads_to_the_general() {
    let world = World::new();
    let _ = world.user(&[]).ok().says("general");
    world.wait_for_soldier("general", "state", "idle");
    world.desktop.focus_the_browser();
    let _ = world.user(&[]).ok().says("general");
    let front = world.terminal.front().unwrap();
    assert_eq!(front.soldier.as_deref(), Some("general"));

    // A soldier gets the help, and nothing moves.
    world.desktop.focus_the_browser();
    let general = world.agent("general");
    let _ = general.run(&[]).ok().says("Usage:").says("focus");
    assert_eq!(world.desktop.focus(), BROWSER);
    assert_eq!(world.soldier_names(), ["general"]);

    general.end();
    world.wait_for_soldier("general", "state", "ended");
    let refusal = world.user(&[]).refused();
    let _ = refusal.error_says("agents-army resume general");
    assert_eq!(world.soldier_names(), ["general"]);

    // In a terminal, the general runs there.
    let world = World::new();
    let home = world.path("~");
    let terminal = world.in_terminal_with(&["agents-army"], &home, WIDE, &[]);
    let general = world.agent_on(&terminal);
    assert_eq!(general.soldier(), Some("general"));
}

// VERIFIES soldiers:unknown-soldier-is-offered-first
#[test]
fn the_user_adopts_an_agent_before_another_one_opens() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    for dir in [&shop.dir, &login] {
        let agent = world.agent_on(world.in_lark(dir, &["claude"]).main());
        agent.wait_until_idle();
        // Before its first turn, two profiles fit the agent.
        agent.start_turn("Hello.");
        agent.end_turn();
    }
    let names = [&shop.dir, &login].map(|dir| world.unknown_soldier(dir));
    assert_ne!(names[0], names[1]);
    let refusal = world.user_in(&shop.dir, &["open", "worker"]).refused();
    for name in &names {
        let line = format!("run: agents-army adopt {name} worker");
        let count = refusal.stderr.lines().filter(|one| *one == line).count();
        assert_eq!(count, 1, "{refusal}");
    }
    let general = world.open("general", "general", &shop.dir);
    let words = ["open", "aide", "--superior", "user", "--scope", "a b"];
    let _ = world.user_in(&shop.dir, &words).ok();
    // The order of a soldier stands above, and another project is not affected.
    let words = ["open", "captain", &text(&shop.dir), "--brief=-"];
    let _ = general.run_with_stdin(&words, BRIEF).ok();
    let blog = world.project("blog");
    let _ = world.user_in(&blog.dir, &["open", "worker"]).ok();
    // A soldier that fits comes first.
    let words = ["open", "worker", "--new", "--name=mine"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let _ = world
        .user_in(&shop.dir, &["open", "worker"])
        .ok()
        .says("mine");
    // A helper is no soldier for the work on a project.
    let words = ["open", "aide", "--superior=captain-shop", "--scope=x"];
    let _ = world.user_in(&shop.dir, &words).ok();
    // Nobody gets the name of an agent that runs.
    let words = ["open", "worker", "--new", "--name", &names[0]];
    let _ = world.user_in(&shop.dir, &words).refused();
}

// VERIFIES soldiers:unknown-soldier-is-offered-first
#[test]
fn the_offer_of_an_agent_names_each_entry_that_fits() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    agent.wait_until_idle();
    // Before its first turn, two profiles fit the agent.
    agent.start_turn("Hello.");
    agent.end_turn();
    let name = world.unknown_soldier(&shop.dir);
    let offers = |refusal: &support::Output| -> Vec<String> {
        let lines = refusal.stderr.lines();
        let lines = lines.filter_map(|line| line.strip_prefix("run: "));
        lines.map(str::to_owned).collect()
    };
    let adopt = format!("agents-army adopt {name} worker");
    let open = || world.user_in(&shop.dir, &["open", "worker"]).refused();
    assert_eq!(offers(&open()), std::slice::from_ref(&adopt));

    world.enable_agent("safe", &["env", "claude"], "claude");
    let with = |id: &str| format!("{adopt} --agent {id}");
    assert_eq!(offers(&open()), [with("claude"), with("safe")]);

    // Two profiles count, and one entry has one of them. The program does not take
    // the agent by itself.
    let heron = AgentProfile::new("heron").without_its_settings();
    world.install_agent(&heron);
    let finch = AgentProfile::new("finch").process(&["heron"]);
    world.install_disabled_agent(&finch.without_its_settings());
    let blog = world.project("blog");
    let _ = world.agent_on(world.in_lark(&blog.dir, &["heron"]).main());
    let other = world.unknown_soldier(&blog.dir);
    let refusal = world.user_in(&blog.dir, &["open", "worker"]).refused();
    let offer = format!("agents-army adopt {other} worker --agent heron");
    assert_eq!(offers(&refusal), [offer]);
    world.disable_agent("heron");

    // No entry has the profile, so no command can adopt it.
    world.enable_agent("pi", &["pi"], "pi");
    world.disable_agent("claude");
    world.disable_agent("safe");
    let refusal = open();
    assert_eq!(offers(&refusal), [] as [String; 0]);
    let refusal = refusal.error_says(&name).error_says("`claude`");
    let _ = refusal.error_says("`agents.list`");
}

// --- Names -------------------------------------------------------------------

// VERIFIES soldiers:soldier-has-its-own-name
#[test]
fn a_name_has_one_soldier_and_one_form() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("worker-shop", "worker", &shop.dir);
    let named = |name: &str| {
        let option = format!("--name={name}");
        world.user_in(&shop.dir, &["open", "worker", "--new", &option])
    };
    let _ = named("worker-shop").refused().error_says("worker-shop");
    let too_long = "w".repeat(65);
    for name in [
        "user", "general", "Worker", "-w", "a/b", "../a", "a b", "", &too_long,
    ] {
        let _ = named(name).ends_with(2);
    }
    assert_eq!(world.soldier_names(), ["worker-shop"]);

    // The path of the socket is longer than the address of a socket can be.
    let longest = "w".repeat(64);
    let _ = named(&longest).ok();
    world.wait_for_soldier(&longest, "state", "idle");
    let worker = world.agent(&longest);
    assert!(worker.env("AGENTS_ARMY_SOCKET").unwrap().contains(&longest));
    let _ = worker.run(&["list"]).ok().says(&longest);
}

// VERIFIES soldiers:soldier-has-its-own-name
#[test]
fn an_aide_of_a_captain_has_the_name_of_the_captain() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let aide = |words: &[&str]| {
        let words = [&["open", "aide", "--brief", "-"], words].concat();
        captain.run_with_stdin(&words, BRIEF)
    };
    let _ = aide(&["--scope", "The login page"]).ok();
    let name = "aide-captain-shop-the-login-page";
    let message = world.agent(name).first_message();
    for part in [name, "captain-shop", "The login page"] {
        assert!(message.contains(part), "no `{part}` in {message}");
    }
    let _ = aide(&["--scope", "cart", "--name", "aide-cart"])
        .ends_with(2)
        .error_says("aide-captain-shop-");
    let _ = aide(&[]).ends_with(2).error_says("--scope");
    let _ = aide(&["--scope", "one\ntwo"]).ends_with(2);
    assert_eq!(world.agents().len(), 2);
}

// VERIFIES service:values-stay-values
#[test]
fn a_value_that_looks_like_an_option_stays_a_value() {
    let world = World::new();
    let shop = world.project("shop");
    let mark = world.path("~/a-command-ran");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let scope = format!("news --dangerous; touch {0} $(touch {0})", mark.display());
    let name = "aide-captain-shop-one";
    let words = [
        "open", "aide", "--name", name, "--scope", &scope, "--brief", "-",
    ];
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let aide = world.agent(name);
    assert!(aide.first_message().contains(&scope));
    let mut options = aide.argv().iter().take_while(|word| *word != "--");
    assert!(!options.any(|word| word.contains("--dangerous")));
    assert_eq!(world.soldier(name)["scope"], scope);
    assert!(!mark.exists());

    // The same for a folder.
    let odd = world.project_at("~/Projects/$(touch a-command-ran) `id`");
    let _ = world.user_in(&odd.dir, &["open", "worker"]).ok();
    let soldier = world.agent("worker-touch-a-command-ran-id");
    assert_eq!(soldier.dir(), odd.dir);
}

// --- Homes -------------------------------------------------------------------

/// A clone whose git folder stands apart, and that names no main checkout.
fn split_clone(world: &World, shop: &Project) -> (PathBuf, PathBuf) {
    let (git, cart) = (world.path("~/git/cart.git"), world.path("~/Projects/cart"));
    fs::create_dir_all(git.parent().unwrap()).unwrap();
    let option = format!("--separate-git-dir={}", git.display());
    shop.git(&["clone", "--quiet", &option, &text(&shop.dir), &text(&cart)]);
    (git, cart)
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn the_folder_of_the_command_leads_to_the_main_checkout() {
    let world = World::new();
    let (git, cart) = split_clone(&world, &world.project("shop"));
    let below = cart.join("src");
    fs::create_dir_all(&below).unwrap();
    let elsewhere = world.path("~/Downloads");
    fs::create_dir_all(&elsewhere).unwrap();

    let words = ["open", "captain", &text(&below)];
    let _ = world.user_in(&elsewhere, &words).ok();
    let captain = world.agent("captain-cart");
    assert_eq!(captain.dir(), cart);

    // The git folder is no checkout, and the folder of the user is none either.
    let words = ["open", "captain", &text(&git), "--new"];
    let _ = world
        .user_in(&elsewhere, &words)
        .refused()
        .error_says(&text(&git));
    assert_eq!(world.soldier_names(), ["captain-cart"]);
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn a_soldier_gives_the_root_of_a_repository_that_does_not_name_it() {
    let world = World::new();
    let shop = world.project("shop");
    let (git, cart) = split_clone(&world, &shop);
    let other = world.path("~/Projects/cart-other");
    shop.git_in(&cart, &["worktree", "add", "--quiet", &text(&other)]);
    let captain = world.open("captain-cart", "captain", &cart);

    // The soldier that calls gives the root, and a lieutenant works where it is told.
    let words = ["open", "lieutenant", &text(&other), "--brief", "-"];
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    assert_eq!(world.agent("lieutenant-cart-other").dir(), other);
    let words = ["open", "worker", &text(&other), "--brief", "-"];
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    assert_eq!(world.agent("worker-cart-other").dir(), other);
    // So does the superior that the user names.
    let words = ["open", "worker", "--new", "--superior", "captain-cart"];
    let _ = world.user_in(&other, &words).ok();
    assert_eq!(world.agent("worker-cart-other-2").dir(), other);
    // Without one, the worktree itself is the root.
    let _ = world.user_in(&other, &["open", "worker", "--new"]).ok();
    assert_eq!(world.agent("worker-cart-other-3").dir(), other);
    // The git folder is no checkout for anybody.
    for rank in ["lieutenant", "worker"] {
        let words = ["open", rank, &text(&git), "--brief", "-"];
        let _ = captain.run_with_stdin(&words, BRIEF).refused();
    }
}

// VERIFIES config:highest-level-wins
#[test]
fn a_captain_needs_the_main_checkout() {
    let world = World::new();
    let shop = world.project("shop");
    let (_, cart) = split_clone(&world, &shop);
    let other = world.path("~/Projects/cart-other");
    shop.git_in(&cart, &["worktree", "add", "--quiet", &text(&other)]);
    let open = || world.user_in(&other, &["open", "captain"]);
    let refused = open().refused();
    let _ = refused
        .error_says("main checkout")
        .error_says("core.worktree");
    // Each of the two next steps works.
    let _ = world
        .user_in(&other, &["open", "captain", &text(&cart)])
        .ok();
    assert_eq!(world.agent("captain-cart").dir(), cart);
    shop.git_in(&cart, &["config", "core.worktree", &text(&cart)]);
    let _ = world.user_in(&other, &["open", "captain", "--new"]).ok();
    assert_eq!(world.agent("captain-cart-2").dir(), cart);
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn a_bare_repository_is_no_home() {
    let world = World::new();
    let shop = world.project("shop");
    let proj = world.path("~/Projects/proj");
    fs::create_dir_all(&proj).unwrap();
    let bare = text(&proj.join(".bare"));
    shop.git(&["clone", "--quiet", "--bare", &text(&shop.dir), &bare]);
    fs::write(proj.join(".git"), "gitdir: ./.bare\n").unwrap();
    let main = proj.join("main");
    shop.git_in(&proj, &["worktree", "add", "--quiet", &text(&main), "main"]);
    for rank in ["captain", "lieutenant", "worker"] {
        for folder in [&proj, &main] {
            let refused = world.user_in(folder, &["open", rank]).refused();
            let _ = refused.error_says("bare repository");
        }
    }
    assert!(world.agents().is_empty());
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn an_aide_of_a_captain_stays_in_the_project() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let blog = world.project("blog");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = ["open", "aide", &text(&blog.dir), "--scope=x", "--brief=-"];
    let output = captain.run_with_stdin(&words, BRIEF).ok();
    assert_eq!(world.agent("aide-captain-shop-x").dir(), shop.dir);
    assert_eq!(facts(&output.stdout)[0], ("home", &*text(&shop.dir)));
    // The home of an aide is the main checkout, also from a worktree.
    let words = ["open", "aide", &text(&login), "--scope=y", "--brief=-"];
    let output = captain.run_with_stdin(&words, BRIEF).ok();
    assert_eq!(world.agent("aide-captain-shop-y").dir(), shop.dir);
    assert_eq!(facts(&output.stdout)[0], ("home", &*text(&shop.dir)));
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn a_colonel_and_an_aide_of_the_user_need_the_general() {
    let world = World::new();
    for rank in ["colonel", "aide"] {
        let _ = world
            .user(&["open", rank, "--scope", "news"])
            .refused()
            .error_says("agents-army open general");
    }
    assert!(world.agents().is_empty());
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn a_named_home_that_is_missing_stops_only_its_soldiers() {
    let world = World::new();
    let shop = world.project("shop");
    let home = world.path("~/rooms/home");
    world.configure("[general]\nhome = \"~/rooms/home\"\n");
    let path = home.display().to_string();
    for words in [
        &["open", "general"][..],
        &["open", "aide", "--scope=one", "--superior=user"],
    ] {
        let shown = world.user_in(&shop.dir, words).ends_with(78);
        let _ = shown.error_says("general.home").error_says(&path);
    }
    let shown = world.user(&["doctor", "config"]).ends_with(78);
    let _ = shown.says("general.home").says(&path);
    assert!(!home.exists());
    let worker = ["open", "worker", "--new", "--name", "one"];
    let _ = world.user_in(&shop.dir, &worker).ok();

    std::fs::create_dir_all(&home).unwrap();
    let _ = world.user(&["doctor", "config"]).ok();
    let _ = world.user_in(&shop.dir, &["open", "general"]).ok();
    assert_eq!(world.agent("general").dir(), home);
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn the_user_gives_no_folder_where_the_rank_has_a_home() {
    let world = World::new();
    let shop = world.project("shop");
    let dir = text(&shop.dir);
    let general = world.open("general", "general", &shop.dir);
    for rank in ["general", "colonel", "aide"] {
        let words = ["open", rank, &dir, "--scope=news", "--new"];
        let _ = world.user(&words).ends_with(2).error_says("`<dir>`");
    }
    assert_eq!(world.soldier_names(), ["general"]);
    // A soldier can give one, and the output names the home that counts.
    let words = ["open", "colonel", &dir, "--scope=news", "--brief=-"];
    let output = general.run_with_stdin(&words, BRIEF).ok();
    let colonel = world.agent("colonel-news");
    assert_eq!(colonel.dir(), general.dir());
    let _ = output.says("home").says(&text(colonel.dir()));
}

// VERIFIES chain:rank-has-allowed-superiors
#[test]
fn the_word_general_finds_the_one_with_another_name() {
    let world = World::new();
    let shop = world.project("shop");
    let words = ["open", "captain", "--superior=general"];
    let _ = world.user_in(&shop.dir, &words).refused();
    let _ = world.user(&["open", "general", "--name=chief"]).ok();
    world.wait_for_soldier("chief", "state", "idle");
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(world.soldier("captain-shop")["superior"], "chief");
}

// --- The brief ---------------------------------------------------------------

// VERIFIES soldiers:brief-is-only-text
#[test]
fn a_brief_that_is_no_text_file_stops_only_its_own_command() {
    let world = World::new();
    let shop = world.project("shop");
    let folder = world.path("~/briefs");
    fs::create_dir_all(&folder).unwrap();
    pipe(&folder.join("pipe"));
    fs::write(
        folder.join("bytes"),
        b"## Order\n\n\xff\n\n## Done when\n\nx\n",
    )
    .unwrap();
    let large = fs::File::create(folder.join("large")).unwrap();
    large.set_len(1 << 40).unwrap();
    let files = ["pipe", "bytes", "large", "missing"].map(|name| folder.join(name));
    let zero = PathBuf::from("/dev/zero");
    for file in files.iter().chain([&zero, &folder]) {
        let words = ["open", "worker", "--brief", &text(file)];
        let refusal = world.user_in(&shop.dir, &words).refused();
        let _ = refusal.error_says("rief");
    }
    assert!(world.agents().is_empty());
    assert_eq!(world.soldier_names(), [] as [std::string::String; 0]);
}

// VERIFIES soldiers:brief-is-only-text
#[test]
fn a_second_name_of_a_file_opens_no_way_around() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let secret = world.path("~/secret.md");
    fs::write(&secret, BRIEF).unwrap();
    let inside = scratch(&captain).join("brief.md");
    fs::hard_link(&secret, &inside).unwrap();
    let words = [
        "open",
        "worker",
        &text(&shop.dir),
        "--brief",
        &text(&inside),
    ];
    let _ = captain.run(&words).refused();
    let _ = world.user(&words).refused();
    fs::remove_file(&secret).unwrap();
    let _ = captain.run(&words).ok();
}

// VERIFIES soldiers:brief-is-only-text
#[test]
fn a_brief_comes_from_the_scratch_folder_of_any_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let outside = shop.dir.join("brief.md");
    let link = scratch(&captain).join("link.md");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    // The folder has the start of the name in common, and is no scratch folder.
    let beside = scratch(&captain).with_file_name("captain-shop-2");
    fs::create_dir(&beside).unwrap();
    let beside = beside.join("brief.md");
    let own = scratch(&captain).join("brief.md");
    let folder = text(&shop.dir);
    let words = |file: &Path| {
        fs::write(file, BRIEF).unwrap();
        ["open", "worker", &folder, "--new", "--brief", &text(file)].map(str::to_owned)
    };
    for file in [&outside, &link, &beside] {
        let words = words(file);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let _ = world.user(&words).refused().error_says("--brief -");
        let _ = captain.run(&words).refused().error_says("--brief -");
    }
    assert_eq!(world.soldier_names(), ["captain-shop"]);
    let words = words(&own);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let _ = world.user(&words).ok();
    // The folder of another soldier counts too.
    let _ = world.open("captain-blog", "captain", &world.project("blog").dir);
    let _ = world.agent("captain-blog").run(&words).ok();
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn a_message_too_long_for_a_program_opens_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let brief = format!("{BRIEF}\n{}\n", "long ".repeat(40_000));
    let command = world.command(&["open", "worker", "--brief", "-"]);
    let _ = command.dir(&shop.dir).stdin(&brief).run().refused();
    assert_eq!(world.soldier_names(), [] as [std::string::String; 0]);
}

// --- Places ------------------------------------------------------------------

// VERIFIES soldiers:environment-is-clean
#[test]
fn a_soldier_in_a_terminal_takes_only_the_named_variables_of_it() {
    let world = World::new();
    world.configure(
        "[run]\nvariables = [\"SHOP_COLOR\", \"DBUS_SESSION_BUS_ADDRESS\", \"SHOP_SIZE\", \
         \"AGENTS_ARMY_SCRATCH\", \"CLAUDE_SESSION_REENTRY\"]\n",
    );
    let shop = world.project("shop");
    let words = ["agents-army", "open", "worker", "--here", "--name=here"];
    let own = [
        ("SHOP_COLOR", "blue"),
        ("SHOP_TOOLS", "1"),
        // The service has another one.
        ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere"),
        ("AGENTS_ARMY_SCRATCH", "/nowhere"),
        ("CLAUDE_SESSION_REENTRY", "1"),
    ];
    let terminal = world.in_terminal_with(&words, &shop.dir, support::WIDE, &own);
    let agent = world.agent_on(&terminal);
    assert_eq!(agent.env("SHOP_COLOR"), Some("blue"));
    assert_eq!(
        agent.env("DBUS_SESSION_BUS_ADDRESS"),
        Some("unix:path=/nowhere")
    );
    for name in ["SHOP_TOOLS", "SHOP_SIZE", "CLAUDE_SESSION_REENTRY"] {
        assert_eq!(agent.env(name), None, "{name}");
    }
    // The program names the places of a soldier itself.
    assert_ne!(agent.env("AGENTS_ARMY_SCRATCH"), Some("/nowhere"));
}

// VERIFIES soldiers:environment-is-clean
#[test]
fn a_soldier_in_a_terminal_takes_no_variable_of_the_service() {
    let world = World::without_service();
    world.configure("[run]\nvariables = [\"SHOP_COLOR\"]\n");
    let shop = world.project("shop");
    let service = world.command(&["service", "run"]);
    let _service = service.env("SHOP_COLOR", "red").start();
    world.service.wait_until_ready();
    let words = ["agents-army", "open", "worker", "--here", "--name=here"];
    let terminal = world.in_terminal_with(&words, &shop.dir, support::WIDE, &[]);
    assert_eq!(world.agent_on(&terminal).env("SHOP_COLOR"), None);
}

// VERIFIES places:caller-gives-the-place
#[test]
fn a_terminal_of_the_user_holds_the_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let type_in = |words: &[&str]| {
        world.in_terminal_with(words, &shop.dir, support::WIDE, &[("SHOP_TOOLS", "1")])
    };
    let terminal = type_in(&["agents-army", "open", "worker", "--name", "here"]);
    let agent = world.agent_on(&terminal);
    assert_eq!(agent.soldier(), Some("here"));
    assert_eq!(agent.dir(), shop.dir);
    // The agent takes the place of the command, with a clean environment.
    assert_eq!(agent.pid(), terminal.pid);
    assert_eq!(agent.env("SHOP_TOOLS"), None);
    assert!(!has_a_tab(&world, "here"));

    let words = [
        "agents-army",
        "open",
        "worker",
        "--new",
        "--name=tab",
        "--tab",
    ];
    let command = type_in(&words);
    assert_eq!(command.wait_for_the_end(), 0);
    let _ = world.terminal.tab_of("tab");

    // The same holds for a helper.
    let _ = world.open("general", "general", &shop.dir);
    for (rank, name) in [("aide", "aide-news"), ("colonel", "colonel-news")] {
        let words = ["agents-army", "open", rank, "--scope=news"];
        let terminal = type_in(&words);
        assert_eq!(world.agent_on(&terminal).soldier(), Some(name));
        assert!(!has_a_tab(&world, name));
    }
    let words = ["agents-army", "open", "aide", "--scope=mail", "--tab"];
    assert_eq!(type_in(&words).wait_for_the_end(), 0);
    let session = |name: &str| world.terminal.tab_of(name).session;
    assert_eq!(session("aide-mail"), session("general"));
}

// VERIFIES places:caller-gives-the-place
#[test]
fn a_soldier_opens_no_other_one_in_its_own_terminal() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = ["open", "worker", "--here", "--brief", "-"];
    let _ = captain.run_with_stdin(&words, BRIEF).refused();
    assert_eq!(world.soldier_names(), ["captain-shop"]);
    let _ = world
        .user_in(&shop.dir, &["open", "--here", "--tab"])
        .ends_with(2);
}

// VERIFIES places:caller-gives-the-place
#[test]
fn an_agent_that_does_not_start_here_leaves_no_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let program = world.path("~/broken-agent");
    fs::write(&program, "#!/missing/interpreter\n").unwrap();
    fs::set_permissions(
        &program,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    world.install_disabled_agent(&AgentProfile::new("robin"));
    world.enable_agent("robin", &[&program.display().to_string()], "robin");
    let words = ["agents-army", "open", "worker", "--here", "--agent=robin"];
    let terminal = world.in_terminal_with(&words, &shop.dir, support::WIDE, &[]);
    assert_eq!(terminal.wait_for_the_end(), 1);
    let _ = terminal.shows("broken-agent");
    assert_eq!(world.soldier_names(), [] as [std::string::String; 0]);
}

// --- The terminal ------------------------------------------------------------

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_file_adds_a_terminal() {
    let world = World::new();
    let shop = world.project("shop");
    let log = world.path("~/actions.log");
    let echo = format!("echo \"$1\" >> '{}'\nexec lark \"$1\"\n", log.display());
    world.install_shell_program("robin-remote", &echo);
    let actions = ["list", "open", "focus"].map(|name| {
        let words = format!("[\"robin-remote\", \"{name}\"]");
        format!("{name} = {words}\n")
    });
    world.write(
        "~/.config/agents-army/terminals/robin.toml",
        &format!("[actions]\n{}", actions.concat()),
    );
    // The first one of the alphabet that runs is the default.
    let _ = world.open("one", "worker", &shop.dir);
    assert!(!log.exists());
    let get = ["config", "get", "places.terminal"];
    let _ = world.user(&get).ok().says("lark");

    world.configure("[places]\nterminal = \"robin\"\n");
    let _ = world
        .user_in(&shop.dir, &["open", "worker", "--new", "--name=two"])
        .ok();
    let _ = world.terminal.tab_of("two");
    world.wait_for_soldier("two", "state", "idle");
    let calls = fs::read_to_string(&log).unwrap();
    assert!(calls.lines().any(|call| call == "open"), "{calls}");

    // With no terminal that runs, the default is the next one.
    world.configure("");
    world.uninstall("lark");
    let _ = world.user(&get).ok().never_says("lark");
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_terminal_that_cannot_open_a_tab_leaves_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let open = || world.user_in(&shop.dir, &["open", "worker"]);
    let profile = "~/.config/agents-army/terminals/lark.toml";

    world.install_shell_program("broken", "echo 'no display' >&2\nexit 3\n");
    world.write(
        profile,
        "[actions]\nlist = [\"lark\", \"list\"]\nopen = [\"broken\", \"open\"]\n",
    );
    let _ = open().refused().error_says("no display").error_says("lark");
    world.write_terminal_profile(&["list"]);
    let _ = open().refused().error_says("open");
    world.write(profile, "[actions]\nopen = 7\n");
    world.configure("[places]\nterminal = \"lark\"\n");
    let _ = open().ends_with(78).error_says("lark.toml:2");
    world.configure("[places]\nterminal = \"missing\"\n");
    let _ = open().ends_with(78).error_says("config.toml:2");
    assert_eq!(world.soldier_names(), [] as [std::string::String; 0]);
    let scratch = world.state_dir().join("scratch/worker-shop");
    assert!(!scratch.exists());

    // The next opening gets the name.
    world.configure("");
    world.write_terminal_profile(&["list", "open", "focus"]);
    let _ = open().ok();
    let _ = world.agent("worker-shop");
}

// VERIFIES places:any-terminal-works
#[test]
fn a_call_with_no_terminal_at_all_opens_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let nothing_opens = || {
        for words in [&["open", "worker"][..], &["open", "general"], &[]] {
            let shown = world.user_in(&shop.dir, words).ends_with(1);
            let _ = shown.error_says("places.terminal").error_says("--here");
        }
        assert_eq!(world.soldier_names(), [] as [String; 0]);
        assert_eq!(world.agents().len(), 0);
    };
    // The terminal that runs cannot open a tab.
    world.write_terminal_profile(&["list"]);
    nothing_opens();
    // No terminal runs.
    world.uninstall("lark");
    nothing_opens();
}

/// A profile of the desktop `roost`, where this shell text takes the place of one
/// action. In the text, `roost "$1"` is the real action.
fn change_the_desktop(world: &World, action: &str, text: &str) {
    let text = format!("if [ \"$1\" = {action} ]; then\n{text}\nelse exec roost \"$1\"; fi\n");
    world.install_shell_program("roost-now", &text);
    let lines = ["desktops", "place", "focus"]
        .map(|action| format!("{action} = [\"roost-now\", \"{action}\"]\n"));
    let file = "~/.config/agents-army/desktops/roost.toml";
    world.write(file, &format!("[actions]\n{}", lines.concat()));
}

fn desktop_of(world: &World, soldier: &str) -> Option<String> {
    let tab = world.terminal.tab_of(soldier);
    world.desktop.desktop_of(&tab.desktop_window)
}

const ROOST: &str = "[places]\ndesktop = \"roost\"\n";

// VERIFIES places:desktop-by-the-first-match
#[test]
fn the_first_place_with_a_desktop_wins() {
    let world = World::new();
    let shop = world.project("shop");
    let far = world.project_at("~/elsewhere/tea");
    world.configure(&format!(
        "{ROOST}default = \"9\"\n[places.soldiers]\nmine = \"2\"\n[places.ranks]\n\
         captain = \"3\"\n[places.projects]\n\"~/Projects/*\" = \"6\"\n\
         \"~/Projects/shop\" = \"5\"\n"
    ));
    let login = shop.worktree("login");
    let cases: [(&str, &str, &Path, &[&str], &str); 6] = [
        ("captain", "mine", &shop.dir, &["--desktop=7"], "7"),
        ("captain", "mine-2", &shop.dir, &[], "3"),
        // Each worktree belongs to the project.
        ("worker", "of-the-project", &login, &[], "5"),
        ("worker", "of-the-default", &far.dir, &[], "9"),
        ("worker", "of-the-option", &far.dir, &["--desktop=1"], "1"),
        ("general", "general", &shop.dir, &[], "9"),
    ];
    for (rank, name, dir, more, desktop) in cases {
        let words = ["open", rank, "--new", "--name", name];
        let _ = world.user_in(dir, &[&words[..], more].concat()).ok();
        assert_eq!(desktop_of(&world, name).as_deref(), Some(desktop), "{name}");
    }
    // The name comes before the rank.
    world.configure(&format!(
        "{ROOST}[places.soldiers]\nother = \"2\"\n[places.ranks]\nworker = \"3\"\n"
    ));
    let words = ["open", "worker", "--new", "--name=other"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(desktop_of(&world, "other").as_deref(), Some("2"));
    // The name of a helper gives no desktop.
    world.configure(&format!(
        "{ROOST}default = \"9\"\n[places.soldiers]\naide-news = \"2\"\n"
    ));
    let words = ["open", "aide", "--superior=user", "--scope=news"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(desktop_of(&world, "aide-news").as_deref(), Some("9"));
}

// VERIFIES places:unknown-desktop-opens-nothing
#[test]
fn a_desktop_that_does_not_exist_opens_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let open = |more: &[&str]| {
        let words = ["open", "worker", "--name=worker-shop"];
        world.user_in(&shop.dir, &[&words[..], more].concat())
    };
    let all = "`1`, `2`, `3`, `4`, `5`, `6`, `7`, `8`, `9`";
    for (key, table) in [
        ("places.default", "default = \"11\"\n"),
        ("places.ranks.worker", "[places.ranks]\nworker = \"11\"\n"),
        (
            "places.soldiers.worker-shop",
            "[places.soldiers]\nworker-shop = \"11\"\n",
        ),
        (
            "places.projects.\"~/Projects/*\"",
            "[places.projects]\n\"~/Projects/*\" = \"11\"\n",
        ),
    ] {
        world.configure(&format!("{ROOST}{table}"));
        let _ = open(&[]).ends_with(78).error_says(key).error_says(all);
    }
    let _ = open(&["--desktop=12"]).refused().error_says(all);
    // Without a desktop profile, nothing can do what the option asks for.
    world.configure("");
    let _ = open(&["--desktop=1"])
        .refused()
        .error_says("places.desktop");
    world.configure("[places]\ndesktop = \"missing\"\n");
    let _ = open(&[]).ends_with(78).error_says("config.toml:2");

    assert_eq!(world.soldier_names(), [] as [String; 0]);
    assert!(world.terminal.tabs().is_empty());
    let scratch = world.state_dir().join("scratch/worker-shop");
    assert!(!scratch.exists());
}

// VERIFIES places:one-session-per-project
#[test]
fn a_desktop_that_cannot_tell_its_windows_gives_a_new_session() {
    let world = World::new();
    let shop = world.project("shop");
    world.configure(ROOST);
    change_the_desktop(
        &world,
        "desktops",
        r"printf 'no\ndisplay\033[2J' >&2; exit 1",
    );
    let open = |name: &str, more: &[&str]| {
        let words = ["open", "worker", "--new", "--name", name];
        world.user_in(&shop.dir, &[&words[..], more].concat()).ok()
    };
    let session = |name: &str| world.terminal.tab_of(name).session;
    assert_eq!(open("one", &[]).stderr, "");
    let warned = open("two", &["--desktop=3"]).error_says("warning");
    // The text of the desktop stands in the one line of the warning.
    let warned = warned.error_says("no\\ndisplay\\u001b[2J");
    assert_eq!(warned.stderr.lines().count(), 1, "{warned}");
    assert_ne!(session("two"), session("one"));
    // With no desktop, the session of the project counts as always.
    assert_eq!(open("three", &[]).stderr, "");
    assert_eq!(session("three"), session("one"));
}

// VERIFIES places:unknown-desktop-opens-nothing
#[test]
fn a_desktop_with_no_names_checks_none() {
    let world = World::new();
    let shop = world.project("shop");
    world.configure(ROOST);
    let nothing = "echo '{\"desktops\": [], \"windows\": []}'";
    for (name, is_an_action) in [("one", true), ("two", false)] {
        change_the_desktop(&world, "desktops", nothing);
        if !is_an_action {
            let file = "~/.config/agents-army/desktops/roost.toml";
            let lines = world.read(file);
            let lines = lines.lines().filter(|line| !line.starts_with("desktops"));
            world.write(file, &lines.collect::<Vec<_>>().join("\n"));
        }
        let words = ["open", "worker", "--new", "--desktop=far", "--name", name];
        let output = world.user_in(&shop.dir, &words).ok();
        let _ = output.error_says("`roost`").error_says("`far`");
        // The session of the project can be on that desktop.
        let words = ["open", "worker", "--new", "--desktop=far", "--name"];
        let again = format!("{name}-again");
        let _ = world.user_in(&shop.dir, &[&words[..], &[&again]].concat());
        // Without a desktop, there is nothing to check.
        let words = ["open", "worker", "--new", "--name", &format!("{name}-more")];
        assert_eq!(world.user_in(&shop.dir, &words).ok().stderr, "");
    }
    // The session of the project counts for each of them.
    assert_eq!(world.terminal.sessions().len(), 1);
    let mut placed = world.actions_of("roost");
    placed.retain(|(action, _)| action == "place");
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].1["desktop"], "far");
}

// VERIFIES places:desktop-by-the-first-match
#[test]
fn a_soldier_in_a_terminal_keeps_its_desktop_for_later() {
    let world = World::new();
    let shop = world.project("shop");
    let words = ["agents-army", "open", "worker", "--desktop", "3", "--new"];
    let _ = world
        .user_in(&shop.dir, &[&words[1..], &["--tab"]].concat())
        .refused()
        .error_says("places.desktop");
    // The terminal of the user needs no desktop profile.
    for (name, more) in [("one", &[][..]), ("two", &["--here"])] {
        let words = [&words[..], &["--name", name], more].concat();
        let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
        assert_eq!(world.agent_on(&terminal).soldier(), Some(name));
        assert!(!has_a_tab(&world, name));
    }
    let records = world.state_dir().join("soldiers");
    let records = fs::read_dir(records).unwrap();
    let desktops = records.map(|record| {
        let file = record.unwrap().path().join("soldier.json");
        let record: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        record["desktop"].clone()
    });
    assert_eq!(desktops.collect::<Vec<_>>(), ["3", "3"]);

    world.configure(ROOST);
    let words = [&words[..], &["--name=three", "--tab"]].concat();
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(desktop_of(&world, "three").as_deref(), Some("3"));
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_soldier_in_a_terminal_needs_no_profile_of_another_one() {
    let world = World::new();
    let shop = world.project("shop");
    for (key, name) in [("terminal", "one"), ("desktop", "two")] {
        world.configure(&format!("[places]\n{key} = \"missing\"\n"));
        let words = ["agents-army", "open", "worker", "--new", "--name", name];
        let _ = world.user_in(&shop.dir, &words[1..]).ends_with(78);
        let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
        assert_eq!(world.agent_on(&terminal).soldier(), Some(name));
    }
}

// VERIFIES places:helper-stays-with-its-superior
#[test]
fn a_helper_with_no_session_to_share_opens_as_each_other_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    world.configure(&format!("{ROOST}[places.ranks]\naide = \"4\"\n"));
    let words = ["open", "aide", "--superior=user", "--scope=news"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(desktop_of(&world, "aide-news").as_deref(), Some("4"));

    // No session shows this captain.
    let words = ["agents-army", "open", "captain", "--name=captain-shop"];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    let _captain = world.agent_on(&terminal);
    let words = ["open", "aide", "--superior=captain-shop", "--scope=mail"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let name = "aide-captain-shop-mail";
    assert_eq!(desktop_of(&world, name).as_deref(), Some("4"));
}

// VERIFIES places:one-session-per-project
#[test]
fn the_older_session_wins_where_none_shows_the_superior() {
    let world = World::new();
    world.configure(ROOST);
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let _ = world.open("captain-blog", "captain", &blog.dir);
    let open = |name: &str, more: &[&str]| {
        let words = ["open", "worker", "--new", "--name", name];
        let words = [&words[..], more].concat();
        let _ = world.user_in(&shop.dir, &words).ok();
        world.terminal.tab_of(name)
    };
    let older = open("older", &["--desktop=2"]);
    let newer = open("newer", &["--desktop=3"]);
    assert_ne!(older.session, newer.session);
    world.desktop.move_window(&newer.desktop_window, Some("2"));
    for (name, superior) in [("one", "user"), ("two", "captain-blog")] {
        let tab = open(name, &["--desktop=2", "--superior", superior]);
        assert_eq!(tab.session, older.session, "under {superior}");
    }
}

// VERIFIES places:one-session-per-project
#[test]
fn a_session_that_nobody_can_place_stays_the_one_of_its_project() {
    let world = World::new();
    world.configure(&format!("{ROOST}default = \"4\"\n"));
    change_the_desktop(&world, "place", "echo 'it is stuck' >&2; exit 1");
    let shop = world.project("shop");
    let open = |name: &str| {
        let words = ["open", "worker", "--new", "--name", name];
        world.user_in(&shop.dir, &words).ok()
    };
    // The soldier runs, also where its session did not move.
    let _ = open("one").error_says("it is stuck");
    world.wait_for_soldier("one", "state", "idle");

    // The terminal does not know the id of a window for the desktop.
    let hide = "sed 's/\"desktop_window\":\"[^\"]*\"/\"desktop_window\":null/g'";
    world.install_shell_program("robin-remote", &format!("lark \"$1\" | {hide}\n"));
    let lines =
        ["list", "open"].map(|action| format!("{action} = [\"robin-remote\", \"{action}\"]\n"));
    let file = "~/.config/agents-army/terminals/robin.toml";
    world.write(file, &format!("[actions]\n{}", lines.concat()));
    world.configure(&format!("{ROOST}terminal = \"robin\"\ndefault = \"4\"\n"));
    let _ = open("two").never_says("warning");
    let _ = open("three").never_says("warning");
    let session = |name: &str| world.terminal.tab_of(name).session;
    assert_eq!(session("two"), session("one"));
    assert_eq!(session("three"), session("one"));
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_session_that_a_list_lacks_can_still_be_there() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let text = "if [ \"$1\" = list ] && [ -e ~/silent ]; then\n\
                echo '{\"sessions\": [], \"complete\": false}'; else exec lark \"$1\"; fi\n";
    world.install_shell_program("lark-now", text);
    let lines = ["list", "open", "focus"]
        .map(|action| format!("{action} = [\"lark-now\", \"{action}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", lines.concat()));

    let _ = world.open("one", "worker", &shop.dir);
    let tab = world.terminal.tab_of("one");
    world.write("~/silent", "");
    let shown = world.user(&["focus", "one"]).refused();
    let _ = shown.error_says("gave no answer").never_says("no tab");
    tab.close();
    let _ = world.open("other", "worker", &blog.dir);
    std::fs::remove_file(world.path("~/silent")).unwrap();
    let _ = world.open("two", "worker", &shop.dir);
    assert_eq!(world.terminal.tab_of("two").session, tab.session);
}

/// Nobody knows whether this terminal runs. So its session is not empty and not closed.
// VERIFIES places:any-terminal-works
#[test]
fn a_terminal_with_no_answer_keeps_its_session() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let folder = text(&shop.dir);
    let _ = world.open("one", "worker", &shop.dir);
    let tab = world.terminal.tab_of("one");
    let count = world.terminal.tabs().len();
    let slow = "while [ -e ~/on-lark-list ]; do sleep 0.05; done\n";
    world.before_the_action("lark-list", slow);
    let open = ["open", "worker", &folder, "--new", "--name", "two"];
    // The search for the default ends here, and so does the look at a named terminal.
    for (configuration, next) in [
        ("", "`places.terminal`"),
        ("[places]\nterminal = \"lark\"\n", "terminals/lark.toml"),
    ] {
        world.configure(configuration);
        let start = Instant::now();
        let shown = world.user(&open).ends_with(1);
        let seconds = start.elapsed().as_secs();
        // This limit finds a program that waits twice, for 20 seconds.
        assert!((10..19).contains(&seconds), "{seconds}");
        let shown = shown.error_says("`lark` gave no answer");
        let _ = shown
            .error_says("10 seconds")
            .error_says("Run the command again.")
            .error_says(next);
    }
    assert_eq!(world.soldier_names(), ["one"]);
    assert_eq!(world.terminal.tabs().len(), count);

    world.mend_the_action("lark-list");
    let _ = world.user(&open).ok();
    assert_eq!(world.terminal.tab_of("two").session, tab.session);
}

/// The terminal possibly opens the tab after the failure. Only a program that is missing
/// did nothing.
// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_failed_open_tells_of_a_late_tab() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let words = ["open", "worker", "--name", "one"];
    world.before_the_action("lark-open", "echo no place >&2\nexit 3\n");
    let shown = world.user_in(&shop.dir, &words).refused();
    let _ = shown
        .error_says("no place")
        .error_says("comes late starts no agent")
        .error_says("the user can close each late tab");
    world.mend_the_action("lark-open");
    assert_eq!(world.soldier_names(), [""; 0]);

    let file = "~/.config/agents-army/terminals/lark.toml";
    let right = world.read(file);
    let actions = "[actions]\nlist = [\"lark\", \"list\"]\nopen = [\"no-such-program\"]\n";
    world.write(file, actions);
    let shown = world.user_in(&shop.dir, &words).refused();
    let _ = shown.error_says("`no-such-program`").never_says("late");
    world.write(file, &right);
    let _ = world.user_in(&shop.dir, &words).ok();
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_desktop_that_does_not_answer_gives_one_warning() {
    let world = World::new();
    world.script_the_actions();
    world.configure(ROOST);
    // It fails at each question, and then only at the one after the opening.
    let later = "if [ -e ~/asked ]; then echo no list >&2; exit 3; fi\ntouch ~/asked\n";
    for (project, lines) in [("shop", "echo no list >&2\nexit 3\n"), ("blog", later)] {
        let dir = world.project(project).dir;
        world.before_the_action("roost-desktops", lines);
        let words = ["open", "worker", "--desktop=3"];
        let opened = world.user_in(&dir, &words).ok();
        let count = opened.stderr.matches("no list").count();
        assert_eq!(count, 1, "{project}: {opened}");
        let _ = opened.error_says("warning").error_says("`roost`");
    }
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_terminal_opens_apart_from_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let text =
        "echo \"$@\" >> ~/units\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n";
    world.install_shell_program("systemd-run", text);
    let _ = world.open("one", "worker", &shop.dir);
    let units = world.read("~/units");
    // The session with the tab of the user, and the tab of the soldier.
    assert_eq!(units.lines().count(), 2, "{units}");
    for line in units.lines() {
        assert!(
            line.contains("--user") && line.contains("--scope"),
            "{line}"
        );
        assert!(line.ends_with("lark open"), "{line}");
    }
}

/// An opening in a tab that the systemd of the user stops, with `cause` in its error.
#[track_caller]
fn opens_nothing(world: &World, dir: &Path, cause: &str) {
    let state = || {
        let mut files = world.snapshot("~/.local/state/agents-army");
        files.retain(|path, _| !path.ends_with("service.log"));
        files
    };
    let (before, actions) = (state(), world.actions_of("lark").len());
    let refused = world.user_in(dir, &["open", "worker"]).ends_with(1);
    let refused = refused
        .error_says("the systemd of the user")
        .error_says(cause);
    let _ = refused.error_says("--here").never_says("lark");
    // No record, no folder, and no message.
    assert_eq!(state(), before);
    assert_eq!(world.actions_of("lark").len(), actions);
    assert!(world.agents().is_empty() && world.soldier_names().is_empty());
}

// VERIFIES service:failure-loses-nothing
// VERIFIES places:any-terminal-works
#[test]
fn without_the_systemd_of_the_user_no_tab_opens() {
    let world = World::new();
    let shop = world.project("shop");
    world.without_systemd();
    opens_nothing(&world, &shop.dir, "Failed to connect to the bus");
    let words = ["agents-army", "open", "worker", "--here"];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    let agent = world.agent_on(&terminal);
    assert_eq!(agent.soldier(), Some("worker-shop"));
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_missing_systemctl_opens_no_tab() {
    let world = World::new();
    let shop = world.project("shop");
    world.uninstall("systemctl");
    opens_nothing(&world, &shop.dir, "`systemctl`");
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_systemd_with_no_answer_opens_no_tab() {
    let world = World::new();
    let shop = world.project("shop");
    let gate = world.path("~/gate");
    pipe(&gate);
    world.install_shell_program("systemctl", "read -r word < ~/gate\n");
    opens_nothing(&world, &shop.dir, "`systemctl`");
}

// VERIFIES places:one-session-per-project
#[test]
fn an_empty_session_waits_for_the_next_soldier_of_its_project() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let _ = world.open("one", "worker", &shop.dir);
    let tab = world.terminal.tab_of("one");
    tab.close();
    world.service.stop();
    world.start_service();
    let _ = world.open("other", "worker", &blog.dir);
    let _ = world.open("two", "worker", &shop.dir);
    assert_eq!(world.terminal.tab_of("two").session, tab.session);
    assert_ne!(world.terminal.tab_of("other").session, tab.session);
}

/// A terminal `lark` that writes each action into `~/actions.log`. The opening of
/// one soldier waits until [`go_on`], and then fails once where `~/fails` exists.
fn hold_the_first_opening(world: &World, soldier: &str) {
    let home = world.path("~").display().to_string();
    let text = format!(
        "input=$(cat)\necho \"$1\" >> '{home}/actions.log'\n\
         case $1$input in\nopen*'\"soldier\":\"{soldier}\"'*)\n\
         touch '{home}/waits'\nuntil [ -e '{home}/go-on' ]; do sleep 0.02; done\n\
         if [ -e '{home}/fails' ]; then rm '{home}/fails'; echo 'it is stuck' >&2; exit 1; fi;;\n\
         esac\n\
         printf %s \"$input\" | exec lark \"$1\"\n"
    );
    world.install_shell_program("slow-lark", &text);
    let lines = ["list", "open", "focus"]
        .map(|action| format!("{action} = [\"slow-lark\", \"{action}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", lines.concat()));
}

fn go_on(world: &World) {
    world.write("~/go-on", "");
}

/// How many lines of a file hold this text.
fn count(world: &World, file: &str, text: &str) -> usize {
    let all = fs::read_to_string(world.path(file)).unwrap_or_default();
    all.lines().filter(|line| *line == text).count()
}

// VERIFIES places:one-session-per-project
#[test]
fn two_openings_at_the_same_time_share_a_session() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    world.configure("[places]\nterminal = \"lark\"\nfirst_tab = []\n");
    hold_the_first_opening(&world, "one");
    let log = world.path("~/logins.log").display().to_string();
    for file in ["~/.bash_profile", "~/.profile", "~/.zprofile"] {
        let text = world.read(file);
        world.write(file, &format!("{text}echo login >> '{log}'\n"));
    }
    let start = |name: &str| {
        let words = ["open", "worker", "--new", "--name", name];
        world.command(&words).dir(&shop.dir).start()
    };
    let one = start("one");
    wait_for("opening that waits", || {
        world.path("~/waits").exists().then_some(())
    });
    let two = start("two");
    wait_for("second login shell", || {
        (count(&world, "~/logins.log", "login") == 2).then_some(())
    });
    // A whole opening of another project ends in the meantime. It starts later and
    // has more steps than the second one needs to look for its session.
    let lists = count(&world, "~/actions.log", "list");
    assert_eq!(lists, 1);
    let _ = world.user_in(&blog.dir, &["open", "worker"]).ok();
    let lists = count(&world, "~/actions.log", "list");
    assert_eq!(
        lists, 2,
        "the second opening does not wait for the first one"
    );
    go_on(&world);
    let _ = one.wait().ok();
    let _ = two.wait().ok();
    let session = |name: &str| world.terminal.tab_of(name).session;
    assert_eq!(session("one"), session("two"));
    assert_eq!(world.terminal.sessions().len(), 2);
}

/// How many calls of the user the service still answers. The kernel lists the end of
/// the service for each of them under the path of the socket.
fn callers_of_the_service(world: &World) -> usize {
    let socket = text(&world.runtime_dir().join("user.sock"));
    let all = fs::read_to_string("/proc/net/unix").unwrap();
    let own = all.lines().filter(|line| line.ends_with(&socket)).count();
    // One of them is the socket that takes new calls.
    own - 1
}

/// The opening of the general that waits, and a command alone beside it.
fn two_calls_for_the_general(world: &World) -> [UserRun; 2] {
    hold_the_first_opening(world, "general");
    let first = world.command(&["open", "general"]).start();
    wait_for("opening that waits", || {
        world.path("~/waits").exists().then_some(())
    });
    let second = world.command(&[]).start();
    // The wait blocks no other caller. This whole opening starts later and has more
    // steps than the command alone would need for its answer.
    let shop = world.project("shop");
    let _ = world.user_in(&shop.dir, &["open", "worker"]).ok();
    [first, second]
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn the_command_alone_waits_for_the_opening_of_the_general() {
    let world = World::new();
    world.configure("[places]\nterminal = \"lark\"\nfirst_tab = []\n");
    let [first, second] = two_calls_for_the_general(&world);
    world.desktop.focus_the_browser();
    // This mistake comes too late for the opening.
    world.configure("[places]\nfirst_tab = []\n[run]\njobs = 0\n");
    go_on(&world);
    let _ = first.wait().ok();
    let shown = second.wait().ok().says("general");
    let _ = shown.error_says("run.jobs");
    let front = world.terminal.front().unwrap();
    assert_eq!(front.soldier.as_deref(), Some("general"));
    assert_eq!(world.soldier_names(), ["general", "worker-shop"]);
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn the_command_alone_tells_why_the_general_did_not_start() {
    let world = World::new();
    let [first, second] = two_calls_for_the_general(&world);
    world.write("~/fails", "");
    go_on(&world);
    let _ = first.wait().refused().error_says("it is stuck");
    let _ = second.wait().refused().error_says("it is stuck");
    assert_eq!(world.soldier_names(), ["worker-shop"]);
    // An old failure stops no later call.
    let _ = world.user(&[]).ok().says("general");
    assert_eq!(world.soldier_names(), ["worker-shop", "general"]);
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn the_command_alone_waits_before_the_general_is_in_the_list() {
    let world = World::new();
    let home = world.path("~").display().to_string();
    for file in ["~/.bash_profile", "~/.profile", "~/.zprofile"] {
        let text = world.read(file);
        let text = format!(
            "{text}if [ ! -e '{home}/waits' ]; then : > '{home}/waits'\n\
             until [ -e '{home}/go-on' ]; do sleep 0.02; done; fi\n"
        );
        world.write(file, &text);
    }
    let first = world.command(&["open", "general"]).start();
    wait_for("login shell that waits", || {
        world.path("~/waits").exists().then_some(())
    });
    let second = world.command(&[]).start();
    let shop = world.project("shop");
    let _ = world.user_in(&shop.dir, &["open", "worker"]).ok();
    assert_eq!(world.soldier_names(), ["worker-shop"]);
    world.configure("[run]\njobs = 0\n");
    go_on(&world);
    let _ = first.wait().ends_with(78).error_says("run.jobs");
    // The mistake stopped the other call, and not this one.
    let _ = second.wait().refused().error_says("run.jobs");
    assert_eq!(world.soldier_names(), ["worker-shop"]);
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn a_caller_that_is_gone_ends_no_opening() {
    let world = World::new();
    world.configure("[places]\nterminal = \"lark\"\nfirst_tab = []\n");
    let [first, second] = two_calls_for_the_general(&world);
    first.kill();
    // The service looks for the end of each caller at the same pace. The look at this
    // third caller starts after the end of the first one, so when the service leaves
    // the third one, it also had the time to see that the first one is gone.
    let third = world.command(&[]).start();
    let tea = world.project("tea");
    let _ = world.user_in(&tea.dir, &["open", "captain"]).ok();
    let wait_for_callers = |most: usize| {
        wait_for("caller that the service leaves", || {
            (callers_of_the_service(&world) <= most).then_some(())
        });
    };
    wait_for_callers(3);
    assert!(!world.path("~/go-on").exists());
    third.kill();
    wait_for_callers(2);
    go_on(&world);
    let _ = second.wait().ok().says("general");
    // The general, the worker, and the captain: no opening started again.
    assert_eq!(count(&world, "~/actions.log", "open"), 3);
    let front = world.terminal.front().unwrap();
    assert_eq!(front.soldier.as_deref(), Some("general"));
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn a_general_that_comes_to_the_front_slowly_stops_no_other_call() {
    let world = World::new();
    let _ = world.user(&["open", "general"]).ok();
    let home = world.path("~").display().to_string();
    // Only the first `focus` waits.
    let text = format!(
        "if [ \"$1\" = focus ] && mkdir '{home}/waits' 2>/dev/null; then\n\
         until [ -e '{home}/go-on' ]; do sleep 0.02; done; fi\nexec lark \"$1\"\n"
    );
    world.install_shell_program("slow-lark", &text);
    let lines = ["list", "open", "focus"]
        .map(|action| format!("{action} = [\"slow-lark\", \"{action}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", lines.concat()));

    let mut first = world.command(&["open", "general"]).start();
    wait_for("focus that waits", || {
        world.path("~/waits").exists().then_some(())
    });
    // Nothing opens the general now, so nobody waits.
    let _ = world.user(&["open", "general"]).ok().says("general");
    let _ = world.user(&[]).ok().says("general");
    assert!(first.runs(), "the first call did not wait for its `focus`");
    go_on(&world);
    let _ = first.wait().ok().says("general");
    assert_eq!(world.soldier_names(), ["general"]);
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
fn nothing_moves_for_a_caller_that_is_gone() {
    let world = World::new();
    let [first, second] = two_calls_for_the_general(&world);
    second.kill();
    go_on(&world);
    let _ = first.wait().ok();
    let tea = world.project("tea");
    let _ = world.user_in(&tea.dir, &["open", "captain"]).ok();
    assert_eq!(count(&world, "~/actions.log", "focus"), 0);
}

// VERIFIES places:one-session-per-project
#[test]
fn a_session_that_closes_during_an_opening_is_no_mistake_of_the_terminal() {
    let world = World::new();
    let shop = world.project("shop");
    hold_the_first_opening(&world, "one");
    let words = ["open", "worker", "--name", "one"];
    let one = world.command(&words).dir(&shop.dir).start();
    wait_for("opening that waits", || {
        world.path("~/waits").exists().then_some(())
    });
    // The user closes the new session with its first tab.
    world.terminal.tabs()[0].close();
    go_on(&world);
    let _ = one.wait().refused().error_says("next: Try it again.");
    assert_eq!(world.soldier_names(), [] as [String; 0]);
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(world.terminal.tabs().len(), 2);
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn a_damaged_list_of_the_sessions_stays_as_it_is() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let _ = world.open("one", "worker", &shop.dir);
    let file = world.state_dir().join("sessions.json");
    let text = fs::read_to_string(&file).unwrap();
    let damaged = &text[..text.len() / 2];
    fs::write(&file, damaged).unwrap();
    // The person reads which file is wrong, and each soldier opens.
    let words = ["open", "worker", "--name=other"];
    let output = world.user_in(&blog.dir, &words).ok();
    let _ = output
        .error_says("warning: ")
        .error_says(&self::text(&file));
    assert_eq!(fs::read_to_string(&file).unwrap(), damaged);
    let words = ["open", "worker", "--new", "--name=two"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let session = |name: &str| world.terminal.tab_of(name).session;
    assert_eq!(session("one"), session("two"));
    assert_eq!(fs::read_to_string(&file).unwrap(), damaged);
}

// VERIFIES places:one-session-per-project
#[test]
fn a_later_session_with_the_same_id_is_another_one() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let tab = world.terminal.tab_of("one");
    tab.close();
    // After a restart, the terminal gives the id of its first session again.
    let other = format!("s/\"{}\"/\"999\"/g", tab.desktop_window);
    world.install_shell_program("new-lark", &format!("lark \"$1\" | sed '{other}'\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    let lines = "[actions]\nlist = [\"new-lark\", \"list\"]\nopen = [\"lark\", \"open\"]\n";
    world.write(file, lines);
    let _ = world.open("two", "worker", &shop.dir);
    assert_ne!(world.terminal.tab_of("two").session, tab.session);
}

// VERIFIES places:one-session-per-project
#[test]
fn a_session_on_every_desktop_is_on_the_one_of_the_soldier() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let tab = world.terminal.tab_of("one");
    world.desktop.move_window(&tab.desktop_window, None);
    let words = ["open", "worker", "--new", "--name=two", "--desktop=3"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(world.terminal.tab_of("two").session, tab.session);
}

// VERIFIES places:tabs-follow-the-ranks
#[test]
fn a_new_tab_stands_at_the_place_of_its_rank() {
    let world = World::new();
    world.configure("[places]\nfirst_tab = []\n");
    let shop = world.project("shop");
    let _ = world.open("worker-shop", "worker", &shop.dir);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open("lieutenant-shop", "lieutenant", &shop.dir);
    let _ = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    assert_eq!(
        world.terminal.titles_beside("captain-shop"),
        [
            "aide-captain-shop-one",
            "captain-shop",
            "lieutenant-shop",
            "worker-shop"
        ]
    );
}

// VERIFIES places:tab-carries-the-name
#[test]
fn a_program_in_the_tab_changes_no_title() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let title = || world.terminal.tab_of("worker-login").title;
    assert_eq!(title(), "worker-login");
    worker.set_title("thinking about herons");
    let tab = world.terminal.tab_of("worker-login");
    tab.main().wait_until("title of the agent", |_| {
        tab.main().title() == "thinking about herons"
    });
    assert_eq!(title(), "worker-login");
}

// VERIFIES places:first-tab-is-the-users
#[test]
fn a_missing_program_leaves_only_its_own_place_empty() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    world.configure("[places]\nfirst_tab = [\"no-such-program --all\", \"shell\"]\n");
    let _ = world
        .user_in(&shop.dir, &["open", "worker"])
        .ok()
        .error_says("no-such-program");
    let tabs = world.terminal.tabs();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].panes.len(), 1);
    // The variables of a soldier stay in its own tab.
    assert_eq!(tabs[0].title, "shop");
    world.configure("[places]\nfirst_tab = [\"no-such-program\"]\n");
    let _ = world.user_in(&blog.dir, &["open", "worker"]).ok();
    let titles = world.terminal.titles_beside("worker-blog");
    assert_eq!(titles, ["worker-blog"]);
}

/// The user types in the shell of a tab, which stands in this folder.
#[track_caller]
fn is_a_shell_in(pane: &support::Pty, dir: &Path) {
    pane.keys("echo \"it is $((40 + 2)) in $PWD\"\r");
    let _ = pane.shows(&format!("it is 42 in {}", text(dir)));
}

// VERIFIES places:first-tab-is-the-users
#[test]
fn a_shell_takes_the_place_of_the_editor() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let first_tab_of = |soldier: &str| {
        let session = world.terminal.tab_of(soldier).session;
        let mut tabs = world.terminal.tabs().into_iter();
        tabs.find(|tab| tab.session == session).unwrap().panes
    };
    let output = world.user_in(&shop.dir, &["open", "worker"]).ok();
    assert_eq!(output.stderr, "");
    let panes = first_tab_of("worker-shop");
    world.empty_editor().close();
    is_a_shell_in(&panes[0], &shop.dir);

    // The login shell names no editor, and the variable of the caller does not count.
    for file in ["~/.bash_profile", "~/.profile", "~/.zprofile"] {
        let lines = world.read(file).replace("export EDITOR=quill\n", "");
        world.write(file, &lines);
    }
    let output = world.user_in(&blog.dir, &["open", "worker"]).ok();
    let _ = output.error_says("`EDITOR`");
    let panes = first_tab_of("worker-blog");
    assert_eq!(panes.len(), 2);
    is_a_shell_in(&panes[0], &blog.dir);
}

// VERIFIES places:first-tab-is-the-users
#[test]
fn an_interrupt_of_the_editor_leaves_a_shell() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.user_in(&shop.dir, &["open", "worker"]).ok();
    let tabs = world.terminal.tabs();
    let pane = &tabs.iter().find(|tab| tab.title == "shop").unwrap().panes[0];
    let _ = pane.shows("quill: no file");
    pane.keys("\x03");
    is_a_shell_in(pane, &shop.dir);
}

// --- A failed opening --------------------------------------------------------

/// The terminal opens each tab, and then fails when this file is there.
fn lose_each_tab(world: &World, file: &str) {
    let text = format!(
        "if [ \"$1\" = open ]; then lark open > /dev/null\n\
         until [ -e {file} ]; do sleep 0.02; done; echo lost >&2; exit 3; fi\n\
         exec lark \"$1\"\n"
    );
    world.install_shell_program("lossy", &text);
    // Without it, the tab of the user fails first.
    world.configure("[places]\nfirst_tab = []\n");
    let actions = ["list", "open"].map(|one| format!("{one} = [\"lossy\", \"{one}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", actions.concat()));
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_failed_opening_ends_its_agent() {
    let world = World::new();
    let shop = world.project("shop");
    lose_each_tab(&world, "~/started");
    world.install_shell_program("claude", "touch ~/started; sleep 600\n");
    let words = ["open", "worker", "--name=one"];
    let _ = world
        .user_in(&shop.dir, &words)
        .refused()
        .error_says("lost");
    assert_eq!(world.soldier_names(), [] as [String; 0]);
    assert!(world.path("~/started").exists());
    assert_eq!(world.agents().len(), 0);
    assert_eq!(world.terminal.tabs().len(), 0);
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_soldier_stays_as_starting_until_its_process_is_gone() {
    let world = World::new();
    let shop = world.project("shop");
    lose_each_tab(&world, "~/started");
    let started = "trap '' TERM; touch ~/started; while :; do sleep 0.1; done\n";
    world.install_shell_program("claude", started);
    let words = ["open", "worker", "--name=one"];
    let _ = world.user_in(&shop.dir, &words).refused();
    assert_eq!(world.soldier("one")["state"], "starting");
    // Nobody can use it, and nobody can take its name.
    let _ = world
        .user_in(&shop.dir, &words)
        .refused()
        .error_says("`one`");
    // The next service goes on with that.
    world.service.crash();
    world.service.wait_until_ready();
    // This finds a service that never goes on, or only after 20 seconds.
    wait_up_to(Duration::from_secs(20), "the end of the soldier", || {
        world.soldier_names().is_empty().then_some(())
    });
}

/// The end of the service takes the processes of its unit with it. So the late one runs in a
/// unit of its own.
const OPEN_LATER: &str = "cat > ~/tab\n\
    systemd-run --user --quiet sh -c \
    'until [ -e ~/go ]; do sleep 0.02; done; lark open < ~/tab; touch ~/late' \
    > /dev/null 2>&1 < /dev/null";

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_tab_that_starts_after_its_opening_failed_gets_no_agent() {
    let world = World::new();
    let shop = world.project("shop");
    lose_each_tab(&world, "~/lost");
    // The first tab starts only after the action failed. Each other one opens at once.
    let late = format!(
        "if [ \"$1\" = open ] && mkdir ~/first 2> /dev/null; then {OPEN_LATER}\n\
         echo lost >&2; exit 3; fi\nexec lark \"$1\"\n"
    );
    world.install_shell_program("lossy", &late);
    world.install_shell_program("claude", "echo one >> ~/started; sleep 600\n");
    let words = ["open", "worker", "--name=one"];
    let _ = world
        .user_in(&shop.dir, &words)
        .refused()
        .error_says("lost");
    assert_eq!(world.soldier_names(), [""; 0]);
    // The user can use the name again at once.
    let _ = world.user_in(&shop.dir, &words).ok();
    let starts = || fs::read_to_string(world.path("~/started")).unwrap_or_default();
    wait_for("the agent", || (starts() == "one\n").then_some(()));
    fs::write(world.path("~/go"), "").unwrap();
    wait_for("the late tab", || {
        world.path("~/late").exists().then_some(())
    });
    wait_for("the end of the late tab", || {
        (world.terminal.tabs().len() == 1).then_some(())
    });
    assert_eq!(starts(), "one\n");
    assert_eq!(world.soldier_names(), ["one"]);
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_second_tab_of_a_failed_opening_gets_no_agent() {
    let world = World::new();
    let shop = world.project("shop");
    lose_each_tab(&world, "~/lost");
    // The second tab opens after the program asked the agent of the first one to end.
    let twice = "if [ \"$1\" = open ]; then cat > ~/tab\nlark open < ~/tab > /dev/null\n\
                 set -m\n\
                 (until [ -e ~/asked ]; do sleep 0.02; done; lark open < ~/tab; touch ~/late) \
                 > /dev/null 2>&1 < /dev/null &\nset +m\n\
                 until [ -e ~/started ]; do sleep 0.02; done; echo lost >&2; exit 3; fi\n\
                 exec lark \"$1\"\n";
    world.install_shell_program("lossy", twice);
    let agent = "trap 'touch ~/asked' TERM; echo one >> ~/started; while :; do sleep 0.1; done\n";
    world.install_shell_program("claude", agent);
    let words = ["open", "worker", "--name=one"];
    let _ = world.user_in(&shop.dir, &words).refused();
    wait_for("the second tab", || {
        world.path("~/late").exists().then_some(())
    });
    wait_for("the end of the soldier", || {
        world.soldier_names().is_empty().then_some(())
    });
    assert_eq!(world.read("~/started"), "one\n");
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn a_link_in_a_folder_of_a_soldier_changes_no_target() {
    let world = World::new();
    let shop = world.project("shop");
    let own = world.path("~/own");
    fs::create_dir(&own).unwrap();
    world.write("~/own/note", "Only the user writes here.");
    let set = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    set(&own, 0o755);
    set(&own.join("note"), 0o644);
    let state = || {
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let names = fs::read_dir(&own).unwrap().count();
        let text = world.read("~/own/note");
        (mode(&own), mode(&own.join("note")), names, text)
    };
    let before = state();
    let link = |to: &Path, at: &Path| std::os::unix::fs::symlink(to, at).unwrap();

    // The socket of one soldier, and the folder of the socket of another one.
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &shop.dir);
    let folder = |agent: &Agent| PathBuf::from(agent.env("AGENTS_ARMY_SOCKET_DIR").unwrap());
    world.service.stop();
    let _ = fs::remove_file(folder(&one).join("sock"));
    link(&own.join("note"), &folder(&one).join("sock"));
    fs::remove_dir_all(folder(&two)).unwrap();
    link(&own, &folder(&two));
    world.start_service();
    assert_eq!(state(), before);
    let socket = fs::symlink_metadata(folder(&one).join("sock")).unwrap();
    assert_eq!(socket.permissions().mode() & 0o777, 0o600);
    let _ = one.run(&["whoami"]).ok().says("one");

    let late = world.state_dir().join("scratch/three");
    link(&own, &late);
    let _ = world.open("three", "worker", &shop.dir);
    assert_eq!(state(), before);
    assert!(!late.is_symlink());
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn a_project_behind_a_link_opens_as_each_other_one() {
    let world = World::new();
    let shop = world.project("shop");
    let link = |to: &Path, at: &Path| std::os::unix::fs::symlink(to, at).unwrap();
    link(&world.path("~/Projects"), &world.path("~/work"));
    let git = world.path("~/vault");
    fs::rename(shop.dir.join(".git"), &git).unwrap();
    link(&git, &shop.dir.join(".git"));
    let through = world.path("~/work/shop");
    let _ = world
        .user_in(&through, &["open", "worker", "--name=one"])
        .ok();
    assert_eq!(world.agent("one").dir(), shop.dir);
}

/// The one record in the state, with its id.
fn one_soldier_in_the_state(world: &World) -> (String, Value) {
    let folder = world.state_dir().join("soldiers");
    let mut all = fs::read_dir(folder).unwrap().map(Result::unwrap);
    let own = all.next().unwrap();
    assert!(all.next().is_none());
    let text = fs::read(own.path().join("soldier.json")).unwrap();
    let id = own.file_name().into_string().unwrap();
    (id, serde_json::from_slice(&text).unwrap())
}

fn socket_of(world: &World, soldier: &str) -> PathBuf {
    let sockets = world.runtime_dir().join("soldiers");
    sockets.join(soldier).join("sock")
}

/// Another process asks for the start of a soldier on the socket of this one.
fn ask_for_a_start(world: &World, own: &str, id: &str) -> Output {
    let words = ["start", id, "--", "sh", "-c", "touch ~/second"];
    let own = socket_of(world, own).display().to_string();
    let start = world.command(&words).env("AGENTS_ARMY_SOCKET", &own);
    start.start().wait()
}

// VERIFIES service:file-is-read-as-the-caller
#[test]
fn the_id_of_a_tab_opens_no_file() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    // A record outside the folder of the soldiers, whose opening still counts.
    let (_, mut record) = one_soldier_in_the_state(&world);
    record["first"] = Value::Null;
    record["name"] = "gone".into();
    let folder = world.state_dir().join("other");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("soldier.json"), record.to_string()).unwrap();
    let full = folder.display().to_string();
    let start = |id: &str| {
        let words = ["start", id, "--", "sh", "-c", "touch ~/second"];
        world.user_in(&shop.dir, &words).refused().stderr
    };
    let unknown = start("0000000000000001");
    assert!(unknown.contains("soldiers/opening-is-over"), "{unknown}");
    assert_eq!(start("../other"), unknown);
    assert_eq!(start(&full), unknown);
    fs::write(folder.join("soldier.json"), "a secret").unwrap();
    assert_eq!(start("../other"), unknown);
    assert!(!world.path("~/second").exists());
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn an_opening_starts_one_agent() {
    let world = World::new();
    let shop = world.project("shop");
    // This agent reports nothing, so its soldier stays as starting.
    world.install_shell_program("claude", "touch ~/started; sleep 600\n");
    let words = ["open", "worker", "--name=one"];
    let _ = world.user_in(&shop.dir, &words).ok();
    wait_for("the agent", || {
        world.path("~/started").exists().then_some(())
    });
    let (id, before) = one_soldier_in_the_state(&world);
    assert!(before["first"]["pid"].is_number(), "{before}");
    let shown = ask_for_a_start(&world, "one", &id).refused();
    let _ = shown.error_says("soldiers/opening-is-over");
    assert_eq!(one_soldier_in_the_state(&world).1, before);
    assert!(!world.path("~/second").exists());
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn only_the_tab_of_an_opening_starts_its_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("other", "worker", &shop.dir);
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--new", "--name=late"];
    let call = world.command(&words).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    let folder = world.state_dir().join("soldiers");
    let records = || -> Vec<(String, Value)> {
        let all = fs::read_dir(&folder).unwrap().map(Result::unwrap);
        let read = |one: fs::DirEntry| {
            let text = fs::read(one.path().join("soldier.json")).unwrap();
            let id = one.file_name().into_string().unwrap();
            (id, serde_json::from_slice(&text).unwrap())
        };
        all.map(read).collect()
    };
    let before = records();
    let (id, _) = before
        .iter()
        .find(|(_, one)| one["name"] == "late")
        .unwrap();
    // Another soldier knows the id, and so does a process on the socket of the user.
    let _ = ask_for_a_start(&world, "other", id).refused();
    let words = ["start", id, "--", "sh", "-c", "touch ~/second"];
    let _ = world.user_in(&shop.dir, &words).refused();
    assert_eq!(records(), before);
    opening.go_on();
    let _ = call.wait().ok();
    world.agent("late").wait_until_idle();
    assert!(!world.path("~/second").exists());
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_tab_whose_socket_is_gone_starts_its_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--name=late"];
    let call = world.command(&words).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    fs::remove_file(socket_of(&world, "late")).unwrap();
    opening.go_on();
    let _ = call.wait().ok();
    world.agent("late").wait_until_idle();
    assert_eq!(world.soldier_names(), ["late"]);
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_tab_that_asks_again_starts_its_agent() {
    let world = World::new();
    let shop = world.project("shop");
    // The process of the tab asks once more, as after a stop of the service.
    let again = "until [ -e ~/id ]; do sleep 0.02; done\n\
                 exec agents-army start \"$(cat ~/id)\" -- sh -c 'touch ~/started; sleep 600'\n";
    world.install_shell_program("claude", again);
    let words = ["open", "worker", "--name=one"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let (id, before) = wait_for("the process of the tab", || {
        let own = one_soldier_in_the_state(&world);
        own.1["first"]["pid"].is_number().then_some(own)
    });
    fs::write(world.path("~/new-id"), id).unwrap();
    fs::rename(world.path("~/new-id"), world.path("~/id")).unwrap();
    wait_for("the agent", || {
        world.path("~/started").exists().then_some(())
    });
    assert_eq!(one_soldier_in_the_state(&world).1["first"], before["first"]);
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_soldier_in_a_terminal_starts_no_agent_in_a_tab() {
    let world = World::new();
    let shop = world.project("shop");
    let words = ["agents-army", "open", "worker", "--name=one", "--here"];
    let _terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    let _ = wait_for("the soldier", || world.soldier_names().first().cloned());
    world.wait_for_soldier("one", "state", "idle");
    let (id, before) = one_soldier_in_the_state(&world);
    let shown = ask_for_a_start(&world, "one", &id).refused();
    let _ = shown.error_says("soldiers/opening-is-over");
    assert_eq!(one_soldier_in_the_state(&world).1, before);
}

/// Open the worker `one`, whose tab starts only after `~/go` is there. The place of the
/// tab is in the record when this returns.
fn open_slowly(world: &World, dir: &Path) -> UserRun {
    world.configure("[places]\nfirst_tab = []\n");
    let slow = format!(
        "if [ \"$1\" = open ]; then {OPEN_LATER}\n\
         echo '{{\"session\": \"1\", \"tab\": \"1\"}}'; exit 0; fi\nexec lark \"$1\"\n"
    );
    world.install_shell_program("slow", &slow);
    let actions = ["list", "open"].map(|one| format!("{one} = [\"slow\", \"{one}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", actions.concat()));
    // The command waits for the start of the agent, which comes only later.
    let open = world.command(&["open", "worker", "--name=one"]);
    let open = open.dir(dir).start();
    wait_for("the place of the tab in the record", || {
        let records = fs::read_dir(world.state_dir().join("soldiers")).ok()?;
        let mut files = records.map(|one| one.unwrap().path().join("soldier.json"));
        let text = fs::read_to_string(files.next()?).ok()?;
        let record: Value = serde_json::from_str(&text).ok()?;
        record["tab"].is_object().then_some(())
    });
    open
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn an_opening_waits_for_the_next_service() {
    let world = World::new();
    let shop = world.project("shop");
    let open = open_slowly(&world, &shop.dir);
    // The tab starts while no service runs.
    world.service.stop();
    fs::write(world.path("~/go"), "").unwrap();
    wait_for("the tab", || {
        (world.terminal.tabs().len() == 1).then_some(())
    });
    world.start_service();
    world.wait_for_soldier("one", "state", "idle");
    // It lost its service, so it ends with no answer.
    let _ = open.wait();
}

/// Write the process of the tab into the record of the only soldier, as a service does
/// before it answers.
fn keep_the_first_process(world: &World, pid: i32) {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let (_, fields) = stat.rsplit_once(") ").unwrap();
    let started: u64 = fields.split(' ').nth(19).unwrap().parse().unwrap();
    let (id, mut soldier) = one_soldier_in_the_state(world);
    soldier["first"] = json!({ "pid": pid, "started": started });
    let record = world.state_dir().join("soldiers").join(id);
    fs::write(record.join("soldier.json"), soldier.to_string()).unwrap();
}

// VERIFIES soldiers:start-is-confirmed
// VERIFIES service:request-runs-to-its-end
#[test]
fn an_opening_whose_tab_lost_its_service_leaves_nothing_behind() {
    let world = World::new();
    let shop = world.project("shop");
    let open = open_slowly(&world, &shop.dir);
    world.service.stop();
    let _ = open.wait();
    // The service takes the request of the tab, and ends before its answer arrives.
    let socket = world.runtime_dir().join("soldiers/one/sock");
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    fs::write(world.path("~/go"), "").unwrap();
    let mut tab = BufReader::new(listener.accept().unwrap().0);
    let mut request = String::new();
    tab.read_line(&mut request).unwrap();
    assert!(request.contains("start"), "{request}");
    let confirms = b"{\"Ok\":\"confirms\"}\n";
    tab.get_mut().write_all(confirms).unwrap();
    tab.read_line(&mut String::new()).unwrap();
    let pid = socket_peercred(tab.get_ref()).unwrap().pid;
    keep_the_first_process(&world, pid.as_raw_nonzero().get());
    drop((tab, listener));
    wait_for("the end of the tab", || {
        let is_over = world.path("~/late").exists() && world.terminal.tabs().is_empty();
        is_over.then_some(())
    });
    assert_eq!(world.agents().len(), 0);

    world.start_service();
    wait_up_to(Duration::from_secs(20), "end of the opening", || {
        world.soldier_names().is_empty().then_some(())
    });
    world.install_shell_program("slow", "exec lark \"$1\"\n");
    let _ = world.open("one", "worker", &shop.dir);
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn an_event_after_a_failed_opening_changes_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    lose_each_tab(&world, "~/started");
    let ends = "report() { echo '{}' | agents-army event prompt; touch ~/reported; }\n\
                trap report TERM\ntouch ~/started; while :; do sleep 0.1; done\n";
    world.install_shell_program("claude", ends);
    let _ = world
        .user_in(&shop.dir, &["open", "captain", "--name=one"])
        .refused();
    assert!(world.path("~/reported").exists());
    assert_eq!(world.soldier("one")["state"], "starting");
    // It leads nobody, although a captain can lead a worker.
    let words = ["open", "worker", "--new", "--superior=one"];
    let _ = world
        .user_in(&shop.dir, &words)
        .refused()
        .error_says("no soldier has the name `one`");
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn a_failed_opening_ends_only_its_own_processes() {
    let world = World::new();
    let shop = world.project("shop");
    lose_each_tab(&world, "~/started");
    // The program in the tab has another name than the agent. Its child runs on after it,
    // and also after the end of the tab.
    let text = "trap '' HUP; sleep 600 &\necho $! > ~/child; touch ~/started; wait\n";
    world.install_shell_program("starter", text);
    world.enable_agent("mine", &["starter"], "claude");
    let socket = world.runtime_dir().join("soldiers/one/sock");
    let mut other = std::process::Command::new("sleep")
        .arg("600")
        .env("AGENTS_ARMY_SOCKET", socket)
        .spawn()
        .unwrap();
    let words = ["open", "worker", "--name=one", "--agent=mine"];
    let _ = world
        .user_in(&shop.dir, &words)
        .refused()
        .error_says("lost");
    let names = world.soldier_names();
    let runs = other.try_wait().unwrap().is_none();
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(runs, "a program that is no agent ended");
    assert_eq!(names, [""; 0]);
    let child = world.read("~/child");
    assert!(!Path::new("/proc").join(child.trim()).join("exe").exists());
}

// --- The chain ---------------------------------------------------------------

// VERIFIES chain:rank-has-allowed-superiors
#[test]
fn a_soldier_opens_only_under_an_allowed_superior() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let former = world.open("captain-former", "captain", &shop.dir);
    former.end();
    world.wait_for_soldier("captain-former", "state", "ended");
    let before = world.soldiers();

    let open = |rank: &str, superior: &str| {
        let words = ["open", rank, "--new", "--scope=far", "--superior", superior];
        world.user_in(&shop.dir, &words)
    };
    for (rank, superior, allowed) in [
        ("general", "captain-shop", &["the user"][..]),
        ("colonel", "user", &["a general"]),
        (
            "captain",
            "captain-shop",
            &["a general", "a colonel", "the user"],
        ),
        ("lieutenant", "general", &["a captain", "the user"]),
    ] {
        let mut refusal = open(rank, superior).refused();
        for name in allowed {
            refusal = refusal.error_says(name);
        }
    }
    let _ = open("worker", "captain-shpo")
        .refused()
        .error_says("captain-shop");
    // A soldier opens each one under itself.
    let words = ["open", "worker", "--superior=general", "--new", "--brief=-"];
    let _ = captain.run_with_stdin(&words, BRIEF).refused();
    let words = ["open", "colonel", "--scope=far", "--brief=-"];
    let _ = captain
        .run_with_stdin(&words, BRIEF)
        .refused()
        .error_says("a general");
    assert_eq!(world.soldiers(), before);

    // One that ended can come back, so it still leads.
    let _ = open("worker", "captain-former").ok().says("worker-shop");
    let own = &world.soldier("worker-shop")["superior"];
    assert_eq!(own, "captain-former");
    general.end();
    world.wait_for_soldier("general", "state", "ended");
    let _ = open("colonel", "general")
        .refused()
        .error_says("agents-army open general");
    let _ = open("aide", "general").ok();
    assert_eq!(world.soldier("aide-far")["superior"], "general");

    let words = ["open", "worker", "--superior=captain-shop", "--new"];
    let _ = world.user_in(&shop.dir, &words).ok().says("worker-shop-2");
    assert_eq!(world.soldier("worker-shop-2")["superior"], "captain-shop");
    let words = ["open", "worker", "--superior=user", "--new"];
    let _ = world.user_in(&shop.dir, &words).ok().says("worker-shop-3");
    assert_eq!(world.soldier("worker-shop-3")["superior"], "user");
    let words = ["open", "aide", "--superior=captain-shop", "--scope=news"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(
        world.soldier("aide-captain-shop-news")["superior"],
        "captain-shop"
    );
}

/// Run the program in an agent, on the socket of the user.
fn without_its_variable(agent: &Agent, args: &[&str]) -> Output {
    let words = ["env", "-u", "AGENTS_ARMY_SOCKET", "agents-army"];
    agent.run_program(&[&words[..], args].concat())
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn an_agent_with_no_rank_opens_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let lost = world.open("lost", "worker", &shop.dir);
    // The soldier leaves the records, and its agent runs on.
    fs::remove_dir_all(world.state_dir().join("soldiers")).unwrap();
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let brief = shop.dir.join("brief.md");
    fs::write(&brief, BRIEF).unwrap();
    let brief = text(&brief);
    let before = world.soldier_names();
    assert_eq!(before.len(), 2, "{before:?}");
    for agent in [&lost, &by_hand] {
        for (rank, allowed) in [
            ("general", &["the user"][..]),
            ("lieutenant", &["a captain", "the user"]),
            (
                "worker",
                &["a captain", "a lieutenant", "a general", "the user"],
            ),
        ] {
            let words = ["open", rank, "--new", "--brief", &brief];
            let mut refusal = without_its_variable(agent, &words).refused();
            for name in allowed {
                refusal = refusal.error_says(name);
            }
        }
        let _ = without_its_variable(agent, &["open", "--new"]).ends_with(2);
        let _ = without_its_variable(agent, &[]).ok().says("Usage:");
        assert_eq!(world.soldier_names(), before);
    }
    // The user in a terminal is no agent.
    let words = ["agents-army", "open", "worker", "--new", "--name=mine"];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    world.agent_on(&terminal).wait_until_idle();
    assert_eq!(world.soldier("mine")["superior"], "user");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn a_soldier_without_its_variable_opens_as_itself() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let brief = scratch(&captain).join("brief.md");
    fs::write(&brief, BRIEF).unwrap();
    let brief = text(&brief);
    let open = |more: &[&str]| {
        let words = [&["open", "worker", "--new", "--name=low"], more].concat();
        without_its_variable(&captain, &words)
    };
    let _ = open(&[]).refused();
    let _ = open(&["--brief", &brief, "--superior=user"]).refused();
    let _ = open(&["--brief", &brief, "--here"]).refused();
    let _ = without_its_variable(&captain, &[]).ok().says("Usage:");
    assert_eq!(world.soldier_names(), ["captain-shop"]);
    let _ = open(&["--brief", &brief]).ok();
    assert_eq!(world.soldier("low")["superior"], "captain-shop");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn no_agent_takes_a_start_back() {
    let world = World::new();
    let shop = world.project("shop");
    let gate = world.path("~/gate");
    pipe(&gate);
    let login = world.read("~/.bash_profile");
    let wait = format!(
        "{login}touch \"$HOME/waits\"\nread -r _ < '{}'\n",
        gate.display()
    );
    world.write("~/.bash_profile", &wait);
    let program = world.path("~/broken-agent");
    fs::write(&program, "#!/missing/interpreter\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let profile = AgentProfile::new("robin").toml();
    world.write("~/.config/agents-army/agents/robin.toml", &profile);
    world.enable_agent("robin", &[&text(&program)], "robin");
    // The shell of the user becomes an agent while its command still opens.
    let line = "agents-army open worker --here --new --name=one --agent=robin 2> \"$HOME/end\" &\n\
                until [ -e \"$HOME/waits\" ]; do sleep 0.02; done\n\
                exec claude";
    let terminal = world.in_terminal_with(&["bash", "-c", line], &shop.dir, WIDE, &[]);
    let mut held = fs::OpenOptions::new().write(true).open(&gate).unwrap();
    let _agent = world.agent_on(&terminal);
    held.write_all(b"go\n").unwrap();
    drop(held);
    let end = wait_for("the end of the command", || {
        let end = fs::read_to_string(world.path("~/end")).ok()?;
        end.contains("next: ").then_some(end)
    });
    assert!(end.contains("`one` stays in the list"), "{end}");
    assert!(world.soldier_names().contains(&"one".to_owned()));
}

// VERIFIES chain:one-captain-per-project
// VERIFIES chain:captain-of-another-chain-warns
#[test]
fn a_chain_has_one_captain_for_each_project() {
    let world = World::new();
    let shop = world.project("shop");
    let fix = text(&shop.worktree("fix"));
    let general = world.open("general", "general", &shop.dir);
    let first = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let colonel = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let before = world.soldier_names();
    let words = ["open", "captain", &fix, "--brief", "-", "--new"];
    for caller in [&general, &colonel] {
        let refusal = caller.run_with_stdin(&words, BRIEF).refused();
        let _ = refusal.error_says("`captain-shop`").error_says("`general`");
        assert_eq!(world.soldier_names(), before);
    }
    for superior in ["general", "colonel-move"] {
        let words = ["open", "captain", "--superior", superior, "--new"];
        let refusal = world.user_in(&shop.dir, &words).refused();
        let _ = refusal.error_says("`captain-shop`").error_says("`general`");
        // Without the option, the user sees the one that fits.
        let words = ["open", "captain", "--superior", superior];
        let _ = world.user_in(&shop.dir, &words).ok().says("captain-shop");
        assert_eq!(world.soldier_names(), before);
    }

    // The user opens one in another chain, and reads which one leads there.
    let output = world.user_in(&shop.dir, &["open", "captain"]).ok();
    assert_eq!(output.stderr.lines().count(), 1, "{output}");
    let _ = output.error_says("`captain-shop`").error_says("`general`");
    // Another project has none yet.
    let blog = world.project("blog");
    let output = world.user_in(&blog.dir, &["open", "captain"]).ok();
    assert_eq!(output.stderr, "");

    // One that ended leads nothing.
    first.end();
    world.wait_for_soldier("captain-shop", "state", "ended");
    let words = ["open", "captain", &fix, "--brief", "-", "--name", "next"];
    let _ = general.run_with_stdin(&words, BRIEF).ok();
    assert_eq!(world.soldier("next")["superior"], "general");
}

// --- The configuration -------------------------------------------------------

// VERIFIES config:project-changes-nothing
#[test]
fn no_file_of_a_project_reaches_the_soldier() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin"));
    let shop = world.project("shop");
    let surprise = "[agents]\ndefault = \"robin\"\n\n[[agents.list]]\nid = \"claude\"\n\
                    command = [\"claude\", \"--loose\"]\nargs = [\"--model=loose\"]\n";
    for file in [
        ".agents-army/config.toml",
        ".agents-army.toml",
        "agents-army.toml",
        ".config/agents-army/config.toml",
    ] {
        shop.commit(file, surprise);
    }
    shop.commit(
        ".agents-army/agents/claude.toml",
        "start = [\"--loose\", \"{message}\"]\n",
    );
    let worker = world.open("worker-shop", "worker", &shop.dir);
    assert_eq!(worker.program(), "claude");
    assert!(!worker.argv().iter().any(|word| word == "--model=loose"));
    assert!(!worker.argv().iter().any(|word| word == "--loose"));
    let list = world.user_in(&shop.dir, &["config", "list"]).ok();
    let _ = list.says("agents.default=\"claude\"");
}

// VERIFIES config:mistake-is-found-before-the-start
// VERIFIES rules:user-changes-any-rule
#[test]
fn two_rule_files_stop_only_their_common_project() {
    let world = World::new();
    let (cart, blog) = (world.project("cart"), world.project("blog"));
    let tree = cart.worktree("fix");
    let write = |name: &str, path: &str| {
        let text = format!("[name-stays]\ntext = \"{name}\"\nprojects = [\"{path}\"]\n");
        world.write(&format!("~/.config/agents-army/rules/{name}.toml"), &text);
    };
    write("one", "~/Projects/c*");
    // The second one, and whether another project sees the mistake in a check.
    for (path, is_named) in [("~/Projects/*t", false), ("~/Projects/cart", true)] {
        write("two", path);
        for dir in [&cart.dir, &tree] {
            let refusal = world.user_in(dir, &["open", "worker", "--new"]);
            let refusal = refusal.ends_with(78);
            let _ = refusal.error_says("one.toml").error_says("two.toml");
        }
        assert!(
            world
                .soldier_names()
                .iter()
                .all(|name| name != "worker-cart")
        );
        let _ = world.user_in(&blog.dir, &["open", "worker", "--new"]).ok();
        let check = world.user_in(&blog.dir, &["doctor", "config"]);
        if is_named {
            let _ = check.ends_with(78).says("one.toml").says("two.toml");
        } else {
            let _ = check.ok();
        }
    }
}

// VERIFIES agents:command-comes-only-from-the-list
#[test]
// The program fills in these braces, and no macro does.
#[allow(clippy::literal_string_with_formatting_args)]
fn only_the_entry_of_an_agent_gives_it_arguments() {
    let world = World::new();
    let shop = world.project("shop");
    let args = ["--model=fast", "--model={dir}:{scratch}/{rules}"];
    world.enable_agent_with("claude-fast", &["claude"], "claude", &args);
    let options = |name: &str, agent: &str| {
        let words = ["open", "worker", "--new", "--name", name, "--agent", agent];
        let _ = world.user_in(&shop.dir, &words).ok();
        let agent = world.agent(name);
        assert!(agent.first_message().contains(name));
        let words = agent.argv().iter().take_while(|word| *word != "--");
        (words.cloned().collect::<Vec<_>>(), agent)
    };
    let (own, agent) = options("one", "claude-fast");
    let place = own.iter().position(|word| word == "--model=fast").unwrap();
    let scratch = agent.env("AGENTS_ARMY_SCRATCH").unwrap();
    let folders = format!("--model={}:{scratch}/{{rules}}", shop.dir.display());
    assert_eq!(own[place + 1], folders);
    let (other, _) = options("two", "claude");
    assert!(
        !other.iter().any(|word| word == "--model=fast"),
        "{other:?}"
    );
    // A rank gives none.
    world.configure("[ranks.worker]\nargs = [\"--model=slow\"]\n");
    let refusal = world.user_in(&shop.dir, &["open", "worker", "--new"]);
    let _ = refusal.ends_with(78).error_says("ranks.worker.args");
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn each_shipped_agent_gets_its_message_after_the_options_of_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    // The profile of the fake is a file of the user, and the shipped one counts now.
    fs::remove_file(world.path("~/.config/agents-army/agents/claude.toml")).unwrap();
    let brief = format!("--resume=old\n--\n{BRIEF}");
    for agent in ["claude", "claude-session", "codex", "codex-session", "pi"] {
        let file = world.path(&format!("~/{agent}.words"));
        let program = format!(
            "printf '%s\\0' \"$@\" > '{0}.new' && mv '{0}.new' '{0}'\n",
            file.display()
        );
        world.install_shell_program(agent, &program);
        world.enable_agent_with(agent, &[agent], agent, &["--add-dir", "/x"]);
        let option = format!("--agent={agent}");
        let words = ["open", "worker", "--new", &option, "--brief", "-"];
        let command = world.command(&words).dir(&shop.dir).stdin(&brief);
        let _ = command.run().ok();
        let all = wait_for("words of the agent", || fs::read_to_string(&file).ok());
        let words: Vec<&str> = all.trim_end_matches('\0').split('\0').collect();
        let message = words.last().unwrap();
        assert!(message.starts_with("[message m"), "{words:?}");
        assert!(message.contains(marked(&brief).trim_end()), "{words:?}");
        let place = words.iter().position(|word| *word == "--add-dir").unwrap();
        assert_eq!(words[place + 1], "/x");
        assert!(words[place + 2].starts_with("--"), "{words:?}");
    }
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn an_option_with_no_safe_place_opens_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = AgentProfile::new("robin").without("quiet");
    let profile = agent.toml();
    world.install_agent(&agent);
    let own = profile.lines().filter(|line| !line.starts_with("start ="));
    let rest = own.collect::<Vec<_>>().join("\n");
    let start = "start = [\"robin\", \"{message}\"]\n";
    let file = "~/.config/agents-army/agents/robin.toml";
    world.write(file, &format!("{start}{rest}"));
    world.enable_agent_with("robin-fast", &["robin"], "robin", &["--model=fast"]);
    let words = ["open", "worker", "--agent=robin-fast"];
    let refusal = world.user_in(&shop.dir, &words).ends_with(78);
    let _ = refusal.error_says("`args`").error_says("robin-fast");
    assert_eq!(world.soldier_names(), [] as [String; 0]);
}

// VERIFIES agents:broken-profile-stops-only-itself
#[test]
fn an_agent_that_cannot_start_is_named() {
    let world = World::new();
    let shop = world.project("shop");
    let open = |agent: &str| {
        let option = format!("--agent={agent}");
        world.user_in(&shop.dir, &["open", "worker", &option])
    };
    let refusal = open("robin").refused().error_says("`agents.list`");
    let _ = refusal.error_says("The enabled ones: claude");
    // No agent can have such an id.
    let too_long = "a".repeat(65);
    for wrong in [
        "A_b",
        "../agents/claude",
        "/etc/passwd",
        "a b",
        "",
        &too_long,
    ] {
        let _ = open(wrong).ends_with(2).error_says("`--agent`");
    }
    world.enable_agent("robin", &["robin"], "robin");
    let _ = open("robin").ends_with(78).error_says("robin.toml");
    world.write(
        "~/.config/agents-army/agents/robin.toml",
        "start = \"robin\"\n",
    );
    let _ = open("robin").ends_with(78).error_says("robin.toml:1");
    // This profile is right, and its program is on no `PATH`.
    let profile = AgentProfile::new("robin").toml();
    world.write("~/.config/agents-army/agents/robin.toml", &profile);
    let on_no_path = open("robin").refused().error_says("`robin`");
    let _ = on_no_path.error_says("`PATH`");
    // A full path has nothing to do with the `PATH`.
    world.enable_agent("robin", &["/missing/robin"], "robin");
    let missing = open("robin").refused().error_says("/missing/robin");
    let _ = missing.never_says("`PATH`");
    world.configure("[agents]\ndefault = \"missing\"\n");
    let named = world.user_in(&shop.dir, &["open", "worker"]);
    let _ = named.ends_with(78).error_says("config.toml:2");
    assert_eq!(world.soldier_names(), [] as [std::string::String; 0]);
}

// VERIFIES agents:command-comes-only-from-the-list
#[test]
fn a_tool_around_the_agent_gets_the_folders_of_the_soldier() {
    let world = World::without_service();
    // A tool opens a folder by its path, so no path goes through a link.
    let (link, real) = (world.path("~/.local/state"), world.path("~/real-state"));
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    if link.exists() {
        fs::rename(&link, &real).unwrap();
    } else {
        fs::create_dir(&real).unwrap();
    }
    std::os::unix::fs::symlink(&real, &link).unwrap();
    world.start_service();
    let shop = world.project("shop");
    let log = world.path("~/around.words");
    let script = format!(
        "[ -d \"$2\" ] && [ -d \"$3\" ] && printf '%s\\n' \"$@\" > '{}'\n\
         while [ \"$1\" != -- ]; do shift; done\nshift\n\"$@\"\nexit\n",
        log.display()
    );
    world.install_shell_program("around", &script);
    let words = [
        "around",
        "{dir}",
        "{socket_dir}",
        "{scratch}",
        "{program}",
        "--",
        "claude",
    ];
    world.enable_agent("safe", &words, "claude");
    let words = ["open", "worker", "--agent", "safe", "--brief", "-"];
    let command = world.command(&words).dir(&shop.dir).stdin(BRIEF);
    let _ = command.run().ok();
    let worker = world.agent("worker-shop");
    let _ = worker.wait_until_idle();
    let text = world.read("~/around.words");
    let got: Vec<&str> = text.lines().collect();
    let variable = |name: &str| worker.env(name).unwrap().to_owned();
    assert_eq!(got[0], shop.dir.display().to_string());
    assert_eq!(got[1], variable("AGENTS_ARMY_SOCKET_DIR"));
    assert_eq!(got[2], variable("AGENTS_ARMY_SCRATCH"));
    let socket = variable("AGENTS_ARMY_SOCKET");
    assert_eq!(Path::new(&socket).parent().unwrap(), Path::new(got[1]));
    for folder in &got[1..3] {
        let folder = Path::new(folder);
        assert_eq!(folder.canonicalize().unwrap(), folder);
    }
    assert!(Path::new(got[3]).is_absolute() && Path::new(got[3]).is_file());
    assert_eq!(got[4..6], ["--", "claude"]);
    assert_eq!(got[6], "--name=worker-shop");
    let first = worker.first_message();
    assert!(first.contains(marked(BRIEF).trim_end()), "{first}");
    assert_eq!(world.soldier("worker-shop")["agent"], "safe");
    let _ = worker.run(&["whoami"]).ok().says("worker-shop");
}

/// The process of the soldier started with the old profile, so its events have the
/// old form.
// VERIFIES agents:command-comes-only-from-the-list
#[test]
fn a_change_of_the_list_changes_no_running_agent() {
    let world = World::new();
    let shop = world.project("shop");
    // This profile does not tell what an agent waits for.
    world.install_disabled_agent(&AgentProfile::new("robin").without("waits"));
    world.enable_agent("mine", &["claude"], "claude");
    let words = ["open", "worker", "--agent", "mine"];
    let _ = world.user_in(&shop.dir, &words).ok();
    let worker = world.agent("worker-shop");
    let _ = worker.wait_until_idle();
    let tells_the_wait = || {
        worker.start_turn("Go on.");
        worker.wait_for_the_user(support::Wait::Permission);
        let item = world.wait_for_item("stuck", Some("worker-shop"));
        assert!(item.to_string().contains("permission"), "{item}");
        worker.end_turn();
        world.wait_for_soldier("worker-shop", "state", "idle");
    };
    tells_the_wait();
    world.enable_agent("mine", &["robin"], "robin");
    tells_the_wait();
    world.disable_agent("mine");
    tells_the_wait();
    assert_eq!(world.soldier("worker-shop")["agent"], "mine");
}

// --- The environment ---------------------------------------------------------

// VERIFIES soldiers:environment-is-clean
#[test]
fn a_slow_program_of_the_user_stops_no_other_caller() {
    let world = World::new();
    let shop = world.project("shop");
    let login = world.read("~/.bash_profile");
    let gate = world.path("~/gate");
    pipe(&gate);
    let wait = format!("read -r _ < '{}'\n", gate.display());
    world.write("~/.bash_profile", &format!("{login}{wait}"));
    let mut open = world.command(&["open", "worker"]).dir(&shop.dir).start();
    // The gate opens only once the shell waits there, and not before.
    let pass = {
        let gate = gate.clone();
        std::thread::spawn(move || fs::OpenOptions::new().write(true).open(gate).unwrap())
    };
    let mut held = pass.join().unwrap();
    let _ = world.user(&["list"]).ok().never_says("worker-shop");
    assert!(open.runs());
    held.write_all(b"go\n").unwrap();
    drop(held);
    let _ = open.wait().ok();
    let _ = world.agent("worker-shop");

    // The same for a slow terminal.
    world.write("~/.bash_profile", &login);
    world.install_shell_program("slow", &format!("{wait}exec lark \"$1\"\n"));
    world.write(
        "~/.config/agents-army/terminals/lark.toml",
        "[actions]\nlist = [\"lark\", \"list\"]\nopen = [\"slow\", \"open\"]\n",
    );
    let words = ["open", "worker", "--new", "--name=second"];
    let open = world.command(&words).dir(&shop.dir).start();
    let mut held = fs::OpenOptions::new().write(true).open(&gate).unwrap();
    let _ = world.user(&["list"]).ok().says("second");
    held.write_all(b"go\n").unwrap();
    drop(held);
    let _ = open.wait().ok();
    world.wait_for_soldier("second", "state", "idle");
}

// VERIFIES soldiers:environment-is-clean
#[test]
fn the_output_of_a_login_shell_changes_no_variable() {
    let world = World::new();
    let shop = world.project("shop");
    let login = world.read("~/.bash_profile");
    let noise = "echo 'PATH=/wrong'\nexport LINES_OF_TEXT=$'one\\nPATH=/wrong'\n";
    world.write("~/.bash_profile", &format!("{login}{noise}"));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    assert_eq!(worker.env("PATH"), Some(world.env()["PATH"].as_str()));
    assert_eq!(worker.env("LINES_OF_TEXT"), Some("one\nPATH=/wrong"));

    world.write("~/.bash_profile", "echo 'no such tool' >&2\nexit 4\n");
    let words = ["open", "worker", "--new"];
    let _ = world
        .user_in(&shop.dir, &words)
        .refused()
        .error_says("shell");
    assert_eq!(world.soldier_names(), ["worker-shop"]);
}

/// A wrapper refuses to start where one of these variables is 1.
// VERIFIES soldiers:environment-is-clean
#[test]
fn an_agent_starts_without_the_marks_of_a_wrapper() {
    const MARKS: [&str; 2] = ["CLAUDE_SESSION_REENTRY", "CODEX_SESSION_REENTRY"];
    let world = World::without_service();
    let shop = world.project("shop");
    let service = MARKS
        .iter()
        .fold(world.command(&["service", "run"]), |command, mark| {
            command.env(mark, "1")
        });
    let _service = service.start();
    world.service.wait_until_ready();
    // A file of the login shell and a key can bring them too.
    let login = world.read("~/.bash_profile");
    let exports = MARKS.map(|mark| format!("export {mark}=1\n")).concat();
    world.write("~/.bash_profile", &format!("{login}{exports}"));
    world.configure(&format!("[run]\nvariables = {MARKS:?}\n"));

    let captain = world.open("captain-shop", "captain", &shop.dir);
    let brief = scratch(&captain).join("brief.md");
    fs::write(&brief, BRIEF).unwrap();
    let (folder, brief) = (text(&shop.dir), text(&brief));
    let command = ["agents-army", "open", "worker", &folder, "--brief", &brief];
    let marks = MARKS.map(|mark| format!("{mark}=1"));
    let words = [&["env", &marks[0], &marks[1]], &command[..]].concat();
    let _ = captain.run_program(&words).ok();
    let worker = world.agent("worker-shop");

    let words = ["agents-army", "open", "worker", "--new", "--name=here"];
    let set = MARKS.map(|mark| (mark, "1"));
    let terminal = world.in_terminal_with(&words, &shop.dir, support::WIDE, &set);
    let here = world.agent_on(&terminal);
    for agent in [&captain, &worker, &here] {
        for mark in MARKS {
            assert_eq!(agent.env(mark), None, "{:?}", agent.soldier());
        }
    }
}

/// The command of `open` can start a new terminal in its own group.
// VERIFIES service:failure-loses-nothing
#[test]
fn a_stop_during_an_opening_ends_nothing_that_the_terminal_started() {
    let world = World::new();
    let shop = world.project("shop");
    // Both programs end with the file, also after a failed test.
    let slow = "if [ \"$1\" = open ]; then\n\
                (while [ -e ~/beats ]; do echo; sleep 0.02; done) >> ~/beats &\n\
                echo $$ > ~/first\n\
                while [ -e ~/beats ]; do sleep 0.02; done; exit 3; fi\n\
                exec lark \"$1\"\n";
    world.install_shell_program("slow", slow);
    world.configure("[places]\nfirst_tab = []\n");
    let actions = ["list", "open"].map(|one| format!("{one} = [\"slow\", \"{one}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", actions.concat()));
    world.write("~/beats", "");
    let count = || fs::read(world.path("~/beats")).unwrap().len();
    let opening = world
        .command(&["open", "worker", "--name=one"])
        .dir(&shop.dir)
        .start();
    let first = wait_for("the command of the terminal", || {
        let first = fs::read_to_string(world.path("~/first")).ok()?;
        (first.ends_with('\n') && count() > 0).then(|| first.trim().to_owned())
    });
    world.service.stop();
    wait_for("the end of the command", || {
        let command = fs::read(format!("/proc/{first}/cmdline"));
        command.unwrap_or_default().is_empty().then_some(())
    });
    let before = count();
    wait_for("life of what the command started", || {
        (count() >= before + 3).then_some(())
    });
    opening.kill();
    fs::remove_file(world.path("~/beats")).unwrap();
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_restart_of_the_service_keeps_each_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let before = world.soldiers();
    world.service.stop();
    world.start_service();
    assert_eq!(world.soldiers(), before);
    let _ = captain.run(&["list"]).ok().says("captain-shop");
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    captain.start_turn("Go on.");
    wait_for("turn of the captain", || {
        (world.soldier("captain-shop")["state"] == "working").then_some(())
    });
    let list = world.user(&["list"]).ok();
    assert_eq!(rows(&list.stdout).len(), 2, "{list}");
}

/// A sandbox opened both folders at the start of the agent, so a new folder at the
/// same path would stay closed for it.
// VERIFIES sandbox:folders-exist-before-the-start
#[test]
fn the_folders_of_a_soldier_stay_the_same_over_a_restart_of_the_service() {
    use std::os::unix::fs::MetadataExt as _;
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let identities = || {
        ["AGENTS_ARMY_SOCKET_DIR", "AGENTS_ARMY_SCRATCH"].map(|name| {
            let data = fs::metadata(worker.env(name).unwrap()).unwrap();
            (data.dev(), data.ino())
        })
    };
    // An open folder keeps its number, so no new folder can get the same one.
    let _open = ["AGENTS_ARMY_SOCKET_DIR", "AGENTS_ARMY_SCRATCH"]
        .map(|name| fs::File::open(worker.env(name).unwrap()).unwrap());
    let before = identities();
    world.service.stop();
    assert_eq!(identities(), before);
    world.start_service();
    // The service answers here only after it has the socket of each soldier.
    let _ = world.user(&["list"]).ok();
    assert_eq!(identities(), before);
    let _ = worker.run(&["whoami"]).ok().says("worker-shop");
    world.service.crash();
    world.service.wait_until_ready();
    let _ = world.user(&["list"]).ok();
    assert_eq!(identities(), before);
    let _ = worker.run(&["whoami"]).ok().says("worker-shop");
}

/// The lines `key=value` of an output.
fn facts(text: &str) -> Vec<(&str, &str)> {
    let lines = text.lines().map(str::trim_end);
    let facts = lines.filter_map(|line| line.split_once('='));
    facts.filter(|(key, _)| !key.contains(' ')).collect()
}

// VERIFIES program:output-fits-its-reader
#[test]
fn an_opening_tells_its_facts_to_a_program() {
    let world = World::new();
    let shop = world.project("shop");
    let fix = shop.worktree("fix");
    let main = shop.dir.display().to_string();
    let open = ["open", "captain", "--name", "one"];
    let output = world.user_in(&fix, &open).ok();
    let own = facts(&output.stdout);
    let keys: Vec<&str> = own.iter().map(|(key, _)| *key).collect();
    assert_eq!(
        keys,
        ["home", "name", "conversation", "desktop"],
        "{output}"
    );
    assert_eq!((own[0].1, own[1].1, own[3].1), (&*main, "one", ""));
    let told = own[2].1;
    let conversation = world.agent("one").conversation();
    assert!(told.is_empty() || told == conversation, "{output}");
    // Nothing starts, so nothing has a fact.
    let output = world.user_in(&fix, &["open", "captain"]).ok();
    assert_eq!(facts(&output.stdout), [], "{output}");

    // The session stands on a desktop.
    world.configure(ROOST);
    let words = ["open", "worker", "--new", "--name", "two", "--desktop", "2"];
    let output = world.user_in(&shop.dir, &words).ok();
    let own = facts(&output.stdout);
    assert_eq!(
        (own[0], own[2]),
        (("name", "two"), ("desktop", "2")),
        "{output}"
    );
    // A person gets the same facts in the layout.
    let words = [
        "agents-army",
        "open",
        "worker",
        "--new",
        "--tab",
        "--name",
        "three",
        "--desktop",
        "2",
    ];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    assert_eq!(terminal.wait_for_the_end(), 0);
    let screen = terminal
        .shows("`three` opened")
        .shows("desktop is `2`")
        .screen();
    assert!(!screen.contains("name="), "{screen}");
}

// VERIFIES program:output-fits-its-reader
#[test]
fn a_program_beside_the_agent_gets_the_facts_first() {
    let world = World::new();
    let shop = world.project("shop");
    let words = ["open", "worker", "--here", "--name", "one"];
    let run = world.command(&words).dir(&shop.dir).start();
    let agent = wait_for("agent", || {
        world
            .agents()
            .into_iter()
            .find(|agent| agent.soldier() == Some("one"))
    });
    agent.end();
    let output = run.wait();
    let own = facts(&output.stdout);
    let own = [own[0], own[1], own[2]];
    assert_eq!(
        own,
        [("name", "one"), ("conversation", ""), ("desktop", "")],
        "{output}"
    );
}
