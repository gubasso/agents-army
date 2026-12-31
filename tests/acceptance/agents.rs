//! The acceptance tests of `SPEC-agents.md`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{program, refresh, service};

use crate::support::{
    Agent, AgentProfile, BRIEF, Doing, Output, Project, Wait, Way, World, never_within, wait_for,
    wait_up_to,
};

const PROFILE: &str = "~/.config/agents-army/agents/robin.toml";

const STORY: &str = "## Goal\n\nThe shop works.\n\n## Done\n\nNone\n\n## Findings\n\n\
    The cause is the cache.\n\n\
    ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n## Words of the user\n\nNone\n";

/// The words of a soldier that opens a worker with more options.
fn open_words<'a>(dir: &'a str, name: &'a str, more: &[&'a str]) -> Vec<&'a str> {
    let words = [
        "open", "worker", dir, "--new", "--name", name, "--brief", "-",
    ];
    [&words[..], more].concat()
}

/// A soldier opens a worker with more options, and the agent of it is idle.
#[track_caller]
fn open_with(world: &World, superior: &Agent, name: &str, dir: &Path, more: &[&str]) -> Agent {
    let dir = dir.display().to_string();
    let words = open_words(&dir, name, more);
    let _ = superior.run_with_stdin(&words, BRIEF).ok();
    let agent = world.agent(name);
    let _ = agent.wait_until_idle();
    agent
}

/// The entry with this name in a list of `agent list --json`: `agents`, or
/// `profiles`, which holds each profile with no entry.
#[track_caller]
fn in_list(world: &World, list: &str, name: &str) -> Option<Value> {
    let output = world.user(&["agent", "list", "--json"]).ok().json();
    let mut entries = output[list].as_array().unwrap().iter();
    entries.find(|entry| entry["name"] == name).cloned()
}

#[track_caller]
fn listed(world: &World, name: &str) -> Option<Value> {
    in_list(world, "agents", name)
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn an_opening_uses_a_new_profile() {
    let world = World::new();
    let _ = openings_use_the_profile(&world);
}

#[track_caller]
fn openings_use_the_profile(world: &World) -> AgentProfile {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // Only `claude` has an entry. Each other shipped profile waits for one.
    let entry = listed(world, "claude").unwrap();
    assert_eq!(entry["command"], json!(["claude"]), "{entry}");
    assert_eq!(in_list(world, "profiles", "claude"), None);
    for shipped in ["claude-session", "codex", "codex-session", "pi"] {
        assert_eq!(listed(world, shipped), None);
        let profile = in_list(world, "profiles", shipped);
        let profile = profile.unwrap_or_else(|| panic!("no `{shipped}`"));
        assert_eq!(profile["file"], Value::Null, "{profile}");
    }
    for list in ["agents", "profiles"] {
        assert_eq!(in_list(world, list, "robin"), None);
    }
    let dir = shop.dir.display().to_string();
    let words = open_words(&dir, "worker-late", &["--agent", "codex"]);
    let _ = captain
        .run_with_stdin(&words, BRIEF)
        .refused()
        .error_says("claude");

    // The service already runs, and nothing else changes.
    let robin = AgentProfile::new("robin");
    world.write(PROFILE, &robin.toml());
    let file = world.path(PROFILE).display().to_string();
    let profile = in_list(world, "profiles", "robin").unwrap();
    assert_eq!(profile["file"], file, "{profile}");
    assert_eq!(listed(world, "robin"), None);
    world.install_agent(&robin);
    assert_eq!(in_list(world, "profiles", "robin"), None);
    let entry = listed(world, "robin").unwrap();
    assert_eq!(entry["file"], file, "{entry}");
    assert_eq!(entry["command"], json!(["robin"]), "{entry}");
    assert_eq!(entry["profile"], "robin", "{entry}");
    let worker = open_with(
        world,
        &captain,
        "worker-login",
        &shop.dir,
        &["--agent", "robin"],
    );
    assert_eq!(worker.program(), "robin");
    let soldier = world.soldier("worker-login");
    assert_eq!(soldier["agent"], "robin");
    assert_eq!(soldier["superior"], "captain-shop");
    assert!(worker.first_message().contains("Do the work."));
    assert_eq!(listed(world, "robin").unwrap()["in_use"], true);

    // Another text of the same file replaces the profile.
    let with_model = |profile: &AgentProfile, model: &str| {
        let start = format!("start = [\"--model={model}\", ");
        profile.toml().replacen("start = [", &start, 1)
    };
    let text = with_model(&robin, "blue");
    world.write(PROFILE, &text);
    let next = open_with(
        world,
        &captain,
        "worker-cart",
        &shop.dir,
        &["--agent", "robin"],
    );
    assert!(next.argv().iter().any(|word| word == "--model=blue"));

    // The same for a profile of the program.
    let text = with_model(&AgentProfile::new("claude"), "green");
    world.write("~/.config/agents-army/agents/claude.toml", &text);
    let last = open_with(world, &captain, "worker-form", &shop.dir, &[]);
    assert!(last.argv().iter().any(|word| word == "--model=green"));
    robin
}

// VERIFIES agents:profile-adds-an-agent
#[test]
#[ignore = "An entry and a file add an agent: needs `agents-army resume`, `agents-army skill`, and `agents-army docs`"]
fn profile_adds_an_agent() {
    let world = World::new();
    let robin = openings_use_the_profile(&world);
    // The next commands use the changed fields too.
    let text = robin
        .toml()
        .replacen("resume = [", "resume = [\"--model=red\", ", 1)
        .replace("~/.robin/skills", "~/.robin/guides");
    world.write(PROFILE, &text);
    let worker = world.agent("worker-login");
    worker.start_turn("Look at the door.");
    worker.end_turn();
    world.wait_for_soldier("worker-login", "state", "idle");
    worker.end();
    world.wait_for_soldier("worker-login", "state", "ended");
    let _ = world.user(&["resume", "worker-login"]).ok();
    let worker = world.agent("worker-login");
    assert!(worker.argv().iter().any(|word| word == "--model=red"));
    let _ = world.user(&["skill", "land", "--agent", "robin"]).ok();
    let guides = world.snapshot("~/.robin/guides");
    assert!(guides.keys().any(|path| path.ends_with("SKILL.md")));

    // The program tells what a profile holds.
    let only = "Put into a profile only what a feature of agents-army needs.";
    let _ = world
        .user(&["skill", "show", "agents-army-setup"])
        .says(only);
    let topics = world.user(&["docs"]).ok().stdout;
    let mut topics = topics.split_whitespace();
    assert!(
        topics.any(|topic| world.user(&["docs", topic]).stdout.contains(only)),
        "no page says how to write a profile"
    );
}

/// The words of the agent `codex-safe`: Codex in a tool of the user.
const SAFE: [&str; 7] = [
    "cage",
    "--open={dir}",
    "--open={program}",
    "--write={socket_dir}",
    "--write={scratch}",
    "--",
    "codex",
];

/// Folders with a false `cage` and a false `codex` that write each start.
#[track_caller]
fn false_programs(world: &World) -> (String, PathBuf) {
    let folder = world.path("~/false");
    let starts = world.path("~/false-starts");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["cage", "codex"] {
        let file = folder.join(name);
        let text = format!("#!/bin/sh\necho {name} >> '{}'\n", starts.display());
        std::fs::write(&file, text).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", folder.display(), world.env()["PATH"]);
    (path, starts)
}

/// The worker runs in `codex` inside the tool, with each place in its words.
#[track_caller]
fn runs_in_the_tool(world: &World, worker: &Agent, name: &str) {
    assert_eq!(worker.program(), "codex");
    assert_eq!(world.soldier(name)["agent"], "codex-safe");
    let start = world.cage_starts().pop().expect("a start of the tool");
    let split = start.iter().position(|word| word == "--").unwrap();
    // After the command come the words of the profile, and nothing else.
    assert_eq!(start[split + 1], "codex", "{start:?}");
    assert_eq!(start[split + 1..], *worker.argv(), "{start:?}");
    assert!(worker.argv().len() > 1, "{start:?}");
    let program = start[2].strip_prefix("--open=").unwrap();
    assert!(program.starts_with('/'), "{start:?}");
    assert_eq!(Path::new(program).file_name().unwrap(), "agents-army");
    let place = |variable: &str| worker.env(variable).unwrap();
    // The program can name its full path.
    assert_eq!(Path::new(&start[0]).file_name().unwrap(), "cage");
    let expected = [
        format!("--open={}", worker.dir().display()),
        start[2].clone(),
        format!("--write={}", place("AGENTS_ARMY_SOCKET_DIR")),
        format!("--write={}", place("AGENTS_ARMY_SCRATCH")),
    ];
    assert_eq!(start[1..split], expected, "{start:?}");
}

/// Neither the user nor a soldier gives the command with its own `PATH`.
#[track_caller]
fn caller_changes_no_command(world: &World, captain: &Agent, dir: &Path) {
    let (path, starts) = false_programs(world);
    let folder = dir.display().to_string();
    let words = |name| open_words(&folder, name, &["--agent", "codex-safe"]);
    let of_the_user = world.command(&words("of-the-user"));
    let _ = of_the_user.env("PATH", &path).stdin(BRIEF).run().ok();
    runs_in_the_tool(world, &world.agent("of-the-user"), "of-the-user");

    let brief = Path::new(captain.env("AGENTS_ARMY_SCRATCH").unwrap()).join("brief.md");
    std::fs::write(&brief, BRIEF).unwrap();
    let brief = brief.display().to_string();
    let path = format!("PATH={path}");
    let mut own = words("of-the-captain");
    *own.last_mut().unwrap() = "codex-safe";
    let place = own.iter().position(|word| *word == "-").unwrap();
    own[place] = &brief;
    let start = ["env", &path, "agents-army"];
    let _ = captain.run_program(&[&start[..], &own].concat()).ok();
    runs_in_the_tool(world, &world.agent("of-the-captain"), "of-the-captain");
    assert!(!starts.exists(), "a false program started");
}

/// Whether an agent got the arguments of the user, each one filled in.
fn has_the_args(agent: &Agent) -> bool {
    let folder = format!("--model={}/{{rules}}", agent.dir().display());
    let argv = agent.argv();
    let blue = argv.iter().position(|word| word == "--model=blue");
    // They stand together, in their order.
    blue.is_some_and(|place| argv.get(place + 1) == Some(&folder))
}

/// Each new process uses the present entry and the present keys, except the
/// keys that name an agent.
#[track_caller]
fn present_entry_counts(world: &World, captain: &Agent, name: &str) {
    world.configure("[agents]\ndefault = \"claude\"\n\n[ranks.worker]\nagent = \"claude\"\n");
    let args = ["--model=blue", "--model={dir}/{rules}"];
    world.enable_agent_with("codex-safe", &SAFE, "codex", &args);
    let entry = listed(world, "codex-safe").unwrap();
    assert_eq!(entry["args"], json!(args), "{entry}");
    // A running soldier keeps its process, and its next one gets the arguments.
    assert!(!has_the_args(&world.agent(name)));
    let _ = captain.run(&["restart", name]).ok();
    let worker = world.agent(name);
    let _ = worker.wait_until_idle();
    runs_in_the_tool(world, &worker, name);
    assert!(has_the_args(&worker), "{:?}", worker.argv());
    let folder = worker.dir().display().to_string();
    let new = open_words(&folder, "worker-new", &["--agent", "codex-safe"]);
    let _ = captain.run_with_stdin(&new, BRIEF).ok();
    let new = world.agent("worker-new");
    assert!(has_the_args(&new), "{:?}", new.argv());
    // No other agent gets them, also one of the same rank.
    let other = open_words(&folder, "worker-other", &["--agent", "claude"]);
    let _ = captain.run_with_stdin(&other, BRIEF).ok();
    let other = world.agent("worker-other");
    assert!(!has_the_args(&other), "{:?}", other.argv());

    let mut changed = SAFE.to_vec();
    let scratch = SAFE[4].replace("--write", "--open");
    changed.insert(1, &scratch);
    world.enable_agent("codex-safe", &changed, "codex");
    worker.start_turn("Go on in a fresh context.");
    let _ = crate::handoff::ready(&worker, "refresh");
    let worker = crate::handoff::refresh(world, name, &worker);
    assert_eq!(worker.program(), "codex");
    assert_eq!(world.soldier(name)["agent"], "codex-safe");
    let start = world.cage_starts().pop().unwrap();
    let scratch = worker.env("AGENTS_ARMY_SCRATCH").unwrap();
    assert_eq!(start[1], format!("--open={scratch}"), "{start:?}");
    assert!(start.ends_with(worker.argv()), "{start:?}");
}

/// Without its entry, a soldier gets no new process and keeps the one it has.
#[track_caller]
fn missing_entry_starts_nothing(world: &World, captain: &Agent, name: &str, ended: &str) {
    let worker = world.agent(name);
    worker.start_turn("Go on in a fresh context.");
    let _ = crate::handoff::ready(&worker, "refresh");
    world.agent(ended).end();
    world.wait_for_soldier(ended, "state", "ended");
    world.disable_agent("codex-safe");
    let starts = world.cage_starts().len();
    let agents = world.agents().len();
    for output in [
        worker.run(&["refresh"]),
        captain.run(&["restart", name]),
        captain.run(&["resume", ended]),
    ] {
        let _ = output
            .refused()
            .error_says("codex-safe")
            .error_says("agents.list");
    }
    worker.end_turn();
    let _ = worker.wait_until_idle();
    never_within(Duration::from_secs(1), "another process", || {
        (world.agents().len() != agents || world.cage_starts().len() != starts).then_some(())
    });
    assert!(worker.runs());
    world.enable_agent("codex-safe", &SAFE, "codex");
}

// VERIFIES agents:command-comes-only-from-the-list
#[test]
fn an_opening_takes_its_command_from_the_list() {
    let world = World::new();
    let (shop, captain) = the_list_gives_the_command(&world);
    world.configure("");
    no_opening_without_an_entry(&world, &captain, &shop.dir);
}

#[track_caller]
fn the_list_gives_the_command(world: &World) -> (Project, Agent) {
    world.install_cage(&[]);
    world.install_disabled_agent(&AgentProfile::new("codex"));
    world.enable_agent("codex-safe", &SAFE, "codex");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let more = ["--agent", "codex-safe"];
    let worker = open_with(world, &captain, "worker-login", &shop.dir, &more);
    runs_in_the_tool(world, &worker, "worker-login");
    assert!(worker.first_message().contains("Do the work."));
    let _ = captain
        .run(&["message", "worker-login", "order: look at the lamp"])
        .ok();
    let _ = worker.wait_for_message("order: look at the lamp");

    caller_changes_no_command(world, &captain, &shop.dir);
    (shop, captain)
}

// VERIFIES agents:command-comes-only-from-the-list
#[test]
#[ignore = "Only the list says what starts: needs `agents-army task start`, `agents-army restart`, `agents-army resume`, `agents-army handoff`, and `agents-army refresh`"]
fn command_comes_only_from_the_list() {
    let world = World::new();
    let (shop, captain) = the_list_gives_the_command(&world);
    present_entry_counts(&world, &captain, "worker-login");
    missing_entry_starts_nothing(&world, &captain, "worker-login", "of-the-captain");

    let task = [
        "task",
        "add",
        "fix-cart",
        "--summary",
        "A part.",
        "--order",
        "Do it.",
        "--done-when",
        "It works.",
        "--agent",
        "claude",
    ];
    world.configure("");
    let _ = captain.run(&task).ok();
    let soldiers = world.soldiers().len();
    no_opening_without_an_entry(&world, &captain, &shop.dir);
    let started = captain.run(&["task", "start", "fix-cart", "--new-worker"]);
    let _ = started.refused().error_says("codex-safe");
    assert_eq!(world.soldiers().len(), soldiers);
}

/// The list then has only one entry, and `claude` is not enabled.
#[track_caller]
fn no_opening_without_an_entry(world: &World, captain: &Agent, dir: &Path) {
    for id in ["claude", "caged"] {
        world.disable_agent(id);
    }
    let soldiers = world.soldiers().len();
    let dir = dir.display().to_string();
    let words = open_words(&dir, "worker-cart", &["--agent", "claude"]);
    let opened = captain.run_with_stdin(&words, BRIEF);
    let _ = opened.refused().error_says("codex-safe");
    assert_eq!(world.soldiers().len(), soldiers);
}

const OF_THE_SHOP: &str = "[projects.\"~/Projects/shop\".ranks.worker]\nagent = \"codex\"\n";

/// The projects `shop` and `blog`, and the captain of `shop`.
#[track_caller]
fn a_chain_with_five_agents(world: &World) -> (Project, Project, Agent) {
    for name in ["codex", "pi", "robin", "heron", "finch"] {
        world.install_agent(&AgentProfile::new(name));
    }
    let shop = world.project("shop");
    let blog = world.project("blog");
    world.configure(OF_THE_SHOP);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    assert_eq!(captain.program(), "claude");
    (shop, blog, captain)
}

// VERIFIES agents:agents-mix-in-one-chain
#[test]
fn the_nearest_level_names_the_agent() {
    let world = World::new();
    let (shop, blog, captain) = a_chain_with_five_agents(&world);
    each_level_counts(&world, &captain, &shop.dir, &blog.dir);
}

#[track_caller]
fn each_level_counts(world: &World, captain: &Agent, shop: &Path, blog: &Path) {
    // Each level counts where no higher one names an agent.
    let levels = [
        OF_THE_SHOP,
        "[projects.\"~/Projects/shop\"]\nagent = \"pi\"\n",
        "[ranks.worker]\nagent = \"robin\"\n",
        "[agents]\ndefault = \"heron\"\n",
    ];
    let general = levels[2..].join("\n");
    let opens = |name: &str, dir: &Path, more: &[&str], program: &str| {
        let agent = open_with(world, captain, name, dir, more);
        assert_eq!(agent.program(), program, "{name}");
        assert_eq!(world.soldier(name)["agent"], program);
        agent
    };
    world.configure(&levels.join("\n"));
    opens("by-option", shop, &["--agent", "finch"], "finch");
    opens("by-rank-here", shop, &[], "codex");
    opens("by-rank", blog, &[], "robin");
    world.configure(&format!("{}\n{general}", levels[1]));
    opens("by-project", shop, &[], "pi");
    world.configure(levels[3]);
    world.enable_agent_with("heron", &["heron"], "heron", &["--model=blue"]);
    let last = opens("by-default", shop, &[], "heron");
    assert!(last.argv().iter().any(|word| word == "--model=blue"));
    for soldier in world.soldiers() {
        let chain = &soldier["chain"];
        assert_eq!(chain, "captain-shop", "{soldier}");
    }
}

// VERIFIES agents:agents-mix-in-one-chain
#[test]
#[ignore = "One chain can hold several agents: needs `agents-army task start` and `agents-army task show`"]
fn agents_mix_in_one_chain() {
    let world = World::new();
    let (shop, blog, captain) = a_chain_with_five_agents(&world);
    let try_add = |id: &str, more: &[&str]| {
        let words = [
            "task",
            "add",
            id,
            "--summary",
            "A part.",
            "--order",
            "Do it.",
            "--done-when",
            "It works.",
        ];
        captain.run(&[&words[..], more].concat())
    };
    let add = |id: &str, more: &[&str]| {
        let _ = try_add(id, more).ok();
    };
    let start = |id: &str, more: &[&str]| -> String {
        let words = ["task", "start", id, "--new-worker"];
        let _ = captain.run(&[&words[..], more].concat()).ok();
        let task = captain.run(&["task", "show", id, "--json"]).ok().json();
        let name = task["task"]["soldier"].as_str().unwrap();
        world.soldier(name)["agent"].as_str().unwrap().to_owned()
    };
    let _ = try_add("add-login", &["--agent", ""]).ends_with(2);
    add("add-login", &["--agent", "claude"]);
    add("fix-cart", &[]);
    add("fix-form", &["--agent", "claude"]);
    assert_eq!(start("add-login", &[]), "claude");
    assert_eq!(start("fix-cart", &[]), "codex");
    assert_eq!(start("fix-form", &["--agent", "pi"]), "pi");
    each_level_counts(&world, &captain, &shop.dir, &blog.dir);
}

/// The rules of `whoami --rules --json`, one of them from the file `mine.toml`.
#[track_caller]
fn rules_have_their_source(world: &World, agent: &Agent, name: &str, text: &str) {
    let me = agent.run(&["whoami", "--rules", "--json"]).ok().json();
    assert_eq!(me["soldier"]["name"], agent.soldier().unwrap(), "{me}");
    assert!(me["order"].is_string(), "{me}");
    let file = world.path("~/.config/agents-army/rules/mine.toml");
    let file = file.display().to_string();
    let rules = me["rules"].as_array().unwrap();
    let own = rules.iter().find(|rule| rule["name"] == name);
    let own = own.unwrap_or_else(|| panic!("no `{name}` in {me}"));
    assert_eq!(own["text"], text, "{me}");
    assert_eq!(own["source"], file, "{me}");
    let got = agent.rules();
    for rule in rules {
        let text = rule["text"].as_str().unwrap();
        assert!(got.contains(text), "the agent did not get {rule}");
    }
    let shipped = |rule: &&Value| rule["source"] == "shipped";
    assert!(rules.iter().any(|rule| shipped(&rule)), "{me}");
}

const COMMON: &str = "Drink some water.";
const OF_WORKER: &str = "Paint the button blue.";
const OF_LIEUTENANT: &str = "Count the buttons.";

#[track_caller]
fn has_the_rules(agent: &Agent, own: &str, other: &str) -> String {
    let printed = agent.run(&["whoami", "--rules"]).ok().stdout;
    for text in [&printed, &agent.rules()] {
        assert!(text.contains(COMMON), "no common rule in {text}");
        assert!(text.contains(own), "no rule of the rank in {text}");
        assert!(!text.contains(other), "a rule of another rank in {text}");
    }
    // The rules came before each text of this conversation.
    assert_eq!(agent.context()[0].role, "rules");
    printed
}

// VERIFIES agents:soldier-gets-the-rules-of-its-rank
#[test]
fn an_opened_soldier_has_the_rules_of_its_rank() {
    let world = World::new();
    let _ = workers_have_their_rules(&world);
}

#[track_caller]
fn workers_have_their_rules(world: &World) -> (Agent, Agent, String) {
    world.install_agent(&AgentProfile::new("pi"));
    world.write(
        "~/.config/agents-army/rules/mine.toml",
        &format!(
            "[drink-water]\ntext = \"{COMMON}\"\n\n\
             [paint-it]\ntext = \"{OF_WORKER}\"\nranks = [\"worker\"]\n\n\
             [count-them]\ntext = \"{OF_LIEUTENANT}\"\nranks = [\"lieutenant\"]\n"
        ),
    );
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let first = open_with(
        world,
        &captain,
        "worker-one",
        &shop.dir,
        &["--agent", "claude"],
    );
    let second = open_with(world, &captain, "worker-two", &shop.dir, &["--agent", "pi"]);
    let rules = has_the_rules(&first, OF_WORKER, OF_LIEUTENANT);
    rules_have_their_source(world, &first, "paint-it", OF_WORKER);
    assert_eq!(has_the_rules(&second, OF_WORKER, OF_LIEUTENANT), rules);
    (first, second, rules)
}

// VERIFIES agents:soldier-gets-the-rules-of-its-rank
#[test]
#[ignore = "Each agent gets the rules of the rank: needs `agents-army resume` and `agents-army promote`"]
fn soldier_gets_the_rules_of_its_rank() {
    let world = World::new();
    let (first, second, rules) = workers_have_their_rules(&world);
    // A resume gives the rules of now.
    second.kill();
    world.wait_for_soldier("worker-two", "state", "ended");
    let later = "Paint the button green.";
    let file = "~/.config/agents-army/rules/mine.toml";
    world.write(file, &world.read(file).replace(OF_WORKER, later));
    // A soldier prints the rules that it got, and not the ones of now.
    assert_eq!(has_the_rules(&first, OF_WORKER, later), rules);
    rules_have_their_source(&world, &first, "paint-it", OF_WORKER);
    let _ = world.user(&["resume", "worker-two"]).ok();
    world.wait_for_soldier("worker-two", "state", "idle");
    let _ = has_the_rules(&world.agent("worker-two"), later, OF_WORKER);

    let _ = world.user(&["promote", "worker-one", "lieutenant"]).ok();
    world.wait_for_soldier("worker-one", "state", "idle");
    let _ = has_the_rules(&world.agent("worker-one"), OF_LIEUTENANT, later);
}

const ONLY_THESE: &str = "Only these rules of `agents-army` count now. Its earlier ones in this \
    conversation no longer count, also one that is missing here. Rules from elsewhere, such as \
    an `AGENTS.md`, stay.";
const WHEN_CUT: &str = "If a notice says that this text was cut, run `agents-army whoami --rules` \
    before anything else.";

/// The newest text with the rules that a hook gave.
#[track_caller]
fn rules_of_the_hook(agent: &Agent) -> String {
    wait_for("rules of the hook", || {
        let mut known = agent.context().into_iter();
        known.rfind(|entry| entry.text.contains(ONLY_THESE))
    })
    .text
}

// VERIFIES agents:soldier-gets-the-rules-of-its-rank
#[test]
#[ignore = "Each agent gets the rules of the rank: needs the rules in the answer at the event `started` and `agents-army restart`"]
fn a_hook_gives_the_present_rules() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").with_rules_from_its_hook());
    let file = "~/.config/agents-army/rules/mine.toml";
    let rule = "Paint the button blue.";
    let other = "Drink some water.";
    let text = format!("[drink-water]\ntext = \"{other}\"\n\n[paint-it]\ntext = \"{rule}\"\n");
    world.write(file, &text);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let more = ["--agent", "robin"];
    let first = open_with(&world, &captain, "worker-robin", &shop.dir, &more);
    let given = |agent: &Agent| {
        let text = rules_of_the_hook(agent);
        let lines: Vec<&str> = text.lines().take(2).collect();
        assert_eq!(lines, [ONLY_THESE, WHEN_CUT]);
        assert!(text.contains(other), "{text}");
        text
    };
    assert!(given(&first).contains(rule));

    // The user turns the rule off, and the same conversation goes on.
    world.write(file, &format!("{text}off = true\n"));
    first.start_turn("Go on.");
    first.end_turn();
    let _ = captain.run(&["restart", "worker-robin"]).ok();
    world.wait_for_soldier("worker-robin", "state", "idle");
    let next = world.agent("worker-robin");
    assert_eq!(next.conversation(), first.conversation());
    assert!(!given(&next).contains(rule));
    let printed = next.run(&["whoami", "--rules"]).ok().stdout;
    let cut = "If a notice says that this output was cut, read the rest before anything else.";
    let lines: Vec<&str> = printed.lines().take(2).collect();
    assert_eq!(lines, [ONLY_THESE, cut]);
    assert!(!printed.contains(rule), "{printed}");
}

/// A host with a rule that no answer of the hook of `robin` can take.
fn with_a_long_rule(profile: AgentProfile) -> World {
    let world = World::new();
    world.install_agent(&profile.with_a_longest_text(LONGEST));
    let rule = format!("{}{LAST_WORDS}", "Look at each door. ".repeat(300));
    let text = format!("[look-at-it]\ntext = \"{rule}\"\n");
    world.write("~/.config/agents-army/rules/mine.toml", &text);
    world
}

const LONGEST: u32 = 4000;
const LAST_WORDS: &str = "Then paint the last one.";

// VERIFIES agents:soldier-gets-the-rules-of-its-rank
#[test]
#[ignore = "Each agent gets the rules of the rank: needs the rules in the answer at the event `started`"]
fn long_rules_come_before_the_first_message() {
    let world = with_a_long_rule(AgentProfile::new("robin").with_rules_from_its_hook());
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let more = ["--agent", "robin"];
    let worker = open_with(&world, &captain, "worker-robin", &shop.dir, &more);
    let text = rules_of_the_hook(&worker);
    assert!(
        text.len() <= usize::try_from(LONGEST).unwrap(),
        "{} bytes",
        text.len()
    );
    assert!(!text.contains(LAST_WORDS));
    let first = text.lines().next().unwrap();
    assert!(first.contains("agents-army whoami --rules"), "{first}");
    assert!(
        first.contains(|letter: char| letter.is_ascii_digit()),
        "{first}"
    );
    assert_eq!(text.lines().nth(1), Some(ONLY_THESE));

    // The agent read the notice of its first message and tried to show it.
    let notice = worker.notices().remove(0);
    let id = notice.split(' ').nth(1).unwrap().to_owned();
    let words = ["message", "show", &id];
    let _ = worker
        .run(&words)
        .refused()
        .error_says("agents-army whoami --rules");
    assert!(
        !worker
            .context()
            .iter()
            .any(|entry| entry.text.contains("Do the work."))
    );
    let _ = worker.run(&["whoami", "--rules"]).ok().says(LAST_WORDS);
    let _ = worker.run(&words).ok().says("Do the work.");
}

// VERIFIES agents:soldier-gets-the-rules-of-its-rank
#[test]
#[ignore = "Each agent gets the rules of the rank: needs the field `message.own_words`"]
fn a_plugin_waits_for_long_rules() {
    let robin = AgentProfile::new("robin").with_rules_from_its_hook_and_a_plugin();
    let world = with_a_long_rule(robin);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let more = ["--agent", "robin"];
    let worker = open_with(&world, &captain, "worker-robin", &shop.dir, &more);
    let first = wait_for("text of the plugin", || {
        worker.plugin_lines().into_iter().next()
    });
    let text = first["text"].as_str().unwrap();
    assert!(text.contains("agents-army whoami --rules"), "{text}");
    let has_the_brief = || {
        let mut lines = worker.plugin_lines().into_iter();
        lines.find(|line| line["text"].as_str().unwrap().contains("Do the work."))
    };
    never_within(Duration::from_secs(1), "the first message", has_the_brief);
    let _ = worker.run(&["whoami", "--rules"]).ok().says(LAST_WORDS);
    let _ = wait_for("first message", has_the_brief);
}

// VERIFIES agents:soldier-gets-the-rules-of-its-rank
#[test]
#[ignore = "Each agent gets the rules of the rank: needs `agents-army resume`"]
fn a_resumed_agent_gets_only_the_fixed_text() {
    let world = World::new();
    let robin = AgentProfile::new("robin").with_a_first_turn();
    world.install_agent(&robin);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let more = ["--agent", "robin"];
    let worker = open_with(&world, &captain, "worker-robin", &shop.dir, &more);
    worker.kill();
    world.wait_for_soldier("worker-robin", "state", "ended");
    let _ = captain.run(&["resume", "worker-robin"]).ok();
    let back = world.agent("worker-robin");
    let fixed = "Your conversation is open again. Wait for the next message.";
    assert_eq!(back.argv().last().map(String::as_str), Some(fixed));
}

// VERIFIES agents:command-works-without-an-event
#[test]
#[ignore = "Every feature has a command: needs `agents-army handoff` and `agents-army refresh`"]
fn command_works_without_an_event() {
    let world = World::new();
    let robin = AgentProfile::new("robin")
        .without("turn_ended")
        .without("prompt")
        .without("compacted");
    world.install_agent(&robin);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let more = ["--agent", "robin"];
    let worker = open_with(&world, &captain, "worker-login", &shop.dir, &more);
    let question = worker.ask("Which way?");
    worker.start_turn("Go on in a fresh context.");
    let _ = worker.run(&["handoff", "new"]).ok();
    let _ = worker
        .run_with_stdin(&["handoff", "story", "-"], STORY)
        .ok();
    let _ = worker.run(&["handoff", "check"]).ok();
    let _ = worker.start(&["refresh"], "");
    let next = wait_for("next generation", || {
        let agent = (!worker.runs()).then(|| world.agent("worker-login"))?;
        (agent.pid() != worker.pid()).then_some(agent)
    });
    let _ = next.wait_until_idle();
    wait_for("second generation", || {
        (world.soldier("worker-login")["generation"] == 2).then_some(())
    });

    // The story after a compaction, and the reminder at a text of the user.
    next.compact();
    let _ = next
        .run(&["whoami"])
        .ok()
        .says("The cause is the cache.")
        .says("captain-shop");
    let _ = next.run(&["pending"]).ok().says(&question);
}

/// The lines of `doctor agents` about an agent, with a space for each `_`.
#[track_caller]
fn gaps(world: &World, agent: &str) -> Vec<String> {
    let doctor = world.user(&["doctor", "agents"]);
    let lines = doctor.stdout.lines();
    let lines = lines.filter(|line| line.contains(agent));
    lines
        .map(|line| line.to_lowercase().replace('_', " "))
        .collect()
}

// VERIFIES agents:gap-is-stated
#[test]
fn gap_is_stated() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("conversation"));
    let abilities = [
        "resume",
        "input_line",
        "quiet",
        "tool",
        "needs_user",
        "turn_ended",
        "compacted",
    ];
    let mut heron = AgentProfile::new("heron");
    for ability in abilities {
        heron = heron.without(ability);
    }
    world.install_agent(&heron);
    world.install_agent(&AgentProfile::new("finch").way(Way::Event));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for name in ["robin", "heron", "finch"] {
        let soldier = format!("worker-{name}");
        open_with(&world, &captain, &soldier, &shop.dir, &["--agent", name]);
    }

    let of_robin = gaps(&world, "robin");
    let size = |line: &String| line.contains("context") && line.contains("notice");
    assert!(of_robin.iter().any(size), "{of_robin:?}");
    let of_heron = gaps(&world, "heron");
    for ability in abilities {
        let name = ability.replace('_', " ");
        assert!(
            of_heron.iter().any(|line| line.contains(&name)),
            "no `{ability}` in {of_heron:?}"
        );
    }
    // With this way, a message to an idle soldier waits for its next event.
    let of_finch = gaps(&world, "finch");
    let waits = |line: &String| line.contains("message") && line.contains("idle");
    assert!(of_finch.iter().any(waits), "{of_finch:?}");

    // The values of these agents are no guess.
    let robin = world.agent("worker-robin");
    robin.start_turn("Go on.");
    robin.set_context_tokens(5000);
    robin.end_turn();
    world.wait_for_soldier("worker-robin", "state", "idle");
    let soldier = world.soldier("worker-robin");
    assert_eq!(soldier["context_tokens"], Value::Null);
    let mut silent = AgentProfile::new("wren").without_its_settings();
    for event in [
        "started",
        "prompt",
        "tool",
        "needs_user",
        "turn_ended",
        "ended",
        "compacted",
    ] {
        silent = silent.without(event);
    }
    world.install_agent(&silent);
    open_with(
        &world,
        &captain,
        "worker-wren",
        &shop.dir,
        &["--agent", "wren"],
    );
    assert_eq!(world.soldier("worker-wren")["state"], "unknown");
}

// VERIFIES agents:gap-is-stated
#[test]
#[ignore = "A missing ability is stated: needs the value `plugin` of `message.way` and the gaps of `message.cut` and `message.own_words` in `agents-army doctor agents`"]
fn a_gap_of_a_field_is_stated() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin"));
    let plugin = |name: &str| AgentProfile::new(name).way(Way::Plugin);
    world.install_agent(&plugin("wren").without("message.cut"));
    world.install_agent(&plugin("crane"));
    // A line about an agent comes only while something uses it.
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for name in ["robin", "wren", "crane"] {
        let soldier = format!("worker-{name}");
        let _ = open_with(&world, &captain, &soldier, &shop.dir, &["--agent", name]);
    }
    let states = |agent: &str, field: &str| {
        let field = field.replace('_', " ");
        let gaps = gaps(&world, agent);
        (gaps.iter().any(|line| line.contains(&field)), gaps)
    };
    for (agent, field, wanted) in [
        ("robin", "message.own_words", true),
        ("robin", "status.args", true),
        ("wren", "message.cut", true),
        ("wren", "message.own_words", false),
        ("crane", "message.cut", false),
    ] {
        let (states, gaps) = states(agent, field);
        assert_eq!(states, wanted, "`{field}` in {gaps:?}");
    }
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn an_event_of_an_inner_agent_does_not_count() {
    let world = World::new();
    let _ = events_of_the_soldier_count(&world);
    let _ = events_with_no_begin_count(None);
    event_below_a_launcher_counts(None);
}

#[track_caller]
fn events_of_the_soldier_count(world: &World) -> (Agent, String) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let conversation = worker.conversation();
    worker.start_turn("Look for the cause.");
    world.wait_for_soldier("worker-login", "state", "working");
    let inner = worker.run_program(&["claude", "--once", "--", "A small question."]);
    let _ = inner.ok();
    never_within(Duration::from_secs(1), "event of the inner agent", || {
        let state = world.soldier("worker-login")["state"].clone();
        (state != "working").then_some(state)
    });
    let mut names = world.soldier_names();
    names.sort_unstable();
    assert_eq!(names, ["captain-shop", "worker-login"]);

    // Its own event counts, and its own conversation comes back.
    worker.end_turn();
    world.wait_for_soldier("worker-login", "state", "idle");
    (captain, conversation)
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
#[ignore = "An event counts only for its own soldier: needs `agents-army restart`"]
fn event_counts_for_its_own_soldier() {
    let world = World::new();
    let (captain, conversation) = events_of_the_soldier_count(&world);
    let _ = captain.run(&["restart", "worker-login"]).ok();
    let again = world.agent("worker-login");
    assert_eq!(again.conversation(), conversation);
    event_of_another_agent_never_counts();
    event_below_a_launcher_counts(Some(1234));
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
#[ignore = "An event counts only for its own soldier: needs the field `message.variables`"]
fn a_second_start_changes_no_variable() {
    let world = World::new();
    let robin = AgentProfile::new("robin").way(Way::EventOrCommand);
    world.install_agent(&robin.with_variables(&["CART_COLOR", "CART_SIZE"]));
    // Only the agent has the variable, and not the command that gives a notice.
    world.install_shell_program(
        "robin-start",
        "if [ \"$1\" != queue ]; then export CART_COLOR=red; fi\nexec robin \"$@\"\n",
    );
    world.enable_agent("robin", &["robin-start"], "robin");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = open_with(
        &world,
        &captain,
        "worker-robin",
        &shop.dir,
        &["--agent", "robin"],
    );
    let gets = |line: &str| {
        world.wait_for_soldier("worker-robin", "state", "idle");
        let known = world.queued().len();
        let _ = captain.run(&["message", "worker-robin", line]).ok();
        let _ = worker.wait_for_message(line);
        let _ = worker.wait_until_idle();
        for (variable, value) in [("CART_COLOR", Some("red")), ("CART_SIZE", None)] {
            let values = world.queued_with(variable).split_off(known);
            assert!(!values.is_empty());
            assert!(
                values.iter().all(|own| own.as_deref() == value),
                "{variable}: {values:?}"
            );
        }
    };
    gets("info: the first cart");

    worker.start_turn("Go on.");
    let event = json!({
        "hook": "on_start",
        "session_id": worker.conversation(),
        "dir": shop.dir,
    });
    let line =
        format!("printf '%s' '{event}' | CART_COLOR=blue CART_SIZE=9 agents-army event started");
    let _ = worker.run_program(&["bash", "-c", &line]).ok();
    worker.end_turn();
    gets("info: the second cart");
}

/// A launcher starts a script, the script starts the agent, and both stay. They
/// send no event, and the profile names all three programs.
#[track_caller]
fn event_below_a_launcher_counts(size: Option<u64>) {
    let world = World::new();
    let swan = AgentProfile::new("swan").process(&["swan-start", "swan.js", "swan"]);
    world.install_agent(&swan);
    // The last command keeps each shell from becoming the next program.
    world.install_shell_program("swan-start", "swan.js \"$@\"\nexit $?\n");
    world.install_shell_program("swan.js", "swan \"$@\"\nexit $?\n");
    world.enable_agent("swan", &["swan-start"], "swan");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let more = ["--agent", "swan"];
    let worker = open_with(&world, &captain, "worker-login", &shop.dir, &more);
    assert_eq!(worker.program(), "swan");
    world.wait_for_soldier("worker-login", "state", "idle");
    if let Some(tokens) = size {
        worker.set_context_tokens(tokens);
    }
    worker.start_turn("Look for the cause.");
    world.wait_for_soldier("worker-login", "state", "working");

    // An agent below that one is another agent.
    let words = ["claude", "--once", "--", "A small question."];
    let _ = worker.run_program(&words).ok();
    never_within(Duration::from_secs(1), "event of the inner agent", || {
        let state = world.soldier("worker-login")["state"].clone();
        (state != "working").then_some(state)
    });
    worker.end_turn();
    world.wait_for_soldier("worker-login", "state", "idle");
    assert_eq!(world.soldier("worker-login")["context_tokens"], json!(size));
}

/// A soldier of one agent asks another agent a small question, before and after
/// its own first event. No profile names both programs.
#[track_caller]
fn events_with_no_begin_count(size: Option<u64>) -> (World, Agent, String) {
    let world = World::new();
    // Its first event is the end of its first turn.
    let heron = AgentProfile::new("heron")
        .without("started")
        .without("prompt");
    world.install_agent(&heron);
    world.long_turns_from_the_start("heron");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = open_words(&dir, "worker-login", &["--agent", "heron"]);
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let worker = world.agent("worker-login");
    let _ = worker.wait_until(Doing::Working);
    let conversation = worker.conversation();
    let ask_another = |is_wrong: &dyn Fn(&Value) -> bool| {
        let words = ["claude", "--once", "--", "A small question."];
        let _ = worker.run_program(&words).ok();
        never_within(Duration::from_secs(1), "event of the inner agent", || {
            let soldier = world.soldier("worker-login");
            is_wrong(&soldier).then_some(soldier)
        });
    };
    // The first turn still runs.
    ask_another(&|soldier| soldier["state"] == "idle");

    if let Some(tokens) = size {
        worker.set_context_tokens(tokens);
    }
    worker.end_turn();
    world.wait_for_soldier("worker-login", "state", "idle");
    let shown = json!(size);
    assert_eq!(world.soldier("worker-login")["context_tokens"], shown);
    ask_another(&|soldier| soldier["state"] != "idle" || soldier["context_tokens"] != shown);
    (world, captain, conversation)
}

#[track_caller]
fn event_of_another_agent_never_counts() {
    let (world, captain, conversation) = events_with_no_begin_count(Some(1234));
    let _ = captain.run(&["restart", "worker-login"]).ok();
    let again = world.agent("worker-login");
    assert_eq!(again.program(), "heron");
    assert_eq!(again.conversation(), conversation);
}

#[track_caller]
fn names_the_settings(world: &World, agent: &str, soldier: &str) {
    let item = world.wait_for_item_without_events("stuck", Some(soldier));
    let title = item["title"].as_str().unwrap();
    assert!(title.starts_with("events: "), "{title}");
    let after = title.split_once(&format!("agents-army agent settings {agent}"));
    let (_, after) = after.unwrap_or_else(|| panic!("no command for the settings in {title}"));
    assert!(
        after.contains(&format!("agents-army restart {soldier}")),
        "{title}"
    );
}

#[track_caller]
fn the_first_turn_shows_the_missing_events(world: &World) -> (Project, Agent) {
    // The rules are in a file, and the start command holds the first message. So
    // no part has to report, and only the turn shows that the events are missing.
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    world.long_turns_from_the_start("robin");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = open_words(&dir, "worker-login", &["--agent", "robin"]);
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let worker = world.agent("worker-login");
    let _ = worker.wait_until(Doing::Working);
    let _ = world.open_under(&captain, "worker-cart", "worker", &shop.dir);
    let no_item_comes = || {
        never_within(Duration::from_secs(1), "an item before the end", || {
            world.pending().pop()
        });
    };
    no_item_comes();
    worker.says_to_the_user("The door is open.");
    worker.end_turn();
    names_the_settings(world, "robin", "worker-login");
    let others = world.pending();
    assert!(
        others.iter().all(|item| item["soldier"] == "worker-login"),
        "{others:?}"
    );
    (shop, captain)
}

// VERIFIES agents:missing-events-are-found
#[test]
fn missing_events_of_a_new_soldier_are_found() {
    let world = World::new();
    let _ = the_first_turn_shows_the_missing_events(&world);
}

// VERIFIES agents:missing-events-are-found
#[test]
#[ignore = "A soldier without its events is found: needs `agents-army resume`"]
fn missing_events_are_found() {
    let world = World::new();
    let (shop, captain) = the_first_turn_shows_the_missing_events(&world);
    // The events of the first process arrived, and those of the next one not.
    world.install_agent(&AgentProfile::new("owl"));
    let more = ["--agent", "owl"];
    let worker = open_with(&world, &captain, "worker-door", &shop.dir, &more);
    worker.start_turn("Go on.");
    worker.end_turn();
    world.wait_for_soldier("worker-door", "state", "idle");
    worker.kill();
    world.wait_for_soldier("worker-door", "state", "ended");
    fs::remove_file(world.path("~/.owl/hooks.json")).unwrap();
    let _ = captain.run(&["resume", "worker-door"]).ok();
    let worker = world.agent("worker-door");
    let _ = worker.wait_until_idle();
    let of_the_door = || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["soldier"] == "worker-door")
    };
    never_within(Duration::from_secs(1), "an item before a turn", of_the_door);
    worker.start_turn("Go on.");
    worker.says_to_the_user("The door is red.");
    worker.end_turn();
    names_the_settings(&world, "owl", "worker-door");
}

// VERIFIES agents:settings-are-only-printed
#[test]
fn settings_are_only_printed() {
    let world = World::new();
    let robin = AgentProfile::new("robin").without_its_settings();
    world.install_agent(&robin);
    let settings = "{\n  \"on_stop\": \"agents-army event turn_ended\"\n}";
    let text = format!(
        "{}\n[settings]\nfile = \"~/.robin/hooks.json\"\ntext = '''\n{settings}\n'''\n",
        robin.toml()
    );
    world.write(PROFILE, &text);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let of_claude = world.read("~/.claude/hooks.json");
    // The file holds a choice of the user too, so it is not the printed text.
    let own = of_claude.replacen('{', "{\n  \"theme\": \"dark\",", 1);
    assert!(!own.contains(of_claude.trim()));
    world.write("~/.claude/hooks.json", &own);
    // The agent itself writes its conversations.
    let files = || {
        let mut files = world.snapshot("~/.claude");
        files.retain(|path, _| !path.starts_with(world.path("~/.claude/sessions")));
        (files, world.snapshot("~/.config"))
    };
    world.install_disabled_agent(&AgentProfile::new("heron"));
    let of_heron = world.read("~/.heron/hooks.json");
    let before = files();

    let prints = |output: Output, file: &str, text: &str| {
        let output = output.ok();
        // The path stands with `~` or in full.
        let _ = output.clone().says(file);
        assert!(output.stdout.contains(text.trim()), "{output}");
    };
    let claude = ["agent", "settings", "claude"];
    prints(world.user(&claude), "/.claude/hooks.json", &of_claude);
    prints(captain.run(&claude), "/.claude/hooks.json", &of_claude);
    let robin = ["agent", "settings", "robin"];
    prints(world.user(&robin), "/.robin/hooks.json", settings);
    // A profile with no entry has its settings too.
    prints(
        world.user(&["agent", "settings", "heron"]),
        "/.heron/hooks.json",
        &of_heron,
    );

    assert!(files() == before, "a file of an agent changed");
    assert!(!world.path("~/.robin/hooks.json").exists());
}

/// The result and the whole line of each ability in the output of a test.
#[track_caller]
fn results(output: &Output) -> Vec<(String, String)> {
    let lines = output.stdout.lines();
    lines
        .filter_map(|line| {
            let word = line.split_whitespace().next()?;
            ["ok", "failed", "cannot"]
                .contains(&word)
                .then(|| (word.to_owned(), line.to_owned()))
        })
        .collect()
}

// VERIFIES agents:agent-is-tested
#[test]
#[ignore = "A test shows what an agent can do here: needs `agents-army agent test`"]
fn agent_is_tested() {
    let world = World::new();
    let codex = AgentProfile::new("codex").without("quiet");
    world.install_agent(&codex);
    let broken = codex.toml().replacen("--resume=", "--come-back=", 1);
    let file = "~/.config/agents-army/agents/codex.toml";
    world.write(file, &broken);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let of = |output: &Output, ability: &str| -> (String, String) {
        let found = results(output).into_iter().find(|(_, line)| {
            let name = line.split_whitespace().nth(1).unwrap_or_default();
            name == ability || (ability == "message" && name == "message.way")
        });
        found.unwrap_or_else(|| panic!("no result of `{ability}` in {output}"))
    };
    let closes = || {
        assert_eq!(world.soldier_names(), ["captain-shop"]);
        let agents = world.agents();
        let agents: Vec<&str> = agents.iter().map(Agent::program).collect();
        assert_eq!(agents, ["claude"]);
    };

    let test = ["agent", "test", "codex"];
    let output = world.user_in(&shop.dir, &test).ends_with(1);
    let (result, line) = of(&output, "resume");
    assert_eq!(result, "failed", "{output}");
    assert!(line.contains("unknown option --come-back"), "{output}");
    assert_eq!(of(&output, "start").0, "ok", "{output}");
    assert_eq!(of(&output, "message").0, "ok", "{output}");
    assert_eq!(of(&output, "turn_ended").0, "ok", "{output}");
    assert_eq!(of(&output, "quiet").0, "cannot", "{output}");
    // Each ability of the profile has a line.
    for ability in [
        "conversation",
        "input_line",
        "started",
        "prompt",
        "tool",
        "needs_user",
        "ended",
        "compacted",
    ] {
        let _ = of(&output, ability);
    }
    closes();

    // A soldier tests it too, and a tool can be around the trial.
    world.write(file, &codex.toml());
    let output = captain.run(&test);
    for ability in [
        "start",
        "resume",
        "message",
        "conversation",
        "input_line",
        "started",
        "prompt",
        "turn_ended",
        "ended",
    ] {
        assert_eq!(of(&output, ability).0, "ok", "`{ability}` in {output}");
    }
    closes();
    world.install_shell_program(
        "look",
        "case \"$2\" in --name=*) echo \"$(pwd)|$(ls -A)\" >> \"$HOME/looks\" ;; esac\n\
         exec \"$@\"\n",
    );
    world.enable_agent("codex-seen", &["look", "codex"], "codex");
    let output = world.user_in(&shop.dir, &["agent", "test", "codex-seen"]);
    assert_eq!(of(&output, "start").0, "ok", "{output}");
    let looks = world.read("~/looks");
    let (dir, files) = looks.lines().next().unwrap().split_once('|').unwrap();
    assert!(!Path::new(dir).starts_with(&shop.dir), "{looks}");
    assert_eq!(files, "", "the trial starts in a folder with files");
    closes();
    let _ = world
        .user(&["agent", "test", "pi"])
        .refused()
        .error_says("codex-seen");
}

/// The program knows the menu from `tools.menu`. The event after it changes the
/// kind only with a match in `waits`.
#[track_caller]
fn a_menu_of_a_tool_has_its_kind(world: &World, dir: &Path) {
    let dialog = "dialog = [\"trust_question\"]\n";
    let both = dialog.replace(']', ", \"choice\"]");
    for (name, waits, kind) in [("wren", both.as_str(), "dialog"), ("finch", dialog, "menu")] {
        let profile = AgentProfile::new(name);
        world.install_agent(&profile);
        let own = format!("{dialog}menu = [\"choice\"]\n");
        let text = profile.toml();
        assert!(text.contains(&own), "{text}");
        let file = format!("~/.config/agents-army/agents/{name}.toml");
        world.write(&file, &text.replacen(&own, waits, 1));
        has_a_menu(world, dir, name, kind);
    }
    // The profile of this one has no `fields.wait`.
    has_a_menu(world, dir, "robin", "menu");
}

/// The user opens a soldier with this agent, and its menu has this kind.
#[track_caller]
fn has_a_menu(world: &World, dir: &Path, program: &str, kind: &str) {
    let soldier = format!("menu-of-{program}");
    let words = [
        "open", "worker", "--new", "--name", &soldier, "--agent", program,
    ];
    let _ = world.user_in(dir, &words).ok();
    let agent = world.agent(&soldier);
    let _ = agent.wait_until_idle();
    agent.start_turn("Choose a color.");
    assert_eq!(agent.open_menu(), None);
    let title = || world.wait_for_item("stuck", Some(&soldier))["title"].clone();
    let wanted = format!("{kind}: {soldier}");
    wait_for(&format!("title `{wanted}`"), || {
        (title() == wanted.as_str()).then_some(())
    });
    never_within(Duration::from_millis(500), "another kind", || {
        (title() != wanted.as_str()).then_some(())
    });
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
fn stuck_soldier_is_noticed() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("waits"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let waits = |agent: &Agent, soldier: &str, wait: Wait, kind: &str| {
        agent.start_turn("Go on.");
        agent.wait_for_the_user(wait);
        // One second, and the time of the commands that look.
        let item = wait_up_to(Duration::from_secs(3), "stuck item", || {
            let mut items = world.pending().into_iter();
            items.find(|item| item["kind"] == "stuck" && item["soldier"] == soldier)
        });
        assert_eq!(item["title"], format!("{kind}: {soldier}"));
        let id = item["id"].as_str().unwrap();
        let number = id.strip_prefix('w').unwrap_or_default();
        assert!(number.parse::<u64>().is_ok(), "{item}");
        assert_eq!(item["box"], "inbox");
        // The same event again does not show that it goes on.
        agent.wait_for_the_user(wait);
        never_within(Duration::from_millis(500), "end of the item", || {
            (world.pending().len() != 1).then_some(())
        });
        assert_eq!(world.soldier(soldier)["state"], "stuck");
        world.terminal.tab_of(soldier).main().keys("y");
        wait_for("end of the item", || {
            world.pending().is_empty().then_some(())
        });
        agent.end_turn();
        world.wait_for_soldier(soldier, "state", "idle");
    };
    for (wait, kind) in [
        (Wait::Permission, "permission"),
        (Wait::Dialog, "dialog"),
        (Wait::Menu, "menu"),
    ] {
        waits(&worker, "worker-login", wait, kind);
    }

    // The profile of this agent does not tell the kind.
    let more = ["--agent", "robin"];
    let robin = open_with(&world, &captain, "worker-robin", &shop.dir, &more);
    waits(&robin, "worker-robin", Wait::Permission, "unknown");

    // The end of the agent ends the item too.
    worker.start_turn("Go on.");
    worker.wait_for_the_user(Wait::Menu);
    let _ = world.wait_for_item("stuck", Some("worker-login"));
    worker.kill();
    wait_for("end of the item", || {
        world.pending().is_empty().then_some(())
    });
    a_menu_of_a_tool_has_its_kind(&world, &shop.dir);
}

/// What `robin` prints as the states of its running sessions.
pub fn report(world: &World, entries: &[(&str, &str, Value)]) {
    report_of(world, "robin", entries);
}

/// What an agent prints as the states of its running sessions.
fn report_of(world: &World, agent: &str, entries: &[(&str, &str, Value)]) {
    let entries = entries.iter();
    let entries: Vec<Value> = entries
        .map(|(id, alive, state)| json!({ "id": id, "alive": alive, "state": state }))
        .collect();
    let text = json!({ "sessions": entries }).to_string();
    // The program never reads the half of it.
    let [new, own] = ["new", "json"].map(|end| format!("~/.{agent}/states.{end}"));
    world.write(&new, &text);
    let [new, own] = [new, own].map(|one| world.path(&one));
    fs::rename(new, own).unwrap();
}

/// How often the program asked `robin` for the states, each time with no terminal.
#[track_caller]
fn times_asked(world: &World) -> usize {
    let calls = fs::read_to_string(world.path("~/.robin/states.calls")).unwrap_or_default();
    assert!(calls.lines().all(|line| line == "no terminal"), "{calls}");
    calls.lines().count()
}

/// The program asks twice more, so it took the first answer, and each of these
/// soldiers keeps its item. With several soldiers, nobody sees which one a question
/// is for, so the whole time passes in which an item has to end.
#[track_caller]
fn stays_stuck(world: &World, soldiers: &[&str]) {
    let before = times_asked(world);
    let begin = Instant::now();
    let time = Duration::from_secs(if soldiers.len() > 1 { 20 } else { 0 });
    let look = || {
        let items = world.pending();
        for soldier in soldiers {
            let mut kinds = items.iter().filter(|item| item["soldier"] == *soldier);
            assert!(
                kinds.any(|item| item["kind"] == "stuck"),
                "{soldier}: {items:?}"
            );
        }
    };
    wait_up_to(Duration::from_secs(60), "two more questions", || {
        look();
        (times_asked(world) >= before + 2 && begin.elapsed() >= time).then_some(())
    });
    never_within(Duration::from_secs(1), "end of an item", || {
        look();
        None::<()>
    });
}

/// The user opens a soldier with `robin`, whose agent then waits at a prompt.
#[track_caller]
pub fn waits_at_a_prompt(world: &World, dir: &Path, name: &str) -> Agent {
    let words = [
        "open", "worker", "--new", "--name", name, "--agent", "robin",
    ];
    let _ = world.user_in(dir, &words).ok();
    let agent = world.agent(name);
    let _ = agent.wait_until_idle();
    agent.start_turn("Go on.");
    agent.wait_for_the_user(Wait::Permission);
    let _ = world.wait_for_item("stuck", Some(name));
    agent
}

/// The program sees within 20 seconds that no agent waits.
#[track_caller]
fn each_item_ends(world: &World) {
    // The commands that look need a moment too.
    wait_up_to(Duration::from_secs(22), "end of each item", || {
        world.pending().is_empty().then_some(())
    });
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
fn a_prompt_that_the_user_leaves_ends_its_item() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").lists_its_sessions());
    let shop = world.project("shop");
    let words = [
        "open",
        "worker",
        "--new",
        "--name",
        "worker-login",
        "--agent",
        "robin",
    ];
    let _ = world.user_in(&shop.dir, &words).ok();
    let worker = world.agent("worker-login");
    let _ = worker.wait_until_idle();
    let id = worker.conversation();
    let says = |state: &str| report(&world, &[(&id, "yes", json!(state))]);

    // The agent reports the wait late, so the first seconds tell nothing.
    says("works");
    worker.start_turn("Go on.");
    let begin = Instant::now();
    worker.wait_for_the_user(Wait::Permission);
    let item = world.wait_for_item("stuck", Some("worker-login"));
    let rest = Duration::from_secs(4).saturating_sub(begin.elapsed());
    never_within(rest, "end of the item", || {
        world.pending().is_empty().then_some(())
    });
    says("asks");
    stays_stuck(&world, &["worker-login"]);
    assert_eq!(world.wait_for_item("stuck", Some("worker-login")), item);

    // The user leaves the prompt. The agent sends no event.
    world.terminal.tab_of("worker-login").main().keys("\x1b");
    let _ = worker.wait_until(Doing::Idle);
    says("rests");
    each_item_ends(&world);

    // Nothing waits, so the program asks no more.
    let asked = times_asked(&world);
    never_within(Duration::from_secs(10), "question", || {
        (times_asked(&world) > asked + 1).then_some(())
    });
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
fn an_unclear_state_keeps_the_item() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").lists_its_sessions());
    let shop = world.project("shop");
    let names = ["worker-gone", "worker-dead", "worker-two", "worker-null"];
    let workers = names.map(|name| waits_at_a_prompt(&world, &shop.dir, name));
    let ids = workers.each_ref().map(Agent::conversation);
    let [_, dead, two, null] = ids.each_ref().map(String::as_str);
    report(
        &world,
        &[
            ("another", "yes", json!("rests")),
            // The process of this entry ended.
            (dead, "no", json!("rests")),
            (two, "yes", json!("rests")),
            (two, "yes", json!("asks")),
            (null, "yes", Value::Null),
        ],
    );
    stays_stuck(&world, &names);
    let entries = ids
        .each_ref()
        .map(|id| (id.as_str(), "yes", json!("rests")));
    report(&world, &entries);
    each_item_ends(&world);
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
fn an_agent_with_no_answer_keeps_the_item() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").lists_its_sessions());
    let shop = world.project("shop");
    let name = "worker-login";
    let worker = waits_at_a_prompt(&world, &shop.dir, name);
    // The command of the agent fails, prints no JSON, and then hangs.
    stays_stuck(&world, &[name]);
    for text in ["no list today\n", ""] {
        world.write("~/.robin/states.json", text);
        stays_stuck(&world, &[name]);
    }
    report(&world, &[(&worker.conversation(), "yes", json!("rests"))]);
    each_item_ends(&world);
}

/// Soldiers with an old state. The last event that arrived says the same for each
/// one, and the agents of the first four can tell their state since then.
struct Old {
    /// A turn runs.
    works: Agent,
    /// It waits at a prompt.
    asks: Agent,
    /// No turn runs.
    rests: Agent,
    /// Its agent has no entry for it.
    gone: Agent,
    /// Its agent names no state in which no turn runs, and says that it works.
    plain: Agent,
}

const OLD: [&str; 5] = [
    "worker-works",
    "worker-asks",
    "worker-rests",
    "worker-gone",
    "worker-plain",
];

impl Old {
    /// Each agent reports its state.
    fn report(&self, world: &World) {
        let id = |agent: &Agent| agent.conversation();
        let [works, asks, rests, plain] =
            [&self.works, &self.asks, &self.rests, &self.plain].map(id);
        let entries = [
            (&*works, "yes", json!("works")),
            (&asks, "yes", json!("asks")),
            (&rests, "yes", json!("rests")),
        ];
        report_of(world, "robin", &entries);
        report_of(world, "heron", &[(&plain, "yes", json!("works"))]);
    }
}

fn agents_that_tell_their_state(world: &World) {
    world.install_agent(&AgentProfile::new("robin").tells_that_it_rests());
    world.install_agent(&AgentProfile::new("heron").lists_its_sessions());
}

/// Open five soldiers. After `before`, the event `lost` of each one reaches no
/// service, so its state is an old one after the next start.
#[track_caller]
fn with_old_states(world: &World, lost: &str, before: impl Fn(&Agent)) -> Old {
    agents_that_tell_their_state(world);
    let shop = world.project("shop");
    let agents = OLD.map(|name| {
        let program = if name == "worker-plain" {
            "heron"
        } else {
            "robin"
        };
        let words = [
            "open", "worker", "--new", "--name", name, "--agent", program,
        ];
        let _ = world.user_in(&shop.dir, &words).ok();
        let agent = world.agent(name);
        let _ = agent.wait_until_idle();
        world.wait_for_soldier(name, "state", "idle");
        before(&agent);
        agent
    });
    world.service.stop();
    let events = agents.each_ref().map(|agent| {
        let event = json!({ "hook": lost, "session_id": agent.conversation() });
        agent.start(&["event", lost], &event.to_string())
    });
    for event in events {
        let _ = event.wait().ok();
    }
    let [works, asks, rests, gone, plain] = agents;
    let old = Old {
        works,
        asks,
        rests,
        gone,
        plain,
    };
    old.report(world);
    world.start_service();
    for name in ["worker-gone", "worker-plain"] {
        world.wait_for_soldier(name, "state", "unknown");
    }
    old
}

/// The words end the agent of a soldier. They ask an agent with an old state first,
/// and cut no turn. The last event of each soldier is the end of a turn.
#[track_caller]
fn asks_before_the_end(words: &[&str], more: &[&str]) {
    let world = World::new();
    let old = with_old_states(&world, "prompt", |_| {});
    let words = |name| [words, &[name], more].concat();
    // No turn runs, or the agent gives no clear answer and the last event counts.
    let free = [&old.rests, &old.gone, &old.plain];
    for (agent, name) in free.into_iter().zip(&OLD[2..]) {
        let _ = world.user(&words(name)).ok();
        assert!(!agent.runs(), "{name}");
    }
    let busy = [(&old.works, OLD[0], "turn"), (&old.asks, OLD[1], "")];
    let terminals = busy.map(|(_, name, reason)| {
        let terminal = world.in_terminal(&[&["agents-army"], &*words(name)].concat());
        // For the wait at a prompt, the reason is the prompt or the turn.
        program::names_its_wait(&terminal, name, reason);
        terminal
    });
    never_within(Duration::from_secs(3), "the end of a turn", || {
        let mut both = busy.iter().zip(&terminals);
        let cut = both.find(|((agent, ..), terminal)| !agent.runs() || terminal.end().is_some());
        cut.map(|((_, name, _), terminal)| (name, terminal.screen()))
    });
    for ((agent, name, _), terminal) in busy.into_iter().zip(terminals) {
        let _ = service::event(agent, "turn_ended", &agent.conversation());
        assert_eq!(terminal.wait_for_the_end(), 0, "{}", terminal.screen());
        assert!(!agent.runs(), "{name}");
    }
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
#[ignore = "A soldier that waits for the user is noticed: needs `agents-army restart`"]
fn a_restart_asks_an_agent_with_an_old_state() {
    asks_before_the_end(&["restart"], &[]);
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
#[ignore = "A soldier that waits for the user is noticed: needs `agents-army retire`"]
fn a_retirement_asks_an_agent_with_an_old_state() {
    asks_before_the_end(&["retire"], &["--now"]);
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
#[ignore = "A soldier that waits for the user is noticed: needs `agents-army promote`"]
fn a_promotion_asks_an_agent_with_an_old_state() {
    asks_before_the_end(&["promote"], &["lieutenant"]);
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
#[ignore = "A soldier that waits for the user is noticed: needs `agents-army handoff` and `agents-army refresh`"]
fn a_refresh_asks_an_agent_with_an_old_state() {
    let world = World::new();
    // The last event that arrived is the begin of the turn with the refresh.
    let old = with_old_states(&world, "turn_ended", |agent| {
        refresh::accept(agent, "The cause is the cache.");
    });
    wait_up_to(
        Duration::from_secs(22),
        "end of the agent that rests",
        || (!old.rests.runs()).then_some(()),
    );
    let _ = refresh::next_of(&world, "worker-rests", &old.rests);
    let waiting = [
        (&old.works, OLD[0]),
        (&old.asks, OLD[1]),
        (&old.gone, OLD[3]),
        (&old.plain, OLD[4]),
    ];
    never_within(Duration::from_secs(3), "the end of a turn", || {
        let mut agents = waiting.iter();
        agents
            .find(|(agent, _)| !agent.runs())
            .map(|(_, name)| name)
    });
    for (agent, name) in waiting {
        let _ = service::event(agent, "turn_ended", &agent.conversation());
        let _ = refresh::next_of(&world, name, agent);
    }
}

// VERIFIES agents:stuck-soldier-is-noticed
#[test]
#[ignore = "A soldier that waits for the user is noticed: needs `agents-army adopt`"]
fn an_adoption_asks_an_agent_with_an_old_state() {
    let world = World::new();
    agents_that_tell_their_state(&world);
    let agents = OLD.map(|name| {
        let project = world.project(&name.replace("worker-", ""));
        let program = if name == "worker-plain" {
            "heron"
        } else {
            "robin"
        };
        let tab = world.in_lark(&project.dir, &[program]);
        let agent = world.agent_on(tab.main());
        agent.wait_until_idle();
        agent.start_turn("The word is heron.");
        agent.end_turn();
        let soldier = world.unknown_soldier(&project.dir);
        world.wait_for_soldier(&soldier, "state", "idle");
        (agent, project)
    });
    world.service.stop();
    world.start_service();
    let [works, asks, rests, gone, plain] = agents.each_ref().map(|(agent, _)| agent.clone());
    let old = Old {
        works,
        asks,
        rests,
        gone,
        plain,
    };
    old.report(&world);
    let names = agents.each_ref().map(|(_, project)| {
        let name = world.unknown_soldier(&project.dir);
        world.wait_for_soldier(&name, "state", "unknown");
        name
    });
    for number in 2..5 {
        let _ = world.user(&["adopt", &names[number], "captain"]).ok();
        assert!(!agents[number].0.runs(), "{}", OLD[number]);
    }
    let commands = [0, 1].map(|number| {
        let adopt = ["adopt", &names[number], "captain"];
        world.command(&adopt).start()
    });
    never_within(Duration::from_secs(3), "the end of a turn", || {
        (!agents[0].0.runs() || !agents[1].0.runs()).then_some(())
    });
    for ((agent, _), command) in agents.iter().zip(commands) {
        let _ = service::event(agent, "turn_ended", &agent.conversation());
        let _ = command.wait().ok();
        assert!(!agent.runs());
    }
}

/// The notifications of the agent until the end of one more turn.
#[track_caller]
fn after_a_turn(agent: &Agent) -> u32 {
    let turns = agent.turns();
    agent.start_turn("Go on.");
    agent.end_turn();
    assert!(agent.turns() > turns);
    agent.notifications()
}

// VERIFIES agents:agents-stay-quiet
#[test]
fn opened_agents_stay_quiet() {
    let world = World::new();
    only_some_ranks_notify(&world);
}

#[track_caller]
fn only_some_ranks_notify(world: &World) {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-cart", "lieutenant", &shop.dir);
    let workers: Vec<Agent> = (1..=10)
        .map(|part| world.open_under(&captain, &format!("worker-{part}"), "worker", &shop.dir))
        .collect();
    for agent in workers.iter().chain([&captain, &lieutenant]) {
        assert_eq!(after_a_turn(agent), 0, "{:?}", agent.soldier());
    }
    // The rule names three ranks, and the general is not one of them.
    assert!(after_a_turn(&general) > 0);

    world.configure("[ranks.worker]\nquiet = false\n\n[ranks.general]\nquiet = true\n");
    let loud = world.open_under(&captain, "worker-loud", "worker", &shop.dir);
    assert!(after_a_turn(&loud) > 0);
}

// VERIFIES agents:agents-stay-quiet
#[test]
#[ignore = "The dashboard is the only one that notifies: needs `agents-army restart` and the desktop notification"]
fn agents_stay_quiet() {
    let world = World::new();
    only_some_ranks_notify(&world);
    let _ = world.user(&["restart", "general"]).ok();
    let general = world.agent("general");
    let _ = general.wait_until_idle();
    assert_eq!(after_a_turn(&general), 0);
}

/// An opening refuses this wrong `message.way`, and its error names each of these.
#[track_caller]
fn a_wrong_way_names(allowed: &[&str]) {
    let world = World::new();
    let robin = AgentProfile::new("robin");
    world.install_agent(&robin);
    let (field, wrong) = ("way = \"command\"", "way = \"heron\"");
    let text = robin.toml().replacen(field, wrong, 1);
    let line = text.lines().position(|line| line == wrong).unwrap() + 1;
    world.write(PROFILE, &text);
    let shop = world.project("shop");
    let words = ["open", "worker", "--new", "--agent", "robin"];
    let output = world.user_in(&shop.dir, &words).ends_with(78);
    let file = world.path(PROFILE).display().to_string();
    let place = [format!("{file}:{line}"), format!("line {line}")];
    assert!(
        place.iter().any(|place| output.stderr.contains(place)),
        "{output}"
    );
    let output = output
        .error_says("agents/robin.toml")
        .error_says("message.way");
    for allowed in allowed {
        let mut words = output.stderr.split(|sign: char| !sign.is_alphanumeric());
        assert!(
            words.any(|word| word == *allowed),
            "no `{allowed}` in {output}"
        );
    }
    assert!(world.soldiers().is_empty());
}

// VERIFIES agents:broken-profile-stops-only-itself
#[test]
fn a_wrong_value_names_the_allowed_ones() {
    a_wrong_way_names(&["event", "command"]);
}

// VERIFIES agents:broken-profile-stops-only-itself
#[test]
#[ignore = "A broken profile stops only its own agent: needs the value `plugin` of `message.way`"]
fn a_wrong_way_names_the_plugin_too() {
    a_wrong_way_names(&["event", "command", "plugin"]);
}

// VERIFIES agents:broken-profile-stops-only-itself
#[test]
fn broken_profile_stops_only_itself() {
    let world = World::new();
    let robin = AgentProfile::new("robin");
    world.install_agent(&robin);
    let text = robin.toml().replacen("process = [", "processes = [", 1);
    let line = text.lines().position(|line| line.starts_with("processes"));
    let line = line.unwrap() + 1;
    world.write(PROFILE, &text);
    world.install_agent(&AgentProfile::new("heron"));
    world.uninstall("heron");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let before = world.soldiers();
    let stops = |agent: &str, code: i32| -> Output {
        let words = open_words(&dir, "worker-login", &["--agent", agent]);
        let output = captain.run_with_stdin(&words, BRIEF).ends_with(code);
        assert_eq!(world.soldiers(), before);
        output
    };
    let file = world.path(PROFILE).display().to_string();
    let output = stops("robin", 78)
        .error_says("agents/robin.toml")
        .error_says("process");
    let place = [format!("{file}:{line}"), format!("line {line}")];
    assert!(
        place.iter().any(|place| output.stderr.contains(place)),
        "no line {line} in {output}"
    );
    let _ = stops("heron", 1).error_says("heron");

    // The lowest version holds a number.
    for wrong in ["", "new"] {
        let lowest = format!("lowest = \"{wrong}\"");
        let text = robin.toml().replacen("lowest = \"1.0.0\"", &lowest, 1);
        assert!(text.contains(&lowest), "{text}");
        world.write(PROFILE, &text);
        let _ = stops("robin", 78)
            .error_says("agents/robin.toml")
            .error_says("lowest");
    }

    // Every other agent works, for this captain too.
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    assert_eq!(worker.program(), "claude");
    world.install_agent(&robin);
    let more = ["--agent", "robin"];
    let next = open_with(&world, &captain, "worker-cart", &shop.dir, &more);
    assert_eq!(next.program(), "robin");

    // An agent below the lowest version still opens.
    let text = robin
        .toml()
        .replacen("lowest = \"1.0.0\"", "lowest = \"99.0.0\"", 1);
    assert!(text.contains("99.0.0"), "{text}");
    world.write(PROFILE, &text);
    let old = open_with(&world, &captain, "worker-old", &shop.dir, &more);
    assert_eq!(old.program(), "robin");
}

/// What the error says when the test of a sandbox gave no answer.
pub const NO_ANSWER: &str = "the command of the entry possibly does not pass sandbox on";

/// The question before each setting for the sandbox of Codex.
pub const QUESTION: &str = "Does this agent have to commit?";

const A_MOMENT: Duration = Duration::from_millis(500);

/// Enable `robin` with a sandbox that is open or closed.
#[track_caller]
fn set_the_sandbox(world: &World, is_open: bool) {
    let args: &[&str] = if is_open { &["--net"] } else { &[] };
    world.enable_agent_with("robin", &["robin"], "robin", args);
}

/// The test ran like the agent itself: with its arguments before the message, in
/// its folder, and with its environment.
#[track_caller]
fn tested_like(world: &World, agent: &Agent) {
    let calls = world.sandbox_calls("robin");
    let call = calls.last().unwrap();
    let words: Vec<&str> = call["argv"].as_array().unwrap()[1..]
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect();
    let split = words.iter().position(|word| *word == "sandbox").unwrap();
    let mut before = words[..split].to_vec();
    let own = agent.argv()[1..].iter().map(String::as_str);
    let own = own.take_while(|word| *word != "--");
    // The words of a start count, also for an agent that goes on.
    let mut own: Vec<&str> = own.filter(|word| !word.starts_with("--resume=")).collect();
    before.sort_unstable();
    own.sort_unstable();
    assert_eq!(before, own, "{call}");
    assert!(before.contains(&"--net"), "{call}");
    assert_eq!(words[split + 1], "--", "{call}");
    assert_eq!(call["dir"], json!(agent.dir()), "{call}");
    let socket = agent.env("AGENTS_ARMY_SOCKET").unwrap();
    assert_eq!(call["socket"], socket, "{call}");
}

// VERIFIES agents:own-sandbox-is-tested
#[test]
#[ignore = "An agent starts only when its commands reach the service: needs `agents-army task start`, `agents-army task show`, `agents-army restart`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, and the field `sandbox.args`"]
fn own_sandbox_is_tested() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").with_own_sandbox());
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = [
        "task",
        "add",
        "fix-cart",
        "--summary",
        "A part.",
        "--order",
        "Do it.",
        "--done-when",
        "It works.",
        "--agent",
        "robin",
    ];
    let _ = captain.run(&words).ok();
    let task = || {
        let output = captain.run(&["task", "show", "fix-cart", "--json"]);
        output.ok().json()["task"].clone()
    };
    let known = |world: &World| {
        let tabs = world.terminal.tabs().len();
        (world.agents().len(), tabs, world.soldier_names())
    };
    let before = known(&world);
    let start = ["task", "start", "fix-cart", "--new-worker"];
    let output = captain.run(&start).refused().never_says(NO_ANSWER);
    assert!(!output.stderr.trim().is_empty(), "{output}");
    assert_eq!(known(&world), before);
    assert_eq!(task()["status"], "todo");
    assert_eq!(world.sandbox_calls("robin").len(), 1);

    set_the_sandbox(&world, true);
    let _ = captain.run(&start).ok();
    let task = task();
    let name = task["soldier"].as_str().unwrap();
    let worker = world.agent(name);
    world.wait_for_soldier(name, "state", "idle");
    tested_like(&world, &worker);

    // A changed entry never costs a running soldier.
    set_the_sandbox(&world, false);
    for words in [&["restart", name][..], &["promote", name, "lieutenant"]] {
        let _ = world.user(words).refused().never_says(NO_ANSWER);
        assert!(worker.runs());
        assert_eq!(world.agent(name).pid(), worker.pid());
        assert_eq!(world.soldier(name)["rank"], "worker");
    }
    worker.end();
    world.wait_for_soldier(name, "state", "ended");
    let before = known(&world);
    let _ = world.user(&["resume", name]).refused();
    assert_eq!(known(&world), before);
    assert_eq!(world.soldier(name)["state"], "ended");

    // The same holds for an agent that the user started.
    let blog = world.project("blog");
    let by_hand = world.agent_on(world.in_lark(&blog.dir, &["robin", "--net"]).main());
    let _ = by_hand.wait_until_idle();
    by_hand.start_turn("Look at the post.");
    by_hand.end_turn();
    let unknown = world.unknown_soldier(&blog.dir);
    let adopt = ["adopt", &unknown, "worker", "--name", "worker-blog"];
    let _ = world.user(&adopt).refused();
    assert!(by_hand.runs());

    set_the_sandbox(&world, true);
    let _ = world.user(&["resume", name]).ok();
    let _ = world.user(&adopt).ok();
    assert!(!by_hand.runs());
    for name in [name, "worker-blog"] {
        world.wait_for_soldier(name, "state", "idle");
        let _ = world.user(&["restart", name]).ok();
        world.wait_for_soldier(name, "state", "idle");
    }
    tested_like(&world, &world.agent("worker-blog"));
}

// VERIFIES agents:own-sandbox-is-tested
#[test]
#[ignore = "An agent starts only when its commands reach the service: needs the field `sandbox.args`"]
fn a_test_with_no_answer_is_no_yes() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").with_own_sandbox());
    let shop = world.project("shop");
    let dir = shop.dir.display().to_string();
    let refuses = |name: &str, code: &str, line: &str| {
        let words = [
            "open",
            "captain",
            &dir,
            "--new",
            "--name",
            "captain-new",
            "--agent",
            name,
            "--tab",
        ];
        let output = world.user(&words).refused().error_says(NO_ANSWER);
        let (_, cause) = output.stderr.split_once(NO_ANSWER).unwrap();
        let mut words = cause.split(|sign: char| !sign.is_alphanumeric());
        assert!(words.any(|word| word == code), "no `{code}` in {output}");
        assert!(cause.contains(line), "no `{line}` in {output}");
        assert!(world.soldiers().is_empty());
        assert!(world.agents().is_empty());
    };
    let install = |name: &str, then: &str| {
        let text = format!(
            "for word; do if [ \"$word\" = sandbox ]; then {then}; fi; done\nexec robin \"$@\"\n"
        );
        world.install_shell_program(name, &text);
        world.enable_agent_with(name, &[name], "robin", &["--net"]);
    };
    install(
        "wrap",
        "echo 'wrap: first' >&2; echo 'wrap: unknown word' >&2; exit 43",
    );
    refuses("wrap", "43", "wrap: unknown word");
    // A tool that prints its arguments and works gives no yes.
    install("echoes", "echo \"$@\"; echo 'echoes: done' >&2; exit 0");
    refuses("echoes", "0", "echoes: done");

    // The test waits 10 seconds for an answer.
    install("hangs", "exec sleep 600");
    let words = [
        "open", "captain", &dir, "--new", "--agent", "hangs", "--tab",
    ];
    let start = Instant::now();
    let _ = world.user(&words).refused().error_says(NO_ANSWER);
    let time = start.elapsed();
    assert!(time < Duration::from_secs(30), "{time:?}");
    assert!(world.soldiers().is_empty());
}

/// The setting that opens the way to the service, for each answer to the question.
const CODEX_SETTINGS: [&str; 4] = [
    r#"sandbox_mode="workspace-write""#,
    "sandbox_workspace_write.network_access=true",
    r#"sandbox_workspace_write.writable_roots=["{scratch}"]"#,
    r#"sandbox_mode="danger-full-access""#,
];

// VERIFIES agents:own-sandbox-is-tested
#[test]
#[ignore = "An agent starts only when its commands reach the service: needs the test of an own sandbox by `sandbox.args`"]
fn codex_gets_a_setting_for_its_sandbox() {
    let world = World::new();
    let shop = world.project("shop");
    let dir = shop.dir.display().to_string();
    for name in ["codex", "codex-session"] {
        world.install_agent_program(name);
        world.enable_agent(name, &[name], name);
        let words = ["open", "captain", &dir, "--new", "--agent", name, "--tab"];
        let output = world.user(&words).refused().never_says(NO_ANSWER);
        assert!(world.soldiers().is_empty());

        // First what the test does not see in a file, then the question, and then
        // the settings.
        let error = output.stderr.replace('`', "");
        let (cause, settings) = error.split_once(QUESTION).expect("no question");
        for key in ["sandbox_mode", "sandbox_workspace_write"] {
            assert!(
                cause.contains(key),
                "no `{key}` before the question: {output}"
            );
        }
        for setting in CODEX_SETTINGS {
            assert!(settings.contains(setting), "no `{setting}` in {output}");
            assert!(!cause.contains(setting), "`{setting}` too early: {output}");
        }
        // A user with a permission profile of their own.
        for text in ["enabled = true", r#"filesystem={"{scratch}"="write"}"#] {
            assert!(settings.contains(text), "no `{text}` in {output}");
        }
        // It closes nothing that the program does not need closed.
        assert!(!error.contains(r#""deny""#), "{output}");
    }
}

// VERIFIES agents:own-sandbox-is-tested
#[test]
#[ignore = "An agent starts only when its commands reach the service: needs the field `sandbox.args`"]
fn an_old_agent_with_a_sandbox_still_opens() {
    let world = World::new();
    let robin = AgentProfile::new("robin").with_own_sandbox();
    world.install_agent(&robin);
    let text = robin
        .toml()
        .replacen("lowest = \"1.0.0\"", "lowest = \"99.0.0\"", 1);
    assert!(text.contains("99.0.0"), "{text}");
    world.write(PROFILE, &text);
    set_the_sandbox(&world, true);
    let shop = world.project("shop");
    let dir = shop.dir.display().to_string();
    let words = [
        "open", "captain", &dir, "--new", "--agent", "robin", "--tab",
    ];
    let _ = world.user(&words).ok();
    assert_eq!(world.agent("captain-shop").program(), "robin");
    assert_eq!(world.sandbox_calls("robin").len(), 1);
}

/// The items on a brief that nobody read.
fn still_waits_for_a_reader(world: &World) -> Vec<String> {
    let mut items = world.pending();
    items.retain(|item| {
        let title = item["title"].as_str().unwrap();
        item["kind"] == "stuck" && title.starts_with("brief: ")
    });
    let soldier = |item: &Value| {
        let title = item["title"].as_str().unwrap();
        let cause = "this soldier did not read its brief: \
                     possibly its commands do not reach the service";
        assert!(title.contains(cause), "{item}");
        item["soldier"].as_str().unwrap().to_owned()
    };
    items.iter().map(soldier).collect()
}

/// Read the message of the first notice.
#[track_caller]
fn reads_its_brief(agent: &Agent) {
    let notice = wait_for("notice", || agent.notices().into_iter().next());
    let (_, command) = notice.split_once("`agents-army ").unwrap();
    let words: Vec<&str> = command.trim_end_matches(['.', '`']).split(' ').collect();
    let _ = agent.run(&words).ok();
}

// VERIFIES agents:own-sandbox-is-tested
#[test]
#[ignore = "An agent starts only when its commands reach the service: needs the field `sandbox.args` and `agents-army adopt`"]
fn a_brief_that_nobody_read_is_seen() {
    let world = World::new();
    let robin = AgentProfile::new("robin").with_own_sandbox();
    world.install_agent(&robin.with_stops(false).with_a_first_turn());
    set_the_sandbox(&world, true);
    world.leaves_notices_from_the_start("robin");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let is_seen = |names: &[&str]| {
        wait_for("item on the brief", || {
            (still_waits_for_a_reader(&world) == names).then_some(())
        });
    };
    let robin = ["--agent", "robin"];
    let one = open_with(&world, &captain, "worker-one", &shop.dir, &robin);
    is_seen(&["worker-one"]);
    reads_its_brief(&one);
    is_seen(&[]);
    let two = open_with(&world, &captain, "worker-two", &shop.dir, &robin);
    is_seen(&["worker-two"]);
    two.end();
    is_seen(&[]);

    // A turn that waits for the user, or that the user stopped, did not end.
    world.long_turns_from_the_start("robin");
    let dir = shop.dir.display().to_string();
    let words = open_words(&dir, "worker-three", &robin);
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let three = world.agent("worker-three");
    let _ = three.wait_until(Doing::Working);
    let is_quiet = || {
        never_within(A_MOMENT, "item on the brief", || {
            still_waits_for_a_reader(&world).into_iter().next()
        });
    };
    is_quiet();
    three.wait_for_the_user(Wait::Permission);
    is_quiet();
    let tab = world.terminal.tab_of("worker-three");
    tab.main().keys("\x1b");
    let _ = three.wait_until_idle();
    is_quiet();
    three.start_turn("Go on.");
    three.end_turn();
    is_seen(&["worker-three"]);
    three.end();
    is_seen(&[]);

    // The first turn of an adopted agent begins with no notice.
    let blog = world.project("blog");
    let by_hand = world.agent_on(world.in_lark(&blog.dir, &["robin", "--net"]).main());
    let _ = by_hand.wait_until_idle();
    by_hand.start_turn("Look at the post.");
    by_hand.end_turn();
    let unknown = world.unknown_soldier(&blog.dir);
    let adopt = ["adopt", &unknown, "worker", "--name", "worker-blog"];
    let _ = world.user(&adopt).ok();
    let worker = world.agent("worker-blog");
    let _ = worker.wait_until(Doing::Working);
    assert!(worker.notices().is_empty(), "{:?}", worker.notices());
    worker.end_turn();
    wait_for("notice", || worker.notices().into_iter().next());
    is_quiet();
    reads_its_brief(&worker);
    worker.end_turn();
    is_quiet();
}
