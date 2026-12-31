//! The rules of `docs/specs/SPEC-soldiers.md`.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::program::{install_shipped, value_of, words_of_the_start};
use crate::support::{
    Agent, AgentProfile, BRIEF, Doing, HeldOpening, Notification, Output, Project, Pty,
    UserCommand, UserRun, WIDE, Wait, World, ignored_signals, is_running, marked, never_within,
    wait_for, wait_up_to,
};
use crate::{handoff, service};

/// How long the program gets for something that it must not do.
const A_MOMENT: Duration = Duration::from_millis(500);

/// The names of the soldiers with a rank.
#[track_caller]
fn chain(world: &World) -> Vec<String> {
    let mut names: Vec<_> = world
        .soldiers()
        .iter()
        .filter(|soldier| !soldier["rank"].is_null())
        .filter_map(|soldier| soldier["name"].as_str().map(str::to_owned))
        .collect();
    names.sort();
    names
}

/// The name of the soldier that a command opened beside the known ones.
#[track_caller]
fn opened(world: &World, open: impl FnOnce() -> Output) -> String {
    let before = chain(world);
    let output = open().ok();
    let mut new = chain(world);
    new.retain(|name| !before.contains(name));
    assert_eq!(new.len(), 1, "the new soldiers after {output}");
    new.remove(0)
}

/// The user starts the agent `claude` by hand in a new session of `lark`, and
/// tells it a word.
#[track_caller]
pub fn by_hand(world: &World, dir: &Path) -> Agent {
    let tab = world.in_lark(dir, &["claude"]);
    let agent = world.agent_on(tab.main());
    agent.wait_until_idle();
    agent.start_turn("The word is heron.");
    agent.end_turn();
    agent
}

/// The texts of the user that an agent still knows.
fn knows(agent: &Agent, text: &str) -> bool {
    agent
        .context()
        .iter()
        .any(|entry| entry.role == "user" && entry.text == text)
}

/// Add a task to the file of a soldier.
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
    task["task"]["status"].as_str().unwrap_or("").to_owned()
}

fn scratch(agent: &Agent) -> PathBuf {
    PathBuf::from(agent.env("AGENTS_ARMY_SCRATCH").unwrap())
}

// VERIFIES soldiers:bare-command-opens-the-general
#[test]
#[ignore = "The command alone opens the general: needs `agents-army retire` and the dashboard"]
fn bare_command_opens_the_general() {
    let world = World::new();
    assert_eq!(opened(&world, || world.user(&[])), "general");
    let general = world.agent("general");
    let soldier = world.soldier("general");
    assert_eq!(soldier["rank"], "general");
    assert_eq!(soldier["superior"], "user");
    world.desktop.focus_the_browser();

    let _ = world.user(&[]).ok();
    let front = world.terminal.front().expect("the terminal in front");
    assert_eq!(front.soldier.as_deref(), Some("general"));
    assert_eq!(chain(&world), ["general"]);
    assert_eq!(world.agents().len(), 1);

    world.desktop.focus_the_browser();
    let browser = world.desktop.focus();
    let _ = general.run(&[]).ok().says("retire").says("inbox");
    assert_eq!(world.desktop.focus(), browser);
    assert_eq!(chain(&world), ["general"]);
    general_that_ended_comes_back(&world, &general);
    mistake_leaves_the_general_in_reach();
    mistake_opens_no_general();
    two_calls_open_one_general();
    failed_opening_ends_both_calls();
    mistake_during_the_opening_hides_nothing();
    general_out_of_reach_is_no_mistake();
}

/// `open` refuses each mistake, also when a soldier fits. The command alone
/// opens nothing here, so it still shows the general.
#[track_caller]
fn mistake_leaves_the_general_in_reach() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("general", "general", &shop.dir);
    let _ = world.open("worker-shop", "worker", &shop.dir);
    let is_in_front = |name: &str, case: &str| {
        let front = world.terminal.front().unwrap().soldier;
        assert_eq!(front.as_deref(), Some(name), "{case}");
        assert_eq!(chain(&world), ["general", "worker-shop"], "{case}");
        assert_eq!(world.agents().len(), 2, "{case}");
    };
    for (file, mistake, key) in MISTAKES {
        let _ = world.user(&["focus", "worker-shop"]).ok();
        is_in_front("worker-shop", "before the mistake");
        world.write(file, mistake);
        let path = world.path(file).display().to_string();
        let names_it = |output: &Output| {
            let rest = output.stderr.replace(&path, "<file>");
            assert!(rest.contains("<file>"), "no `{path}` in {output}");
            assert!(rest.contains(key), "no `{key}` in {output}");
        };

        let output = world.user(&["open", "general"]).ends_with(78);
        names_it(&output);
        is_in_front("worker-shop", mistake);
        let output = world.user(&[]).ends_with(0);
        // Only a mistake in the configuration has a warning.
        if file == CONFIG {
            names_it(&output);
        }
        is_in_front("general", mistake);
        let output = world.user_in(&shop.dir, &["open", "worker"]).ends_with(78);
        names_it(&output);
        is_in_front("general", mistake);
        world.write(file, "");
    }

    // Without these profiles, nothing can show the general.
    world.configure(BOTH_PROFILES);
    for (profile, mistake) in BROKEN_PROFILES {
        let right = world.read(profile);
        world.write(profile, mistake);
        let _ = world.user(&[]).ends_with(78);
        assert_eq!(chain(&world), ["general", "worker-shop"]);
        assert_eq!(world.agents().len(), 2);
        world.write(profile, &right);
        let _ = world.user(&[]).ends_with(0);
    }
}

/// While no general runs, the command alone would open or resume one.
#[track_caller]
fn mistake_opens_no_general() {
    let world = World::new();
    let nothing_opens = |case: &str| {
        let before = world.soldiers();
        let stops = |file: &str, mistake: &str| {
            let right = world.path(file).exists().then(|| world.read(file));
            world.write(file, mistake);
            let output = world.user(&[]).ends_with(78);
            assert_eq!(world.soldiers(), before, "{case}: {output}");
            assert!(world.agents().is_empty(), "{case}: {output}");
            world.write(file, &right.unwrap_or_default());
        };
        for (file, mistake, _) in MISTAKES {
            stops(file, mistake);
        }
        world.configure(BOTH_PROFILES);
        for (file, mistake) in BROKEN_PROFILES {
            stops(file, mistake);
        }
        world.configure("");
    };

    nothing_opens("no general yet");
    let _ = world.user(&[]).ends_with(0);
    world.agent("general").end();
    world.wait_for_soldier("general", "state", "ended");
    nothing_opens("the general ended");
    let _ = world.user(&["retire", "general"]).ok();
    nothing_opens("the general retired");
    let _ = world.user(&[]).ends_with(0);
    assert_eq!(chain(&world), ["general"]);
}

#[track_caller]
fn two_calls_open_one_general() {
    let world = World::new();
    // At the same moment, either one can be the first.
    let calls = [&[][..], &[]].map(|words| world.command(words).start());
    for call in calls {
        let _ = call.wait().ends_with(0);
    }
    assert_eq!(chain(&world), ["general"]);
    assert_eq!(world.agents().len(), 1);

    // Here the second one comes during the opening.
    let world = World::new();
    let opening = world.hold_the_next_opening(true);
    let [first, second] = second_call_waits(&world, &opening);
    opening.go_on();
    let _ = first.wait().ends_with(0);
    let _ = second.wait().ends_with(0);
    assert_eq!(chain(&world), ["general"]);
    assert_eq!(world.agents().len(), 1);
    let front = world.terminal.front().expect("the terminal in front");
    assert_eq!(front.soldier.as_deref(), Some("general"));
}

#[track_caller]
fn failed_opening_ends_both_calls() {
    let world = World::new();
    let opening = world.hold_the_next_opening(false);
    let calls = second_call_waits(&world, &opening);
    opening.go_on();
    for call in calls {
        let _ = call.wait().ends_with(1).error_says("no tab opened");
    }
    assert!(chain(&world).is_empty());
    assert!(world.agents().is_empty());
}

/// The second call opens nothing itself, so it shows the general after the
/// opening, as it shows one that runs already.
#[track_caller]
fn mistake_during_the_opening_hides_nothing() {
    for (file, mistake, key) in MISTAKES {
        let world = World::new();
        let opening = world.hold_the_next_opening(true);
        let first = world.command(&[]).start();
        opening.wait_until_it_starts();
        world.write(file, mistake);
        let second = world.command(&[]).start();
        opening.go_on();
        let output = second.wait().ends_with(0);
        if file == CONFIG {
            let path = world.path(file).display().to_string();
            let _ = output.error_says(&path).error_says(key);
        }
        let _ = first.wait();
        let front = world.terminal.front().expect("the terminal in front");
        assert_eq!(front.soldier.as_deref(), Some("general"), "{mistake}");
        assert_eq!(chain(&world), ["general"], "{mistake}");
        assert_eq!(world.agents().len(), 1, "{mistake}");
    }
}

/// The user runs the command alone twice, the second time during the opening.
#[track_caller]
fn second_call_waits(world: &World, opening: &HeldOpening) -> [UserRun; 2] {
    let first = world.command(&[]).start();
    opening.wait_until_it_starts();
    let mut second = world.command(&[]).start();
    never_within(A_MOMENT, "the end of the second call", || {
        (!second.runs()).then_some(())
    });
    [first, second]
}

/// No profile knows the terminal of this general.
#[track_caller]
fn general_out_of_reach_is_no_mistake() {
    let world = World::new();
    let terminal = world.in_terminal(&["agents-army"]);
    let general = world.agent_on(&terminal);
    assert_eq!(general.soldier(), Some("general"));
    world.wait_for_soldier("general", "state", "idle");
    let _ = world.user(&[]).ends_with(1);
    assert!(general.runs());
    assert_eq!(chain(&world), ["general"]);
    assert_eq!(world.agents().len(), 1);
}

const CONFIG: &str = "~/.config/agents-army/config.toml";
const RULE: &str = "~/.config/agents-army/rules/mine.toml";
/// A file, a mistake in it, and the key of the mistake.
const MISTAKES: [(&str, &str, &str); 5] = [
    (
        CONFIG,
        "[places]\nterminal = \"nowhere\"\n",
        "places.terminal",
    ),
    (
        CONFIG,
        "[places]\ndesktop = \"nowhere\"\n",
        "places.desktop",
    ),
    (CONFIG, "[places]\nterminal = 5\n", "places.terminal"),
    (CONFIG, "[run]\njobs = \"many\"\n", "run.jobs"),
    (
        RULE,
        "[mine]\nrank = [\"worker\"]\ntext = \"Rest.\"\n",
        "rank",
    ),
];
const BOTH_PROFILES: &str = "[places]\nterminal = \"lark\"\ndesktop = \"roost\"\n";
const BROKEN_PROFILES: [(&str, &str); 2] = [
    (
        "~/.config/agents-army/terminals/lark.toml",
        "[actions]\nlist = [\"lark\", \"list\"]\nfocus = 5\n",
    ),
    (
        "~/.config/agents-army/desktops/roost.toml",
        "[actions]\nfocus = 5\n",
    ),
];

/// A soldier that nobody can show still fits.
// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn hidden_soldier_is_reused() {
    let world = World::new();
    world.configure(BOTH_PROFILES);
    let shop = world.project("shop");
    let worker = world.open("worker-swan", "worker", &shop.dir);
    for (profile, mistake) in BROKEN_PROFILES {
        let right = world.read(profile);
        world.write(profile, mistake);
        let name = Path::new(profile).file_stem().unwrap().to_str().unwrap();
        let output = world.user_in(&shop.dir, &["open", "worker"]).ends_with(1);
        let _ = output.says("worker-swan").error_says(name);
        assert_eq!(chain(&world), ["worker-swan"]);
        assert_eq!(world.agents().len(), 1);
        assert_eq!(worker.turns(), 1);
        world.write(profile, &right);
    }
}

/// The general ended and did not retire, so the command alone resumes it.
#[track_caller]
fn general_that_ended_comes_back(world: &World, general: &Agent) {
    general.start_turn("The word is heron.");
    general.end_turn();
    let end = || {
        world.terminal.tab_of("general").close();
        world.wait_for_soldier("general", "state", "ended");
    };
    end();
    let _ = world
        .user(&["open", "general"])
        .says("agents-army resume general");
    assert!(world.agents().is_empty());
    assert_eq!(chain(world), ["general"]);

    let _ = world.user(&[]).ok();
    assert_eq!(chain(world), ["general"]);
    let back = world.agent("general");
    assert_eq!(back.conversation(), general.conversation());
    assert!(knows(&back, "The word is heron."));
    assert_eq!(world.agents().len(), 1);

    // With `--new`, a fresh one gets the name and the soldiers of the ended one.
    let shop = world.project("shop");
    let _ = world.open_under(&back, "captain-shop", "captain", &shop.dir);
    let before = chain(world);
    end();
    let output = world.user(&["open", "general", "--new"]).ok();
    assert!(has_line(&output, "moved=captain-shop"), "{output}");
    assert_eq!(chain(world), before);
    let fresh = world.agent("general");
    assert_ne!(fresh.conversation(), general.conversation());
    assert!(!knows(&fresh, "The word is heron."));
    assert_eq!(world.soldier("captain-shop")["superior"], "general");
}

fn has_line(output: &Output, line: &str) -> bool {
    output.stdout.lines().any(|own| own == line)
}

/// The agent of a soldier ends, and the soldier does not retire.
#[track_caller]
fn end_without_a_retirement(world: &World, name: &str) {
    world.agent(name).end();
    world.wait_for_soldier(name, "state", "ended");
}

/// An ended soldier that fits comes back with its old conversation.
// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
#[ignore = "A soldier that fits is used before a new one opens: needs the return of an ended soldier and `agents-army retire`"]
fn ended_captain_comes_back() {
    an_ended_captain_fits();
}

/// A captain that ended and did not retire fits as an idle one.
#[track_caller]
fn an_ended_captain_fits() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let of_the_user = |words: &[&str], brief: &str| {
        let open = [&["open", "captain"], words].concat();
        let call = world.command(&open).dir(&shop.dir);
        call.stdin(brief).run()
    };
    let before = chain(&world);
    let is_back = |case: &str| {
        assert_eq!(chain(&world), before, "{case}");
        let back = world.agent("captain-shop");
        assert_eq!(back.conversation(), captain.conversation(), "{case}");
        assert_eq!(world.soldier("captain-shop")["superior"], "general");
    };

    end_without_a_retirement(&world, "captain-shop");
    let output = of_the_user(&[], "").ok();
    let together = |line: &str| line.contains("captain-shop") && line.contains("general");
    assert!(output.stdout.lines().any(together), "{output}");
    for line in ["name=captain-shop", "superior=general"] {
        assert!(has_line(&output, line), "no `{line}` in {output}");
    }
    is_back("with no brief");

    // The soldier comes back, and nobody gets the brief.
    end_without_a_retirement(&world, "captain-shop");
    let brief = BRIEF.replace("Do the work.", "Mow the lawn.");
    let output = of_the_user(&["--brief", "-"], &brief);
    let _ = output.refused().error_says("captain-shop");
    is_back("with a brief");
    let first = world.agent("captain-shop").first_message();
    assert!(!first.contains("Mow the lawn."), "{first}");

    // It does not fit another superior, and keeps its name and its record.
    end_without_a_retirement(&world, "captain-shop");
    let words = ["--superior", "user"];
    let second = opened(&world, || of_the_user(&words, ""));
    assert_eq!(second, "captain-shop-2");
    assert_eq!(world.soldier("captain-shop")["state"], "ended");

    // Two of them fit, so the program chooses none.
    end_without_a_retirement(&world, "captain-shop-2");
    let both = chain(&world);
    for words in [&[][..], &["--new"]] {
        let output = of_the_user(words, "").refused();
        for name in ["captain-shop", "captain-shop-2"] {
            let mut lines = output.stderr.lines().chain(output.stdout.lines());
            let named = |line: &str| line.split_whitespace().any(|word| is_name(word, name));
            assert!(lines.any(named), "no `{name}` in {output}");
        }
        assert_eq!(chain(&world), both);
        assert_eq!(world.soldier("captain-shop")["state"], "ended");
    }

    // A fresh one takes the place of the ended one.
    let _ = world.user(&["retire", "captain-shop-2", "--now"]).ok();
    let output = of_the_user(&["--new"], "").ok();
    for line in [
        "name=captain-shop",
        "superior=general",
        "moved=worker-login",
    ] {
        assert!(has_line(&output, line), "no `{line}` in {output}");
    }
    assert_eq!(chain(&world), before);
    let fresh = world.agent("captain-shop");
    assert_ne!(fresh.conversation(), captain.conversation());
    assert_eq!(world.soldier("captain-shop")["superior"], "general");
    assert_eq!(world.soldier("worker-login")["superior"], "captain-shop");
}

/// Whether a word is this name, with or without the signs around it.
fn is_name(word: &str, name: &str) -> bool {
    word.trim_matches(|sign: char| !sign.is_ascii_alphanumeric()) == name
}

/// Nothing tells two ended workers of one folder apart, so none gets a brief.
// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
#[ignore = "A soldier that fits is used before a new one opens: needs the return of an ended soldier"]
fn ended_worker_comes_back_with_no_brief() {
    an_ended_worker_fits_with_no_brief();
}

/// A worker that ended fits only a call with no brief.
#[track_caller]
fn an_ended_worker_fits_with_no_brief() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-wren", "worker", &login);
    end_without_a_retirement(&world, "worker-wren");
    let before = chain(&world);
    let _ = world.user_in(&shop.dir, &["open", "worker"]).ok();
    assert_eq!(chain(&world), before);
    let back = world.agent("worker-wren");
    assert_eq!(back.conversation(), worker.conversation());

    end_without_a_retirement(&world, "worker-wren");
    let folder = login.display().to_string();
    let words = ["open", "worker", &folder, "--brief", "-"];
    let new = opened(&world, || {
        let output = captain.run_with_stdin(&words, BRIEF).ok();
        let resume = "agents-army resume worker-wren";
        let mut lines = output.stdout.lines().chain(output.stderr.lines());
        let named = lines.any(|line| line.contains(resume));
        assert!(named, "no `{resume}` in {output}");
        output
    });
    assert_eq!(world.soldier("worker-wren")["state"], "ended");

    // A live one fits first, and `--new` archives nothing.
    let before = chain(&world);
    let output = world.user_in(&login, &["open", "worker"]).ok();
    let _ = output.says(&new);
    assert_eq!(chain(&world), before);
    let _ = opened(&world, || {
        world.user_in(&login, &["open", "worker", "--new"])
    });
    assert_eq!(world.soldier("worker-wren")["state"], "ended");

    for name in chain(&world) {
        if name.starts_with("worker-") && name != "worker-wren" {
            end_without_a_retirement(&world, &name);
        }
    }
    let before = chain(&world);
    let output = world.user_in(&login, &["open", "worker"]).refused();
    let _ = output.error_says("worker-wren").error_says(&new);
    assert_eq!(chain(&world), before);
    assert_eq!(world.agents().len(), 1);
}

/// An aide fits by its scope, also after it ended.
// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
#[ignore = "A soldier that fits is used before a new one opens: needs the return of an ended soldier and `agents-army retire`"]
fn ended_aide_comes_back() {
    an_ended_aide_fits();
}

/// An aide that ended fits a call with its scope.
#[track_caller]
fn an_ended_aide_fits() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let of_the_general = |scope: &str| {
        let words = ["open", "aide", "--scope", scope, "--brief", "-"];
        general.run_with_stdin(&words, BRIEF)
    };
    let name = opened(&world, || of_the_general("Release plan"));
    let aide = world.agent(&name);
    end_without_a_retirement(&world, &name);
    let before = chain(&world);
    let _ = of_the_general("release PLAN").refused().error_says(&name);
    assert_eq!(chain(&world), before);
    assert_eq!(world.agent(&name).conversation(), aide.conversation());

    // For a soldier, another scope is another aide, also with the same name.
    end_without_a_retirement(&world, &name);
    let other = opened(&world, || of_the_general("release-plan!"));
    assert_eq!(other, format!("{name}-2"));
    let _ = world.user(&["retire", &other, "--now"]).ok();
    let words = ["open", "aide", "--scope", "Release plan", "--new"];
    let _ = world.user(&words).ok();
    assert_eq!(chain(&world), before);
    assert_ne!(world.agent(&name).conversation(), aide.conversation());
}

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn an_opening_shows_a_soldier_that_fits() {
    let world = World::new();
    let _ = openings_show_a_soldier_that_fits(&world);
}

#[track_caller]
fn openings_show_a_soldier_that_fits(world: &World) -> (Project, Agent) {
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let cart = shop.worktree("cart");
    let hill = shop.worktree("hill");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "idle-worker", "worker", &login);
    let folder = login.display().to_string();
    let open = ["open", "worker", &folder, "--brief", "-"];
    let before = chain(world);

    // Nobody gets the brief of this call, so it ends as refused.
    let _ = captain
        .run_with_stdin(&open, BRIEF)
        .refused()
        .error_says("idle-worker");
    let _ = captain.run(&open[..3]).refused();
    assert_eq!(chain(world), before);
    assert_eq!(world.agents().len(), 2);
    assert_eq!(worker.turns(), 1);

    // Another folder, another superior, and a worker in a turn do not fit.
    let folder_of_cart = cart.display().to_string();
    let open_cart = ["open", "worker", &folder_of_cart, "--brief", "-"];
    let _ = opened(world, || captain.run_with_stdin(&open_cart, BRIEF));
    let of_the_user = opened(world, || world.user_in(&hill, &["open", "worker", "--new"]));
    let folder_of_hill = hill.display().to_string();
    let open_hill = ["open", "worker", &folder_of_hill, "--brief", "-"];
    let _ = opened(world, || captain.run_with_stdin(&open_hill, BRIEF));
    worker.start_turn("Look at one more thing.");
    world.wait_for_soldier("idle-worker", "state", "working");
    let _ = opened(world, || captain.run_with_stdin(&open, BRIEF));
    worker.end_turn();

    // The option opens a new one.
    let mut new = open.to_vec();
    new.push("--new");
    let _ = opened(world, || captain.run_with_stdin(&new, BRIEF));
    // For the user, a worker fits with each superior, and one of them shows.
    let before = chain(world);
    let output = world.user_in(&hill, &["open", "worker", "--superior", "user"]);
    let output = output.ok();
    let shown = |name: &&String| output.stdout.contains(*name) && *name != "captain-shop";
    assert!(before.iter().any(|name| shown(&name)), "{output}");
    assert!(before.contains(&of_the_user));
    assert_eq!(chain(world), before);

    // An aide fits by its scope.
    let aide = ["open", "aide", "--scope", "login", "--brief", "-"];
    let name = opened(world, || captain.run_with_stdin(&aide, BRIEF));
    let before = chain(world);
    let _ = captain
        .run_with_stdin(&aide, BRIEF)
        .refused()
        .error_says(&name);
    assert_eq!(chain(world), before);
    (shop, captain)
}

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
#[ignore = "A soldier that fits is used before a new one opens: needs `agents-army task start`, the return of an ended soldier, and `agents-army retire`"]
fn fitting_soldier_is_reused() {
    let world = World::new();
    let (shop, captain) = openings_show_a_soldier_that_fits(&world);
    // A task with no track gets a new worker, also beside one that fits.
    let _ = world.open_under(&captain, "free-worker", "worker", &shop.dir);
    add_task(&captain, "add-door");
    let of_the_task = opened(&world, || captain.run(&["task", "start", "add-door"]));
    assert_eq!(of_the_task, "worker-add-door");
    drop(world);
    an_ended_captain_fits();
    an_ended_worker_fits_with_no_brief();
    an_ended_aide_fits();
}

/// The user names the general, and the captain stands below its colonel.
// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn captain_below_a_colonel_fits() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let colonel = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let _ = world.open_under(&colonel, "captain-shop", "captain", &shop.dir);
    let before = chain(&world);
    let folder = shop.dir.display().to_string();
    for superior in ["general", "colonel-move"] {
        let words = ["open", "captain", &folder, "--superior", superior];
        let _ = world.user(&words).ok().says("captain-shop");
        assert_eq!(chain(&world), before, "with {superior}");
    }
}

/// Two forms of one scope give one name. They are one scope for the user, and
/// for a soldier only when the case alone differs.
// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn scope_finds_its_aide() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    for (rank, name) in [
        ("aide", "aide-release-plan"),
        ("colonel", "colonel-release-plan"),
    ] {
        let of_the_general = |scope: &str| {
            let words = ["open", rank, "--scope", scope, "--brief", "-"];
            general.run_with_stdin(&words, BRIEF)
        };
        assert_eq!(opened(&world, || of_the_general("Release plan")), name);
        let before = chain(&world);
        let _ = of_the_general("release PLAN").refused().error_says(name);
        for scope in ["Release plan", "release PLAN", "release-plan!"] {
            let _ = world
                .user(&["open", rank, "--scope", scope])
                .ok()
                .says(name);
            assert_eq!(chain(&world), before, "with the scope {scope}");
        }
        let _ = opened(&world, || of_the_general("release-plan!"));
    }
}

/// The user names no superior, so each worker and each lieutenant of the project
/// fits. Of several ones, the program takes one.
// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn any_worker_of_the_project_fits_for_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let cart = shop.worktree("cart");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let shows = |rank: &str, dir: &Path, name: &str| {
        world.desktop.focus_the_browser();
        let before = chain(&world);
        let _ = world.user_in(dir, &["open", rank]).ok().says(name);
        assert_eq!(chain(&world), before);
        let front = world.terminal.front().expect("the terminal in front");
        assert_eq!(front.soldier.as_deref(), Some(name));
    };
    // No name tells the order of the starts.
    let first = world.open_under(&captain, "worker-swan", "worker", &login);
    for dir in [&login, &shop.dir, &cart] {
        shows("worker", dir, "worker-swan");
    }
    // It fits with another superior than the one that the user names, too.
    let words = ["open", "worker", "--superior", "user"];
    let before = chain(&world);
    let _ = world.user_in(&cart, &words).ok().says("worker-swan");
    assert_eq!(chain(&world), before);
    let _ = world.open_under(&captain, "lieutenant-shop", "lieutenant", &login);
    shows("lieutenant", &cart, "lieutenant-shop");
    // It fits in a turn too, because the user asks for it.
    first.start_turn("Look at the form.");
    world.wait_for_soldier("worker-swan", "state", "working");
    shows("worker", &shop.dir, "worker-swan");
    assert_eq!(first.doing(), Doing::Working);
    first.end_turn();
    world.wait_for_soldier("worker-swan", "state", "idle");
    let _ = world.open("worker-heron", "worker", &cart);
    let before = chain(&world);
    for dir in [&shop.dir, &login, &cart] {
        let output = world.user_in(dir, &["open", "worker"]).ok();
        let one = ["worker-swan", "worker-heron"].map(|name| output.stdout.contains(name));
        assert!(one[0] != one[1], "{output}");
        assert_eq!(chain(&world), before);
    }

    // Another project has no such worker.
    let blog = world.project("blog");
    let _ = opened(&world, || world.user_in(&blog.dir, &["open", "worker"]));
}

// VERIFIES soldiers:unknown-soldier-is-offered-first
#[test]
fn unknown_soldier_is_offered_first() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = by_hand(&world, &shop.dir);
    let name = world.unknown_soldier(&shop.dir);

    let output = world.user_in(&shop.dir, &["open"]).refused();
    let lines: Vec<&str> = output
        .stderr
        .lines()
        .filter(|line| line.contains("agents-army adopt"))
        .collect();
    assert_eq!(lines.len(), 1, "{output}");
    assert!(lines[0].contains(&name), "{output}");
    assert!(chain(&world).is_empty());
    assert_eq!(world.agents().len(), 1);
    assert!(agent.runs());
    for rank in ["lieutenant", "worker"] {
        let output = world.user_in(&shop.dir, &["open", rank]).refused();
        let mut lines = output.stderr.lines();
        let line = lines.any(|line| line.contains("agents-army adopt") && line.contains(&name));
        assert!(line, "{output}");
        assert!(chain(&world).is_empty());
    }

    let new = opened(&world, || world.user_in(&shop.dir, &["open", "--new"]));
    assert_eq!(new, "captain-shop");
    // A soldier that fits comes before an agent outside the chain.
    let output = world.user_in(&shop.dir, &["open"]).ok();
    let _ = output.says("captain-shop").never_says("agents-army adopt");
    assert_eq!(chain(&world), ["captain-shop"]);
    process_tells_the_agent(&world);
    shipped_profile_knows_its_process(&world);
}

/// claude-session becomes the process of Claude Code, so its shipped profile
/// names each program that this can be.
#[track_caller]
fn shipped_profile_knows_its_process(world: &World) {
    // Without this file of the user, each profile of the two is a shipped one.
    fs::remove_file(world.path("~/.config/agents-army/agents/claude.toml")).unwrap();
    world.configure("");
    let version = world.install_agent_at("claude", "~/.local/share/claude/versions/2.1.4");
    let from_npm = world.install_agent_at("claude", "~/tools/claude.exe");
    a_soldier_of_the_wrapper_has(world, "installed", &version, "claude-session");
    // The profile of Claude Code alone fits this one too, and only the
    // conversation tells them apart.
    a_soldier_of_the_wrapper_has(world, "from-npm", &from_npm, "claude-session");

    // A profile of the user that finds the conversation too. Now two of the three
    // count, and the program chooses none, with an entry of the list and without.
    let own = AgentProfile::new("magpie").process(&[
        "claude",
        "claude.exe",
        "~/.local/share/claude/versions/*",
    ]);
    world.install_disabled_agent(&own);
    let files = "~/.local/state/claude-session/accounts/*/config/projects/*/{conversation}.jsonl";
    let text = own.toml();
    let same_files = text.replace("~/.magpie/sessions/{conversation}.jsonl", files);
    assert_ne!(same_files, text);
    world.write("~/.config/agents-army/agents/magpie.toml", &same_files);
    world.configure("[agents]\ndefault = \"claude\"\n");
    a_soldier_of_the_wrapper_has(world, "no-entry", &from_npm, "unknown");
    world.enable_agent("magpie", &["magpie"], "magpie");
    a_soldier_of_the_wrapper_has(world, "an-entry", &from_npm, "unknown");
}

/// The user starts a soldier of claude-session by hand. When its conversation
/// exists, the list gives it the expected agent, and keeps it.
#[track_caller]
fn a_soldier_of_the_wrapper_has(world: &World, project: &str, program: &Path, expected: &str) {
    let conversations = "~/.local/state/claude-session/accounts/me/config/projects";
    let dir = world.project(project).dir;
    let tab = world.in_lark(&dir, &[&program.to_string_lossy()]);
    let agent = world.agent_on(tab.main());
    agent.wait_until_idle();
    let file = format!("{conversations}/{project}/{}.jsonl", agent.conversation());
    world.write(&file, "{}\n");
    agent.start_turn("Hello.");
    agent.end_turn();
    wait_for(&format!("agent `{expected}` in `{project}`"), || {
        (unknown_agent(world, &dir) == expected).then_some(())
    });
    agent.start_turn("Go on.");
    agent.end_turn();
    assert_eq!(unknown_agent(world, &dir), expected);
}

/// The agent of the one soldier with no rank in a folder.
#[track_caller]
fn unknown_agent(world: &World, dir: &Path) -> String {
    let name = world.unknown_soldier(dir);
    let agent = world.soldier(&name)["agent"].clone();
    agent.as_str().unwrap().to_owned()
}

/// `process` tells which programs of the user are an agent. No agent here sends
/// an event, so only its process shows.
#[track_caller]
fn process_tells_the_agent(world: &World) {
    let install = |name: &str, process: &[&str]| {
        let profile = AgentProfile::new(name).without_its_settings();
        world.install_agent(&profile.process(process));
    };
    let start = |program: &str, dir: &Path| {
        let agent = world.agent_on(world.in_lark(dir, &[program]).main());
        agent.wait_until_idle();
    };
    let blog = world.project("blog");
    // No path of these two fits: the program of `heron` is in another folder,
    // and one `*` stands for one name.
    install("heron", &["/opt/heron", "~/.local/share/heron/*"]);
    start("heron", &blog.dir);
    let deeper = "~/.local/share/heron/versions/2.1.4";
    let deeper = world.install_agent_at("heron", deeper);
    start(&deeper.to_string_lossy(), &blog.dir);
    // The name of this file tells nothing, and only its whole path fits.
    install("robin", &["robin", "~/.local/share/robin/v*s/*"]);
    let version = world.install_agent_at("robin", "~/.local/share/robin/versions/2.1.4");
    start(&version.to_string_lossy(), &blog.dir);
    // These two are scripts, so the program is `node`. One script fits with its
    // name, and the other one with its whole path.
    install("wren", &["wren"]);
    install("jay", &["~/tools/*.js"]);
    for (name, path) in [("wren", "~/tools/wren"), ("jay", "~/tools/start.js")] {
        let script = world.install_agent_script(name, path);
        start(&script.to_string_lossy(), &blog.dir);
    }

    let agents = || {
        let soldiers = world.soldiers().into_iter();
        let here = soldiers.filter(|soldier| soldier["dir"] == *blog.dir.to_string_lossy());
        let mut agents: Vec<(String, String)> = here
            .map(|soldier| {
                let text = |field: &str| soldier[field].as_str().unwrap().to_owned();
                (text("agent"), text("name"))
            })
            .collect();
        agents.sort();
        agents
    };
    let agents = wait_for("three agents that run by hand", || {
        Some(agents()).filter(|agents| agents.len() >= 3)
    });
    let found: Vec<&str> = agents.iter().map(|(agent, _)| agent.as_str()).collect();
    assert_eq!(found, ["jay", "robin", "wren"]);
    let output = world.user_in(&blog.dir, &["open"]).refused();
    let lines = output.stderr.lines();
    let lines: Vec<&str> = lines
        .filter(|line| line.contains("agents-army adopt"))
        .collect();
    assert_eq!(lines.len(), 3, "{output}");
    for (_, name) in &agents {
        assert!(lines.iter().any(|line| line.contains(name)), "{output}");
    }

    // Three profiles fit one process, and no conversation tells them apart. So
    // the agent is unknown, also where one of them is the default.
    for name in ["swift", "finch", "tern"] {
        let profile = AgentProfile::new(name).without("conversation");
        world.install_agent(&profile.without_its_settings().process(&["swift"]));
    }
    for default in ["tern", "claude"] {
        world.configure(&format!("[agents]\ndefault = \"{default}\"\n"));
        let dir = world.project(&format!("of-{default}")).dir;
        start("swift", &dir);
        assert_eq!(unknown_agent(world, &dir), "unknown", "with {default}");
        // The program takes none of the three by itself.
        let output = world.user_in(&dir, &["open"]).refused();
        for id in ["swift", "finch", "tern"] {
            let option = format!("--agent {id}");
            let mut lines = output.stderr.lines();
            let line = lines.any(|line| line.contains("adopt") && line.contains(&option));
            assert!(line, "no line with `{option}` in {output}");
        }
    }

    // No entry has one of these two profiles.
    for name in ["crane", "brant"] {
        let profile = AgentProfile::new(name).without("conversation");
        let profile = profile.without_its_settings().process(&["crane"]);
        world.install_disabled_agent(&profile);
    }
    let dir = world.project("of-brant").dir;
    start("crane", &dir);
    assert_eq!(unknown_agent(world, &dir), "unknown");
    let output = world.user_in(&dir, &["open"]).refused();
    let _ = output
        .error_says("brant")
        .error_says("agents.list")
        .never_says("agents-army adopt");
}

/// The agent shows the name of its soldier, so that the user can tell the soldiers
/// apart.
#[track_caller]
fn the_agent_gets_the_name() {
    let world = World::new();
    let shop = world.project("shop");
    let has_the_name = |agent: &str, name: &str| {
        let words = words_of_the_start(&world);
        assert_eq!(
            value_of(&words, "--name"),
            Some(name),
            "`{agent}`: {words:?}"
        );
    };
    for agent in ["claude", "claude-session", "pi"] {
        install_shipped(&world, agent);
        let words = ["open", "worker", "--new", "--name", "painter", "--agent"];
        let words = [&words[..], &[agent]].concat();
        // The agent ends at once, so no soldier stays.
        let _ = world.user_in(&shop.dir, &words).refused();
        has_the_name(agent, "painter");
        let words = [&["agents-army"], &words[..], &["--here"]].concat();
        let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
        let _ = terminal.wait_for_the_end();
        has_the_name(agent, "painter");
        world.write("~/stays", "");
        let words = ["open", "worker", "--new", "--name", "builder", "--agent"];
        let words = [&words[..], &[agent]].concat();
        let _ = world.user_in(&shop.dir, &words).ok();
        has_the_name(agent, "builder");
        fs::remove_file(world.path("~/stays")).unwrap();
        world.wait_for_soldier("builder", "state", "ended");
        let _ = world.user(&["resume", "builder"]).refused();
        has_the_name(agent, "builder");
        let _ = world.user(&["retire", "builder", "--now"]).ok();
    }
}

// VERIFIES soldiers:soldier-has-its-own-name
#[test]
#[ignore = "Each soldier has one name of its own: needs `agents-army task start`, `agents-army task show`, `agents-army retire`, `agents-army resume`, `agents-army prune`, `agents-army adopt`, `agents-army promote`, and the failure of an opening whose agent ends at once"]
fn soldier_has_its_own_name() {
    the_agent_gets_the_name();
    let world = World::new();
    let shop = world.project("shop");
    let other = world.project_at("~/Work/shop");
    let first = opened(&world, || world.user_in(&shop.dir, &["open", "captain"]));
    assert_eq!(first, "captain-shop");
    let second = opened(&world, || world.user_in(&other.dir, &["open", "captain"]));
    assert_eq!(second, "captain-shop-2");

    let captain = world.agent("captain-shop");
    add_task(&captain, "add-login");
    let of_a_task = opened(&world, || captain.run(&["task", "start", "add-login"]));
    assert_eq!(of_a_task, "worker-add-login");
    let aide = ["open", "aide", "--scope", "login", "--brief", "-"];
    let of_a_scope = opened(&world, || captain.run_with_stdin(&aide, BRIEF));
    assert_eq!(of_a_scope, "aide-captain-shop-login");

    let before = chain(&world);
    let long = "a".repeat(65);
    for name in [
        "Shop", "my_shop", "my shop", "my--shop", "-shop", "shop-", "", &long,
    ] {
        let words = ["open", "worker", "--new", "--name", name];
        let _ = world.user_in(&shop.dir, &words).ends_with(2);
        assert_eq!(chain(&world), before, "after the name `{name}`");
    }
    // These have the form of a name, and only the general can take the last one.
    world.wait_for_soldier("worker-add-login", "state", "idle");
    let wiki = world.project("wiki");
    let by_hand = by_hand(&world, &wiki.dir);
    let unknown = world.unknown_soldier(&wiki.dir);
    for name in [
        "user",
        "agents-army",
        "list",
        "show",
        "wait",
        "colonel",
        "captain",
        "lieutenant",
        "aide",
        "worker",
        "general",
    ] {
        let words = ["open", "worker", "--new", "--name", name];
        let _ = world.user_in(&shop.dir, &words).ends_with(2);
        let words = ["promote", "worker-add-login", "lieutenant", "--name", name];
        let _ = world.user(&words).ends_with(2);
        let words = ["adopt", &unknown, "worker", "--name", name];
        let _ = world.user(&words).ends_with(2);
        assert_eq!(chain(&world), before, "after the name `{name}`");
    }
    assert!(by_hand.runs());
    let general = opened(&world, || world.user_in(&shop.dir, &["open", "general"]));
    assert_eq!(general, "general");
    let longest = "a".repeat(64);
    let words = ["open", "worker", "--new", "--name", &longest];
    assert_eq!(opened(&world, || world.user_in(&shop.dir, &words)), longest);
    let words = ["open", "worker", "--new", "--name", "1-shop"];
    assert_eq!(
        opened(&world, || world.user_in(&shop.dir, &words)),
        "1-shop"
    );

    // A name in use never stands for two soldiers, also when the agent ended.
    let before = chain(&world);
    for case in ["running", "ended"] {
        for words in [
            &["open", "worker", "--new"][..],
            &["promote", "worker-add-login", "lieutenant"],
            &["adopt", &unknown, "worker"],
        ] {
            let words = [words, &["--name", "1-shop"]].concat();
            let output = world.user_in(&shop.dir, &words).refused();
            let _ = output.error_says("1-shop");
            assert_eq!(chain(&world), before, "after {words:?}, {case}");
        }
        if case == "running" {
            end_without_a_retirement(&world, "1-shop");
        }
    }
    assert!(by_hand.runs());
    name_is_in_use_until_the_retirement(&world);
    agent_outside_the_chain_has_a_name(&world);
    name_comes_from_the_folder_or_the_scope();
    name_of_a_task_can_be_too_long();
}

/// The part from a folder or a scope is small and plain Latin, and has at most
/// 40 characters.
#[track_caller]
fn name_comes_from_the_folder_or_the_scope() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let plain = world.project("Configuração_").dir;
    let street = world.project("Straße  N--7").dir;
    let cyrillic = world.project("Проект").dir;
    // The transcription leaves this letter out.
    let silent = world.project("aьb").dir;
    // The cut ends at a dash.
    let long = world.project(&format!("{}-{}", "a".repeat(39), "b".repeat(9)));
    let cut = format!("worker-{}", "a".repeat(39));
    for (dir, name) in [
        (&login, "worker-shop-login"),
        (&plain, "worker-configuracao"),
        (&street, "worker-strasse-n-7"),
        (&cyrillic, "worker-proekt"),
        (&silent, "worker-ab"),
        (&long.dir, &cut),
    ] {
        let words = ["open", "worker", "--new"];
        assert_eq!(opened(&world, || world.user_in(dir, &words)), name);
    }

    let captain = world.open(&"c".repeat(64), "captain", &shop.dir);
    let before = chain(&world);
    let nameless = world.project("___").dir;
    let output = world.user_in(&nameless, &["open", "worker"]);
    let _ = output.refused().error_says("--name");
    let aide = |scope: &str| {
        let words = ["open", "aide", "--scope", scope, "--brief", "-"];
        captain.run_with_stdin(&words, BRIEF)
    };
    let _ = aide("login").refused().error_says("--name");
    let _ = aide("?!").ends_with(2);
    assert_eq!(chain(&world), before);
    let words = ["open", "worker", "--name", "nameless"];
    let name = opened(&world, || world.user_in(&nameless, &words));
    assert_eq!(name, "nameless");
}

/// A start of a task takes no name, so the id of the task must fit.
#[track_caller]
fn name_of_a_task_can_be_too_long() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let ids = [57, 58].map(|length| "t".repeat(length));
    for id in &ids {
        add_task(&captain, id);
    }
    let shown = || {
        captain
            .run(&["task", "show", &ids[1], "--json"])
            .ok()
            .json()
    };
    let before = shown();
    for (words, longest) in [
        (&["task", "start", &ids[1]][..], "57"),
        (&["task", "start", &ids[1], "--rank", "lieutenant"], "53"),
    ] {
        let output = captain.run(words).refused();
        let _ = output.error_says(&ids[1]).error_says(longest);
        assert_eq!(shown(), before);
        assert_eq!(chain(&world), ["captain-shop"]);
    }
    let name = opened(&world, || captain.run(&["task", "start", &ids[0]]));
    assert_eq!(name, format!("worker-{}", ids[0]));
}

/// The user starts each of these agents by hand.
#[track_caller]
fn agent_outside_the_chain_has_a_name(world: &World) {
    let barn = world.project("barn");
    let hay = barn.worktree("hay");
    let notes = world.path("~/notes");
    fs::create_dir_all(&notes).unwrap();
    // A worktree has the name of its main checkout.
    for (dir, name) in [
        (&hay, "agent-barn"),
        (&barn.dir, "agent-barn-2"),
        (&notes, "agent-notes"),
    ] {
        let agent = by_hand(world, dir);
        assert_eq!(world.unknown_soldier(dir), name);
        assert!(agent.runs());
    }
    assert_eq!(world.unknown_soldier(&hay), "agent-barn");
}

#[track_caller]
fn name_is_in_use_until_the_retirement(world: &World) {
    let farm = world.project("farm");
    let open = || {
        opened(world, || {
            world.user_in(&farm.dir, &["open", "worker", "--new"])
        })
    };
    assert_eq!(open(), "worker-farm");
    assert_eq!(open(), "worker-farm-2");
    let _ = world.user(&["retire", "worker-farm", "--now"]).ok();
    assert_eq!(open(), "worker-farm");
    // An ended soldier keeps its name until it goes to the archive.
    end_without_a_retirement(world, "worker-farm");
    assert_eq!(open(), "worker-farm-3");
    let _ = world.user(&["prune"]).ok();
    assert_eq!(open(), "worker-farm");
}

/// A clone of a project at `~/Projects/<name>`, with its git folder at another
/// place.
#[track_caller]
fn with_a_separate_git_folder(world: &World, of: &Project, name: &str, git: &str) -> PathBuf {
    let checkout = world.path(&format!("~/Projects/{name}"));
    let git = world.path(git);
    fs::create_dir_all(git.parent().unwrap()).unwrap();
    let option = format!("--separate-git-dir={}", git.display());
    let folder = checkout.display().to_string();
    of.git(&["clone", "--quiet", &option, ".", &folder]);
    checkout
}

/// The program makes no folder that the configuration names.
#[track_caller]
fn a_missing_home_opens_nothing(world: &World, dir: &Path) {
    let missing = world.path("~/Later").display().to_string();
    world.configure(&format!("[general]\nhome = \"{missing}\"\n"));
    let before = (chain(world), world.terminal.tabs().len());
    for rank in ["colonel", "aide"] {
        let words = ["open", rank, "--new", "--scope", "late"];
        let _ = world.user_in(dir, &words).ends_with(78);
        assert_eq!((chain(world), world.terminal.tabs().len()), before);
    }
    assert!(!Path::new(&missing).exists());
    let _ = world
        .user(&["doctor", "config"])
        .failed()
        .says("general.home")
        .says(&missing);
    // A soldier with another home still opens.
    let _ = world.open("worker-far", "worker", dir);
    world.configure("");
}

// VERIFIES soldiers:soldier-works-at-its-home
#[test]
fn soldier_works_at_its_home() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");

    let words = ["open", "captain", "--name", "captain-shop"];
    let output = world.user_in(&login, &words).ok();
    let captain = world.agent("captain-shop");
    assert_eq!(captain.dir(), shop.dir);
    let without_the_worktree = output.text().replace("shop@login", "");
    assert!(without_the_worktree.contains("Projects/shop"), "{output}");

    let aide = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    assert_eq!(aide.dir(), shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &login);
    assert_eq!(worker.dir(), login);
    let given = world.open_under(&captain, "lieutenant-login", "lieutenant", &login);
    assert_eq!(given.dir(), login);
    let main = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    assert_eq!(main.dir(), shop.dir);

    // The home and the name follow the checkout, and not the git folder.
    let apart = with_a_separate_git_folder(&world, &shop, "apart", "~/store/vault.git");
    let of_apart = opened(&world, || world.user_in(&apart, &["open", "captain"]));
    assert_eq!(of_apart, "captain-apart");
    assert_eq!(world.agent("captain-apart").dir(), apart);

    // The home of the general has a default, and a key.
    let home = world.path("~/.local/share/agents-army/home");
    let general = world.open("general", "general", &login);
    assert_eq!(general.dir(), home);
    let own = world.path("~/Notes");
    fs::create_dir_all(&own).unwrap();
    world.configure(&format!("[general]\nhome = \"{}\"\n", own.display()));
    let colonel = world.open("colonel-move", "colonel", &login);
    assert_eq!(colonel.dir(), own);
    let aide = world.open("aide-news", "aide", &login);
    assert_eq!(aide.dir(), own);
    // The user gives them no folder, and a folder of a soldier changes nothing.
    let folder = login.display().to_string();
    let before = chain(&world);
    for rank in ["general", "colonel", "aide"] {
        let words = ["open", rank, &folder, "--scope", "far", "--new"];
        let words = if rank == "general" {
            &words[..3]
        } else {
            &words
        };
        let _ = world.user(words).ends_with(2);
        assert_eq!(chain(&world), before, "after a {rank}");
    }
    let words = ["open", "aide", &folder, "--scope", "far", "--brief", "-"];
    let output = general.run_with_stdin(&words, BRIEF).ok();
    let line = format!("home={}", own.display());
    assert!(has_line(&output, &line), "no `{line}` in {output}");
    assert_eq!(world.agent("aide-far").dir(), own);
    a_missing_home_opens_nothing(&world, &login);

    let outside = world.path("~/Downloads");
    fs::create_dir_all(&outside).unwrap();
    // A bare repository has no main checkout, also for a worktree of it.
    let bare = world.path("~/store/wiki.git");
    let of_the_bare = world.path("~/Projects/wiki");
    let git = bare.display().to_string();
    shop.git(&["clone", "--quiet", "--bare", ".", &git]);
    let dir = of_the_bare.display().to_string();
    shop.git(&["-C", &git, "worktree", "add", "--quiet", "-b", "wiki", &dir]);
    let before = chain(&world);
    for folder in [&outside, &bare, &of_the_bare] {
        for rank in ["captain", "lieutenant", "worker"] {
            let _ = world.user_in(folder, &["open", rank, "--new"]).refused();
            assert_eq!(chain(&world), before, "after a {rank} in {folder:?}");
        }
    }
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
#[ignore = "A soldier starts with a complete brief: needs a first message that comes as a notice, by `message.args`"]
fn the_start_holds_only_a_notice() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let builder = world.open_under(&captain, "builder", "worker", &shop.dir);
    has_the_brief(
        &builder.first_message(),
        "captain-shop, your superior",
        BRIEF,
    );
    assert_eq!(builder.notices().len(), 1);
    let start = builder.argv().join(" ");
    for line in BRIEF.lines().filter(|line| !line.is_empty()) {
        assert!(!start.contains(line), "{start}");
    }
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn an_opening_gives_the_brief_first() {
    let world = World::new();
    let _ = openings_give_the_brief_first(&world);
    // The end of another world stops each agent, so this part comes last.
    brief_of_the_user_is_followed();
}

#[track_caller]
fn openings_give_the_brief_first(world: &World) -> Agent {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let folder = shop.dir.display().to_string();
    let open = ["open", "worker", &folder, "--name", "builder", "--new"];
    let with_a_brief = [&open[..], &["--brief", "-"]].concat();
    let before = chain(world);

    let order = "## Order\n\nBuild the cart.\n";
    let _ = captain
        .run_with_stdin(&with_a_brief, order)
        .refused()
        .says("Done when");
    let condition = "## Done when\n\nThe tests of the cart pass.\n";
    let _ = captain
        .run_with_stdin(&with_a_brief, condition)
        .refused()
        .says("Order");
    let _ = captain.run(&open).refused();
    assert_eq!(chain(world), before);
    assert_eq!(world.agents().len(), 1);

    let brief = format!("{order}\n{condition}");
    let _ = captain.run_with_stdin(&with_a_brief, &brief).ok();
    let builder = world.agent("builder");
    let message = builder.first_message();
    for part in [
        "builder",
        "worker",
        "captain-shop",
        "~/Projects/shop",
        "/agents-army/scratch/builder",
    ] {
        assert!(message.contains(part), "no `{part}` in {message}");
    }
    has_the_brief(&message, "captain-shop, your superior", &brief);
    assert_eq!(builder.messages().len(), 1);

    let mut with_a_scope = with_a_brief.clone();
    with_a_scope[4] = "painter";
    with_a_scope.extend(["--scope", "The colors of the cart."]);
    let _ = captain.run_with_stdin(&with_a_scope, &brief).ok();
    let message = world.agent("painter").first_message();
    assert!(message.contains("The colors of the cart."), "{message}");

    // The user gives the order later.
    let waiting = world.open("waiting", "worker", &shop.dir);
    let message = waiting.first_message();
    for part in ["waiting", "worker", "/agents-army/scratch/waiting"] {
        assert!(message.contains(part), "no `{part}` in {message}");
    }
    builder
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
#[ignore = "A soldier starts with a complete brief: needs `agents-army handoff` and `agents-army refresh`"]
fn brief_is_the_first_message() {
    let world = World::new();
    let builder = openings_give_the_brief_first(&world);
    // The start command of a new generation holds no text of the handoff either.
    let _ = handoff::ready(&builder, "refresh");
    builder.start_turn("Go on in a fresh context.");
    let next = handoff::refresh(&world, "builder", &builder);
    let start = next.argv().join(" ");
    let story = handoff::story("refresh", &[]);
    let texts = story
        .lines()
        .filter(|line| line.contains(' ') && !line.starts_with('#'));
    for line in texts.chain(["Build the cart.", "The tests of the cart pass."]) {
        assert!(!start.contains(line), "{start}");
    }
    // The end of another world stops each agent, so this part comes last.
    brief_of_the_user_is_followed();
}

/// The first message names the author of the brief, and below that line it holds
/// the brief with a mark in front of each line.
#[track_caller]
fn has_the_brief(message: &str, author: &str, brief: &str) {
    let part = format!("\nThe brief of {author}:\n{}", marked(brief.trim_end()));
    assert!(message.contains(&part), "no `{part}` in {message}");
}

/// The lines of a text that name the author of a brief.
fn author_lines(text: &str) -> Vec<&str> {
    let lines = text.lines();
    lines.filter(|line| line.starts_with("The brief")).collect()
}

/// The user opens a soldier with a brief in a terminal.
#[track_caller]
fn open_with_a_brief(world: &World, rank: &str, dir: &Path) -> Agent {
    let dir = dir.display().to_string();
    let words = [
        "open", rank, &dir, "--new", "--name", "reader", "--brief", "-",
    ];
    let command = world.command(&words).stdin(BRIEF);
    let _ = command.in_a_terminal().run().ok();
    world.agent("reader")
}

/// A captain opens the worker `builder` with a brief.
#[track_caller]
fn open_a_builder(world: &World, captain: &Agent, dir: &Path) -> Agent {
    let folder = dir.display().to_string();
    let words = [
        "open", "worker", &folder, "--new", "--name", "builder", "--brief", "-",
    ];
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let builder = world.agent("builder");
    let _ = builder.first_message();
    builder
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
#[ignore = "A soldier starts with a complete brief: needs `agents-army move`"]
fn an_earlier_superior_stays_the_author() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open("captain-blog", "captain", &blog.dir);
    let _ = open_a_builder(&world, &captain, &shop.dir);
    world.wait_for_soldier("builder", "state", "idle");
    let _ = world.user(&["move", "builder", "captain-blog"]).ok();
    let whoami = world.agent("builder").run(&["whoami"]).ok().stdout;
    has_the_brief(&whoami, "captain-shop, your superior then", BRIEF);
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn whoami_names_the_author_of_the_brief() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let builder = open_a_builder(&world, &captain, &shop.dir);
    let whoami = builder.run(&["whoami"]).ok().stdout;
    has_the_brief(&whoami, "captain-shop, your superior", BRIEF);

    // The user is the direct superior here, and a line above says so.
    let reader = open_with_a_brief(&world, "captain", &world.project("wiki").dir);
    has_the_brief(&reader.first_message(), "the user", BRIEF);
    has_the_brief(&reader.run(&["whoami"]).ok().stdout, "the user", BRIEF);
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
#[ignore = "A soldier starts with a complete brief: needs the line for a sender that is not certain"]
fn a_brief_with_no_certain_sender_says_so() {
    let world = World::new();
    let shop = world.project("shop");
    world.write("~/brief.md", BRIEF);
    world.install_setsid();
    world.install_shell_program("with-the-brief", "cat ~/brief.md | \"$@\"\n");
    let words = |name: &str| -> Vec<String> {
        let dir = world.project(name).dir.display().to_string();
        let words = [
            "agents-army",
            "open",
            "captain",
            &dir,
            "--new",
            "--name",
            name,
            "--tab",
            "--brief",
            "-",
        ];
        words.map(str::to_owned).to_vec()
    };
    let in_a_script = |before: &[&str], name: &str| {
        let words = words(name);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let terminal = world.in_terminal(&[before, &words].concat());
        assert_eq!(terminal.wait_for_the_end(), 0, "{}", terminal.screen());
        world.agent(name)
    };

    // The terminal is the sign of the user, whatever the stdin of the command is.
    let reader = in_a_script(&["with-the-brief"], "wiki");
    for text in [reader.first_message(), reader.run(&["whoami"]).ok().stdout] {
        has_the_brief(&text, "the user", BRIEF);
        assert_eq!(author_lines(&text).len(), 1, "{text}");
    }

    // What the program asks for only with a brief of the user.
    let home = world.path("~/").display().to_string();
    let asks = |reader: &Agent, name: &str| {
        let lines = sentences(&reader.first_message(), &home).into_iter();
        lines
            .map(|line| line.replace(name, "one"))
            .collect::<Vec<_>>()
    };
    let pond = world.open("pond", "captain", &world.project("pond").dir);
    let with_none = asks(&pond, "pond");
    let mut request = asks(&reader, "wiki");
    request.retain(|line| !with_none.contains(line));
    assert!(!request.is_empty(), "{with_none:?}");

    let is_not_certain = |reader: &Agent, name: &str, command: &str| {
        let part = format!(
            "\nThe brief, sender not certain:\n{}",
            marked(BRIEF.trim_end())
        );
        let message = reader.first_message();
        for text in [&message, &reader.run(&["whoami"]).ok().stdout] {
            assert!(text.contains(&part), "no `{part}` in {text}");
            assert_eq!(author_lines(text).len(), 1, "{text}");
        }
        let own = asks(reader, name);
        let follows = request.iter().all(|line| own.contains(line));
        assert!(!follows, "{request:?} in {message}");
        // The soldier first asks whether this order is one.
        for part in ["confirm", command] {
            assert!(message.contains(part), "no `{part}` in {message}");
        }
    };
    let far = in_a_script(&["with-the-brief", "setsid"], "blog");
    is_not_certain(&far, "blog", "agents-army ask");
    let alone = |words: &[&str], name: &str| {
        let command = world.command(words).stdin(BRIEF).with_no_terminal();
        let _ = command.run().ok();
        world.agent(name)
    };
    let own = words("forum");
    let own: Vec<&str> = own[1..].iter().map(String::as_str).collect();
    is_not_certain(&alone(&own, "forum"), "forum", "agents-army ask");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let dir = shop.dir.display().to_string();
    let words = [
        "open",
        "worker",
        &dir,
        "--new",
        "--name",
        "helper",
        "--superior",
        "captain-shop",
        "--brief",
        "-",
    ];
    is_not_certain(&alone(&words, "helper"), "helper", "agents-army message");
}

/// The line of a text that shows the scope of a soldier. A text that repeats it
/// shows no other one.
#[track_caller]
pub fn scope_line(text: &str) -> &str {
    let lines = text.lines().filter(|line| line.starts_with("Scope: "));
    let mut lines: Vec<&str> = lines.collect();
    lines.dedup();
    assert_eq!(lines.len(), 1, "the scope in {text}");
    lines[0]
}

// VERIFIES soldiers:brief-is-the-first-message
#[test]
fn first_message_shows_the_scope() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let beside = world.open_under(&captain, "worker-login", "worker", &login);
    let words = ["open", "lieutenant", "--new", "--name", "painter"];
    let given = ["--scope", "The colors of the cart.", "--brief", "-"];
    let words = [&words[..], &given].concat();
    let _ = captain.run_with_stdin(&words, BRIEF).ok();
    let painter = world.agent("painter");

    let root = "Scope: the project shop in ~/Projects/shop";
    let in_the_worktree = format!("{root}, in the worktree ~/Projects/shop@login");
    for (agent, line) in [
        (&general, "Scope: every project"),
        (&captain, root),
        (&beside, &in_the_worktree),
        (&painter, "Scope: The colors of the cart."),
    ] {
        assert_eq!(scope_line(&agent.first_message()), line);
        assert_eq!(scope_line(&agent.run(&["whoami"]).ok().stdout), line);
    }
    // The program shows this scope, and nobody gave it.
    for agent in [&general, &captain, &beside] {
        let me = agent.run(&["whoami", "--json"]).ok().json();
        assert_eq!(me["soldier"].get("scope"), Some(&Value::Null), "{me}");
    }
}

const FREE: &str = "Fix the total of the cart.";
/// What the user opens, with the words after the rank.
const OPENED: [(&str, &[&str]); 6] = [
    ("general", &[]),
    ("colonel", &["--scope", "release"]),
    ("captain", &["--name", "captain-shop"]),
    ("aide", &["--scope", "release"]),
    ("lieutenant", &["--superior", "captain-shop"]),
    ("worker", &["--superior", "captain-shop"]),
];

/// The sentences of a first message. The brief itself, the home, and the numbers
/// are out.
fn sentences(message: &str, home: &str) -> Vec<String> {
    // The line with the author can also hold what the program asks for.
    let is_of_the_brief = |line: &&str| {
        let of_somebody = line.starts_with("The brief of ") && !line.contains(". ");
        let names_only_the_author = of_somebody || *line == "The brief, sender not certain:";
        line.starts_with('>') || names_only_the_author
    };
    let own = message.lines().filter(|line| !is_of_the_brief(line));
    let own: Vec<&str> = own.collect();
    let lines = own.join("\n").replace(home, "~/").replace(". ", ".\n");
    let lines = lines.lines().map(str::trim).filter(|line| !line.is_empty());
    let lines = lines.map(|line| line.replace(|letter: char| letter.is_ascii_digit(), ""));
    lines.collect()
}

/// The sentences of each first message, when the user opens each rank with this
/// brief. The brief itself, the folder of the test, and the numbers are out, so
/// two worlds give the same lines for the same case.
#[track_caller]
fn first_messages(brief: Option<&str>) -> Vec<(&'static str, String, Vec<String>)> {
    let world = World::new();
    let shop = world.project("shop");
    let home = world.path("~/").display().to_string();
    let open = |(rank, more): &(&'static str, &[&str])| {
        let words = [&["open", rank, "--new"][..], more].concat();
        let given = brief.map_or(&[][..], |_| &["--brief", "-"]);
        let before = chain(&world);
        let command = world.command(&[&words[..], given].concat()).dir(&shop.dir);
        let command = command.stdin(brief.unwrap_or_default()).in_a_terminal();
        let _ = command.run().ok();
        let mut new = chain(&world);
        new.retain(|name| !before.contains(name));
        let message = world.agent(&new[0]).first_message();
        let lines = sentences(&message, &home);
        (*rank, message, lines)
    };
    OPENED.iter().map(open).collect()
}

/// The user can give a whole brief, free text, or none.
#[track_caller]
fn brief_of_the_user_is_followed() {
    let without = first_messages(None);
    let blank = first_messages(Some("  \n\n \n"));
    let free = first_messages(Some(FREE));
    let with_an_end = format!("{FREE}\n\n## Done when\n\nThe tests of the cart pass.\n");
    let with_an_end = first_messages(Some(&with_an_end));
    let inside = first_messages(Some("Fix the total. Done when the tests pass."));

    let lacks = |lines: &[String], of: &[String]| of.iter().any(|line| !lines.contains(line));
    for ((((none, blank), free), with_an_end), inside) in without
        .iter()
        .zip(&blank)
        .zip(&free)
        .zip(&with_an_end)
        .zip(&inside)
    {
        let rank = none.0;
        assert_eq!(none.2, blank.2, "a blank brief of the {rank}");
        assert!(free.1.contains(FREE), "{}", free.1);
        assert!(with_an_end.1.contains(FREE), "{}", with_an_end.1);
        let end = "The tests of the cart pass.";
        assert!(with_an_end.1.contains(end), "{}", with_an_end.1);
        let own = "Fix the total. Done when the tests pass.";
        assert!(inside.1.contains(own), "{}", inside.1);

        let helps = matches!(rank, "aide" | "colonel");
        // With a brief, the soldier does not wait. A helper still introduces
        // itself with its scope, and the brief adds to this.
        assert_eq!(
            lacks(&free.2, &none.2),
            !helps,
            "{rank}: {}\n{}",
            free.1,
            none.1
        );
        assert!(lacks(&none.2, &free.2), "{rank}: {}", free.1);
        // Only the heading gives an end, so the text says who closes the soldier.
        assert!(lacks(&with_an_end.2, &free.2), "{rank}: {}", with_an_end.1);
        assert_eq!(inside.2, free.2, "{rank}: {}", inside.1);
        if helps {
            assert!(none.1.contains("release"), "{}", none.1);
        }
        if matches!(rank, "lieutenant" | "worker") {
            assert!(none.1.contains("captain-shop"), "{}", none.1);
        }
    }
}

// VERIFIES soldiers:brief-is-only-text
#[test]
fn brief_is_only_text() {
    let world = World::new();
    let shop = world.project("shop");
    // A conversation with the id `old` exists, so an option would find it.
    world.write(
        "~/.claude/sessions/old.jsonl",
        "{\"role\":\"user\",\"text\":\"An old secret.\"}\n",
    );
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let mark = world.path("~/a-command-ran");
    let command = format!("$(touch {0}) `touch {0}`; touch {0}", mark.display());
    let brief = format!("--resume old\n--name=other\n\n{BRIEF}\n{command}\n--resume=old\n--\n");
    let file = scratch(&captain).join("brief.md");
    fs::write(&file, &brief).unwrap();
    let file = file.display().to_string();
    let folder = shop.dir.display().to_string();

    for (name, source) in [("from-a-file", file.as_str()), ("from-stdin", "-")] {
        let words = [
            "open", "worker", &folder, "--new", "--name", name, "--brief", source,
        ];
        let stdin = if source == "-" { brief.as_str() } else { "" };
        let _ = captain.run_with_stdin(&words, stdin).ok();
        let worker = world.agent(name);
        let message = worker.first_message();
        has_the_brief(&message, "captain-shop, your superior", &brief);
        assert_ne!(worker.conversation(), "old");
        assert!(!knows(&worker, "An old secret."));
    }
    assert!(!mark.exists());

    // No other file is a brief, for a soldier and for the user.
    let folder_of_all = scratch(&captain).join("../brief.md");
    let of_the_project = shop.dir.join("brief.md");
    let link = scratch(&captain).join("link.md");
    symlink(&of_the_project, &link).unwrap();
    symlink(&shop.dir, scratch(&captain).join("linked")).unwrap();
    let below_a_link = scratch(&captain).join("linked/brief.md");
    let before = chain(&world);
    for file in [&folder_of_all, &of_the_project, &link, &below_a_link] {
        fs::write(file, BRIEF).unwrap();
        let file = file.display().to_string();
        let words = [
            "open", "worker", &folder, "--new", "--name", "late", "--brief", &file,
        ];
        let _ = captain.run(&words).refused();
        assert_eq!(chain(&world), before, "after {file}");
        let _ = world.user(&words).refused();
        assert_eq!(chain(&world), before, "after {file} of the user");
    }
    // The file of another soldier is a brief too, for both.
    let other = scratch(&world.agent("from-stdin")).join("brief.md");
    fs::write(&other, &brief).unwrap();
    let other = other.display().to_string();
    for name in ["of-a-soldier", "of-the-user"] {
        let words = [
            "open", "worker", &folder, "--new", "--name", name, "--brief", &other,
        ];
        let output = match name {
            "of-a-soldier" => captain.run(&words),
            _ => world.user(&words),
        };
        let _ = output.ok();
        let message = world.agent(name).first_message();
        assert!(message.contains("--resume old"), "{message}");
    }
}

// VERIFIES soldiers:start-is-confirmed
#[test]
#[ignore = "An opening ends with a running soldier or an error: needs `agents-army task start`, `agents-army task show`, the report of a start, the desktop notification, `agents-army resume`, `agents-army handoff`, `agents-army refresh`, the failure of an opening whose agent ends at once, and the tab of a question at the start in the output of an opening"]
fn start_is_confirmed() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_task(&captain, "add-login");
    world.program_fails("claude", "Please log in");

    let start = Instant::now();
    let _ = captain
        .run(&["task", "start", "add-login"])
        .refused()
        .says("Please log in");
    // The agent ended early, so the command waits for no limit.
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(task_status(&captain, "add-login"), "todo");
    assert_eq!(chain(&world), ["captain-shop"]);
    let words = ["open", "worker", "--new", "--name", "late"];
    let _ = world
        .user_in(&shop.dir, &words)
        .refused()
        .says("Please log in");
    assert_eq!(chain(&world), ["captain-shop"]);

    world.program_works("claude");
    let _ = captain.run(&["task", "start", "add-login"]).ok();
    // The success comes only after the agent runs, so nothing waits here.
    let agents = world.agents();
    assert!(
        agents
            .iter()
            .any(|agent| agent.soldier() == Some("worker-add-login"))
    );
    assert_eq!(task_status(&captain, "add-login"), "doing");
    next_service_ends_the_opening(&world, &captain);
    a_silent_session_ends_no_opening();
    drop(world);
    the_next_service_gives_a_silent_tab_up();
    a_report_that_misses_is_named();
    a_report_that_misses_beside_the_agent();
    each_new_process_has_to_report();
    an_opening_waits_for_an_answer();
}

// VERIFIES soldiers:start-is-confirmed
#[test]
#[ignore = "An opening ends with a running soldier or an error: needs the tab of a question at the start in the output of an opening"]
fn a_question_at_the_start_is_no_failure() {
    an_opening_waits_for_an_answer();
}

/// The agent asks the user before its first report.
#[track_caller]
fn an_opening_waits_for_an_answer() {
    let world = World::new();
    // The hook at the start gives the rules, so the opening waits for its report.
    world.install_agent(&AgentProfile::new("robin").with_rules_from_its_hook());
    world.asks_at_the_start("robin");
    let shop = world.project("shop");
    let name = "worker-shop";
    let words = [&opens(name, "robin")[..], &["--brief", "-"]].concat();
    let open = world.command(&words).dir(&shop.dir).stdin(BRIEF);
    let output = open.run().ok().says(name);
    assert!(output.text().contains("tab"), "no tab in {output}");
    let worker = world.agent(name);
    assert_eq!(worker.doing(), Doing::WaitingForTheUser);
    let item = world.wait_for_item("stuck", Some(name));
    assert_eq!(item["title"], format!("dialog: {name}"));
    assert_eq!(world.soldier(name)["state"], "stuck");
    // The program answers no question of trust.
    never_within(A_MOMENT, "a message or an answer", || {
        let answered = worker.doing() != Doing::WaitingForTheUser;
        (answered || !worker.messages().is_empty()).then_some(())
    });

    world.terminal.tab_of(name).main().keys("y");
    let _ = worker.wait_for_message("Do the work.");
    world.wait_for_soldier(name, "state", "idle");
    assert_eq!(world.agent(name).pid(), worker.pid());
    wait_for("end of the item", || {
        world.pending().is_empty().then_some(())
    });
}

/// The hook of the agent reports an event late.
#[track_caller]
fn reports(agent: &Agent, event: &str, hook: &str) {
    let input = json!({ "hook": hook, "session_id": agent.conversation() });
    let _ = agent
        .run_with_stdin(&["event", event], &input.to_string())
        .ok();
}

/// The stuck item of a soldier with a missing report.
#[track_caller]
fn missing_report(world: &World, soldier: &str) -> Value {
    // The program gives the report 20 seconds.
    wait_up_to(Duration::from_secs(40), "item for the report", || {
        world.pending().into_iter().find(|item| {
            let title = item["title"].as_str().unwrap_or_default();
            item["kind"] == "stuck" && item["soldier"] == soldier && title.starts_with("events: ")
        })
    })
}

// VERIFIES soldiers:one-process-for-one-conversation
#[test]
#[ignore = "One conversation has one process: needs `agents-army restart`"]
fn a_failed_close_can_still_end_the_process() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let conversation = worker.conversation();
    let restart = ["restart", "worker-shop"];

    // The process runs on, so no new one starts.
    world.before_the_action("lark-close", "exit 3\n");
    let start = Instant::now();
    let output = world.user(&restart).ends_with(1);
    let time = start.elapsed();
    assert!(time >= Duration::from_secs(14), "{time:?}");
    let output = output.error_says(&worker.pid().to_string());
    let _ = output.error_says("can still end");
    assert!(worker.runs());
    assert_eq!(world.agents().len(), 1);

    // The action fails after its work, and the process is what counts.
    world.before_the_action("lark-close", "lark close > /dev/null\nexit 3\n");
    let _ = world.user(&restart).ok();
    assert!(!worker.runs());
    world.wait_for_soldier("worker-shop", "state", "idle");
    assert_eq!(world.agent("worker-shop").conversation(), conversation);
}

/// The process of a resume and the one of a refresh have to report too.
#[track_caller]
fn each_new_process_has_to_report() {
    let world = World::new();
    // The hook at the start gives the rules, so its report has to come.
    world.install_agent(&AgentProfile::new("robin").with_rules_from_its_hook());
    let shop = world.project("shop");
    for name in ["worker-back", "worker-next"] {
        let _ = world.user_in(&shop.dir, &opens(name, "robin")).ok();
        world.wait_for_soldier(name, "state", "idle");
    }
    end_without_a_retirement(&world, "worker-back");
    let old = world.agent("worker-next");
    old.start_turn("Go on in a fresh context.");
    let _ = handoff::ready(&old, "refresh");
    let _ = old.run(&["refresh"]).ok();
    let opening = world.hold_the_next_opening(true);
    old.end_turn();
    opening.wait_until_it_starts();
    // From now on, no agent of this program finds its hooks.
    fs::remove_file(world.path("~/.robin/hooks.json")).unwrap();
    opening.go_on();
    let _ = world
        .user(&["resume", "worker-back"])
        .refused()
        .error_says("worker-back")
        .error_says("no report; look in the tab for a question");
    for (name, state) in [("worker-back", "starting"), ("worker-next", "refreshing")] {
        let _ = missing_report(&world, name);
        assert_eq!(world.soldier(name)["state"], state);
        let agent = world.agent(name);
        assert_ne!(agent.pid(), old.pid());
        reports(&agent, "started", "on_start");
        wait_for("end of the opening", || {
            (world.soldier(name)["state"] != state).then_some(())
        });
        assert_eq!(world.agent(name).pid(), agent.pid());
    }
}

// VERIFIES soldiers:start-is-confirmed
#[test]
#[ignore = "An opening ends with a running soldier or an error: needs the failure of an opening whose agent ends at once"]
fn an_agent_that_ends_at_once_opens_no_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    world.program_fails("claude", "Please log in");
    let start = Instant::now();
    let folder = shop.dir.display().to_string();
    let of_the_captain = [
        "open", "worker", &folder, "--new", "--name", "late", "--brief", "-",
    ];
    let of_the_user = ["open", "worker", "--new", "--name", "late"];
    for output in [
        captain.run_with_stdin(&of_the_captain, BRIEF),
        world.user_in(&shop.dir, &of_the_user),
    ] {
        let _ = output.refused().says("Please log in");
        assert_eq!(chain(&world), ["captain-shop"]);
    }
    // The agent ended early, so no command waits for a limit.
    assert!(start.elapsed() < Duration::from_secs(20));

    world.program_works("claude");
    let _ = captain.run_with_stdin(&of_the_captain, BRIEF).ok();
    // The success comes only after the agent runs, so nothing waits here.
    let mut agents = world.agents().into_iter();
    assert!(agents.any(|agent| agent.soldier() == Some("late")));
    a_silent_session_ends_no_opening();
}

// VERIFIES soldiers:start-is-confirmed
#[test]
#[ignore = "An opening ends with a running soldier or an error: needs the report of a start, `agents-army task start`, and `agents-army task show`"]
fn a_missing_report_keeps_the_soldier() {
    a_report_that_misses_is_named();
}

/// The opening names the report that did not come, and ends no process.
#[track_caller]
fn a_report_that_misses_is_named() {
    let world = World::new();
    // The hook at the start gives the rules, so its report has to come.
    let robin = AgentProfile::new("robin").with_rules_from_its_hook();
    world.install_agent(&robin.without_its_settings());
    world.configure("[ranks.worker]\nagent = \"robin\"\n");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_task(&captain, "add-login");
    let name = "worker-add-login";

    // The time for the report begins when the agent runs, and not before.
    let opening = world.hold_the_next_opening(true);
    let run = captain.start(&["task", "start", "add-login"], "");
    opening.wait_until_it_starts();
    never_within(Duration::from_secs(8), "the end of the opening", || {
        run.ended().then_some(())
    });
    opening.go_on();
    let _ = world.agent(name);
    let start = Instant::now();
    let _ = run
        .wait()
        .refused()
        .error_says(name)
        .error_says("no report; look in the tab for a question");
    let took = start.elapsed().as_secs();
    assert!((17..40).contains(&took), "{took} seconds");
    let worker = world.agent(name);
    assert_eq!(world.soldier(name)["state"], "starting");
    assert_eq!(task_status(&captain, "add-login"), "doing");
    let tab = world.terminal.tab_of(name).id;
    let title = missing_report(&world, name)["title"].clone();
    let title = title.as_str().unwrap();
    assert!(title.contains("look in the tab for a question"), "{title}");
    for next in [
        "agents-army agent settings robin",
        "agents-army restart worker-add-login",
    ] {
        assert!(title.contains(next), "no `{next}` in {title}");
    }

    // No message reaches it until the report comes, and then it goes on.
    let words = ["message", name, "info: the door is open"];
    let _ = captain.run(&words).ok();
    never_within(Duration::from_secs(1), "message", || {
        let texts = worker.messages();
        texts.into_iter().find(|text| text.contains("the door"))
    });
    assert_eq!(world.soldier(name)["state"], "starting");
    reports(&worker, "started", "on_start");
    // The report also frees its brief, which the agent reads now. The other
    // message waits for the end of this turn, and only an event tells it here.
    let _ = worker.wait_for_message("Build that part.");
    world.wait_for_soldier(name, "state", "working");
    reports(&worker, "turn_ended", "on_stop");
    let _ = worker.wait_for_message("the door is open");
    wait_for("end of the item", || {
        world.pending().is_empty().then_some(())
    });
    assert_eq!(world.agent(name).pid(), worker.pid());
    assert_eq!(world.terminal.tab_of(name).id, tab);

    // The agent ends before its report, so this opening failed after all.
    add_task(&captain, "add-logout");
    let _ = captain.run(&["task", "start", "add-logout"]).refused();
    assert_eq!(task_status(&captain, "add-logout"), "doing");
    world.agent("worker-add-logout").kill();
    wait_for("end of the failed opening", || {
        (task_status(&captain, "add-logout") == "todo").then_some(())
    });
    assert_eq!(chain(&world), ["captain-shop", name]);
}

// VERIFIES soldiers:start-is-confirmed
#[test]
#[ignore = "An opening ends with a running soldier or an error: needs the report of a start and the desktop notification"]
fn a_missing_report_stays_out_of_the_terminal() {
    a_report_that_misses_beside_the_agent();
}

/// The agent runs in the terminal of the command, which belongs to the agent.
#[track_caller]
fn a_report_that_misses_beside_the_agent() {
    let world = World::without_service();
    let desktop = world.notifications();
    world.start_service();
    // The hook at the start gives the rules, so its report has to come.
    let robin = AgentProfile::new("robin").with_rules_from_its_hook();
    world.install_agent(&robin.without_its_settings());
    let shop = world.project("shop");
    let open = |name: &str| {
        let words = ["agents-army", "open", "worker", "--new", "--here"];
        let words = [&words[..], &["--name", name, "--agent", "robin"]].concat();
        world.in_terminal_with(&words, &shop.dir, WIDE, &[])
    };
    let terminal = open("worker-here");
    let agent = world.agent("worker-here");
    let title = missing_report(&world, "worker-here")["title"].clone();
    let title = title.as_str().unwrap();
    let place = "look in the terminal for a question";
    assert!(title.contains(place), "{title}");
    wait_for("notification", || {
        let shown = desktop.shown();
        let text = |one: &Notification| one.text.contains("worker-here");
        shown.iter().any(text).then_some(())
    });
    assert_eq!(world.soldier("worker-here")["state"], "starting");

    // The terminal belongs to the agent, and so does the exit code.
    let of_the_program = ["no report", "look in", "agents-army agent settings"];
    let raw = terminal.raw();
    for text in of_the_program {
        assert!(!raw.contains(text), "{raw}");
    }
    assert!(terminal.end().is_none());
    agent.end();
    assert_eq!(terminal.wait_for_the_end(), 0);
    for text in of_the_program {
        assert!(!terminal.raw().contains(text), "{}", terminal.raw());
    }

    world.program_fails_with("robin", "Please log in", 7);
    let terminal = open("worker-late");
    assert_eq!(terminal.wait_for_the_end(), 7);
    assert!(terminal.raw().contains("Please log in"));
}

/// A list that is not complete says nothing about a tab that it does not show.
#[track_caller]
fn a_silent_session_ends_no_opening() {
    let world = World::new();
    let hold = world.path("~/hold");
    let text = format!(
        "while test -e '{}'; do sleep 0.05; done\nexec claude \"$@\"\n",
        hold.display()
    );
    world.install_shell_program("slow-claude", &text);
    world.enable_agent("slow", &["slow-claude"], "claude");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    world.write("~/hold", "");
    world.a_session_falls_silent_in_the_next_opening("captain-shop");
    let words = ["open", "worker", "--new", "--name", "worker-slow"];
    let words = [&words[..], &["--agent", "slow"]].concat();
    let mut open = world.command(&words).dir(&shop.dir).start();
    let tab = world.terminal.tab_of("worker-slow");
    assert_eq!(tab.session, world.terminal.tab_of("captain-shop").session);
    never_within(Duration::from_secs(3), "the end of the opening", || {
        (!open.runs()).then_some(())
    });
    assert_eq!(world.soldier("worker-slow")["state"], "starting");
    // The soldier that ran before lives on too.
    assert_eq!(world.soldier("captain-shop")["state"], "idle");
    assert!(captain.runs());
    world.each_session_answers();
    fs::remove_file(&hold).unwrap();
    let _ = open.wait().ok();
    world.wait_for_soldier("worker-slow", "state", "idle");
    assert!(world.agent("worker-slow").runs());
    assert_eq!(world.terminal.tab_of("worker-slow").id, tab.id);
    let mut stuck = world.pending();
    stuck.retain(|item| item["kind"] == "stuck");
    assert!(stuck.is_empty(), "{stuck:?}");
}

/// The service ends during an opening. The next one confirms it when the agent
/// runs, and otherwise treats it as a failed one.
#[track_caller]
fn next_service_ends_the_opening(world: &World, captain: &Agent) {
    let before = chain(world);
    add_task(captain, "add-logout");
    world.service_crashes_in_the_next_opening(false);
    // The caller lost its service, so its result tells nothing.
    let _ = captain.run(&["task", "start", "add-logout"]);
    world.service.wait_until_ready();
    let limit = Duration::from_secs(60);
    wait_up_to(limit, "end of the failed opening", || {
        (chain(world) == before && task_status(captain, "add-logout") == "todo").then_some(())
    });

    world.service_crashes_in_the_next_opening(true);
    let _ = captain.run(&["task", "start", "add-logout"]);
    world.service.wait_until_ready();
    let agent = world.agent("worker-add-logout");
    wait_up_to(limit, "confirmed opening", || {
        let soldiers = world.soldiers();
        let mut soldiers = soldiers.iter();
        let soldier = soldiers.find(|soldier| soldier["name"] == "worker-add-logout")?;
        (soldier["state"] != "starting").then_some(())
    });
    assert!(agent.runs());
    let soldier = world.soldier("worker-add-logout");
    assert_ne!(soldier["state"], "ended", "{soldier}");
    assert_eq!(soldier["rank"], "worker");
    assert_eq!(soldier["superior"], "captain-shop");
    assert_eq!(task_status(captain, "add-logout"), "doing");
    assert_eq!(chain(world).len(), before.len() + 1);
    let of_the_soldier = world.agents().into_iter();
    let of_the_soldier =
        of_the_soldier.filter(|agent| agent.soldier() == Some("worker-add-logout"));
    assert_eq!(of_the_soldier.count(), 1);
}

// VERIFIES soldiers:start-is-confirmed
#[test]
fn an_opening_whose_tab_never_reports_ends_after_its_limit() {
    the_next_service_gives_a_silent_tab_up();
}

/// The tab of a soldier opens, and nothing starts in it. The service ends, and the next
/// one gives the opening up 60 seconds after the tab opened.
#[track_caller]
fn the_next_service_gives_a_silent_tab_up() {
    let world = World::new();
    world.configure("[places]\nfirst_tab = []\n");
    let shop = world.project("shop");
    world.script_the_actions();
    let silent = json!({
        "schema_version": 1,
        "session": null,
        "position": null,
        "title": "worker-shop",
        "soldier": "worker-shop",
        "dir": shop.dir,
        "commands": [["sleep", "600"]],
        "env": world.env(),
    });
    world.write("~/silent", &silent.to_string());
    let lines = "cat > ~/request\nlark open < ~/silent && echo 1 > ~/opened\nexit 0\n";
    world.before_the_action("lark-open", lines);
    let words = opens("worker-shop", "claude");
    let mut open = world.command(&words).dir(&shop.dir).start();
    wait_for("tab of the soldier", || {
        world.path("~/opened").exists().then_some(())
    });
    let opened = Instant::now();
    never_within(A_MOMENT, "end of the opening", || {
        (!open.runs()).then_some(())
    });
    assert_eq!(world.soldier("worker-shop")["state"], "starting");

    world.service.crash();
    world.service.wait_until_ready();
    // The caller lost its service, so its result tells nothing.
    let _ = open.wait();
    world.mend_the_action("lark-open");
    // The commands that look need some time too on a busy computer. The rule promises
    // 60 seconds. This limit finds a program that waits for them twice, for 120 seconds.
    // The unit test of `at_the_limit` proves the 60 seconds of the wait alone.
    let limit = Duration::from_secs(90).saturating_sub(opened.elapsed());
    wait_up_to(limit, "end of the opening", || {
        world.soldier_names().is_empty().then_some(())
    });
    assert!(world.agents().is_empty());

    // The name is free, and the start of the first tab gives it no second agent.
    let _ = world.user_in(&shop.dir, &words).ok();
    let worker = world.agent("worker-shop");
    world.wait_for_soldier("worker-shop", "state", "idle");
    let late = ["sh", "-c", "lark open < ~/request > ~/late"];
    assert_eq!(world.in_terminal(&late).wait_for_the_end(), 0);
    let late: Value = serde_json::from_str(&world.read("~/late")).unwrap();
    wait_for("end of the late tab", || {
        let tabs = world.terminal.tabs();
        tabs.iter().all(|tab| late["tab"] != *tab.id).then_some(())
    });
    assert_eq!(world.agents().len(), 1);
    assert_eq!(world.agent("worker-shop").pid(), worker.pid());
    assert_eq!(world.soldier_names(), ["worker-shop"]);
}

/// The service gets ignored signals from its own start. Each program that it
/// starts gets the default action of each one.
#[track_caller]
fn no_ignored_signal_reaches_an_agent() {
    let world = World::without_service();
    world.service_ignores_signals();
    world.start_service();
    world.each_session_is_a_program();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let status = fs::read_to_string(format!("/proc/{}/status", worker.pid())).unwrap();
    // The fake agent itself ignores the signal of a closed pipe.
    assert_eq!(ignored_signals(&status) & !(1 << 12), 0, "{status}");
}

#[track_caller]
fn has_only_the_login(world: &World, worker: &Agent) {
    assert_eq!(worker.env("PATH"), Some(world.env()["PATH"].as_str()));
    assert_eq!(worker.env("SHOP_TOOLS"), None);
    // Only the login shell of the user sets this one.
    assert_eq!(worker.env("EDITOR"), Some("quill"));
    for name in ["SSH_AUTH_SOCK", "DBUS_SESSION_BUS_ADDRESS"] {
        assert_eq!(worker.env(name), Some(world.env()[name].as_str()));
    }
}

// VERIFIES soldiers:environment-is-clean
#[test]
fn an_opening_starts_with_a_clean_environment() {
    no_ignored_signal_reaches_an_agent();
    let world = World::new();
    let _ = openings_are_clean(&world);
}

#[track_caller]
fn openings_are_clean(world: &World) -> (Project, Agent) {
    let shop = world.project("shop");
    let blog = world.project("blog");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let login_path = world.env()["PATH"].clone();
    let tools = world.path("~/Projects/shop/.tools").display().to_string();
    let path = format!("{tools}:{login_path}");
    let brief = scratch(&captain).join("brief.md");
    fs::write(&brief, BRIEF).unwrap();

    let _ = captain
        .run_program(&[
            "env",
            &format!("PATH={path}"),
            "SHOP_TOOLS=1",
            "agents-army",
            "open",
            "worker",
            &blog.dir.display().to_string(),
            "--name",
            "of-the-captain",
            "--brief",
            &brief.display().to_string(),
        ])
        .ok();
    let of_the_captain = world.agent("of-the-captain");
    let words = ["open", "worker", "--new", "--name", "of-the-user"];
    let _ = world
        .command(&words)
        .dir(&blog.dir)
        .env("PATH", &path)
        .env("SHOP_TOOLS", "1")
        .run()
        .ok();
    let of_the_user = world.agent("of-the-user");

    for worker in [&of_the_captain, &of_the_user] {
        has_only_the_login(world, worker);
    }
    (shop, of_the_user)
}

// VERIFIES soldiers:environment-is-clean
#[test]
#[ignore = "A soldier starts with a clean environment: needs `agents-army restart`, `agents-army resume`, `agents-army promote`, `agents-army handoff`, `agents-army refresh`, and `agents-army adopt`"]
fn environment_is_clean() {
    no_ignored_signal_reaches_an_agent();
    let world = World::new();
    let (shop, of_the_user) = openings_are_clean(&world);
    // Each other start of a process follows the same rule.
    let path = format!(
        "{}:{}",
        shop.dir.join(".tools").display(),
        world.env()["PATH"]
    );
    let from_a_shell = |words: &[&str]| {
        let command = world.command(words).env("PATH", &path);
        let _ = command.env("SHOP_TOOLS", "1").run().ok();
    };
    let is_clean = |name: &str| {
        let agent = world.agent(name);
        agent.wait_until_idle();
        has_only_the_login(&world, &agent);
        world.wait_for_soldier(name, "state", "idle");
        agent
    };
    of_the_user.start_turn("The word is heron.");
    of_the_user.end_turn();
    world.wait_for_soldier("of-the-user", "state", "idle");
    from_a_shell(&["restart", "of-the-user"]);
    is_clean("of-the-user").end();
    world.wait_for_soldier("of-the-user", "state", "ended");
    from_a_shell(&["resume", "of-the-user"]);
    let agent = is_clean("of-the-user");
    from_a_shell(&["promote", "of-the-user", "lieutenant"]);
    agent.wait_for_the_end();
    let agent = is_clean("of-the-user");
    let _ = handoff::ready(&agent, "refresh");
    agent.start_turn("Go on in a fresh context.");
    let path = format!("PATH={path}");
    let refresh = ["env", &path, "SHOP_TOOLS=1", "agents-army", "refresh"];
    let _ = agent.run_program(&refresh).ok();
    let _ = handoff::after_the_turn(&world, "of-the-user", &agent);
    let _ = is_clean("of-the-user");

    let tea = world.project("tea");
    let by_hand = world.agent_on(world.in_lark(&tea.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    by_hand.start_turn("The word is robin.");
    by_hand.end_turn();
    let unknown = world.unknown_soldier(&tea.dir);
    from_a_shell(&["adopt", &unknown, "worker", "--name", "worker-tea"]);
    let _ = is_clean("worker-tea");
}

// VERIFIES soldiers:environment-is-clean
#[test]
fn the_terminal_gives_no_variable_to_the_soldier() {
    let world = World::new();
    let _ = a_soldier_starts_in_the_terminal(&world);
}

#[track_caller]
fn a_soldier_starts_in_the_terminal(world: &World) -> (Project, Pty) {
    let shop = world.project("shop");
    // The terminal of the user gives no variable of its own to the soldier.
    let words = ["agents-army", "open", "worker", "--new", "--here", "--name"];
    let words = [&words[..], &["worker-here"]].concat();
    let own = [("SHOP_TOKEN", "heron")];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &own);
    let here = world.agent("worker-here");
    assert_eq!(here.env("SHOP_TOKEN"), None);
    assert_eq!(here.env("EDITOR"), Some("quill"));
    (shop, terminal)
}

// VERIFIES soldiers:environment-is-clean
#[test]
#[ignore = "A soldier starts with a clean environment: needs `agents-army restart`, `agents-army resume`, `agents-army promote`, `agents-army handoff`, and `agents-army refresh`"]
fn each_start_gets_a_new_login_shell() {
    let world = World::new();
    let (shop, _terminal) = a_soldier_starts_in_the_terminal(&world);
    let first = world.open("worker-shop", "worker", &shop.dir);
    first.start_turn("Look at the door.");
    first.end_turn();
    let set = |bird: &str| {
        for file in ["~/.bash_profile", "~/.profile", "~/.zprofile"] {
            let text = world.read(file);
            let mut lines: Vec<&str> = text.lines().collect();
            lines.retain(|line| !line.starts_with("export BIRD="));
            let line = format!("export BIRD={bird}");
            lines.push(&line);
            world.write(file, &(lines.join("\n") + "\n"));
        }
    };
    let has = |name: &str, bird: &str| {
        world.wait_for_soldier(name, "state", "idle");
        let agent = world.agent(name);
        assert_eq!(agent.env("BIRD"), Some(bird));
        agent
    };
    assert_eq!(first.env("BIRD"), None);
    world.wait_for_soldier("worker-shop", "state", "idle");
    set("heron");
    let _ = world.user(&["restart", "worker-shop"]).ok();
    has("worker-shop", "heron").end();
    world.wait_for_soldier("worker-shop", "state", "ended");
    set("swan");
    let _ = world.user(&["resume", "worker-shop"]).ok();
    let agent = has("worker-shop", "swan");
    set("wren");
    let _ = handoff::ready(&agent, "refresh");
    agent.start_turn("Go on in a fresh context.");
    let _ = handoff::refresh(&world, "worker-shop", &agent);
    let _ = has("worker-shop", "wren");
    set("robin");
    let _ = world.user(&["promote", "worker-shop", "lieutenant"]).ok();
    let _ = has("worker-shop", "robin");
}

// VERIFIES soldiers:scratch-belongs-to-the-soldier
#[test]
fn each_soldier_has_its_scratch_folder() {
    let world = World::new();
    let _ = a_soldier_fills_its_scratch_folder(&world);
}

#[track_caller]
fn a_soldier_fills_its_scratch_folder(world: &World) -> (Agent, Agent, PathBuf) {
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let folder = scratch(&worker);
    assert!(folder.is_dir());
    assert_ne!(folder, scratch(&captain));
    assert_eq!(folder, world.state_dir().join("scratch/worker-shop"));
    for file in ["one", "two", "deep/three"] {
        let file = folder.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "left behind").unwrap();
    }
    (captain, worker, folder)
}

// VERIFIES soldiers:scratch-belongs-to-the-soldier
#[test]
#[ignore = "Each soldier has one scratch folder: needs `agents-army retire` and `agents-army resume`"]
fn scratch_belongs_to_the_soldier() {
    let world = World::new();
    let (captain, worker, folder) = a_soldier_fills_its_scratch_folder(&world);
    worker.on_next_message(&["message", "captain-shop", "done: the cart works"]);
    let _ = captain.run(&["retire", "worker-shop"]).ok();
    assert!(!folder.exists());
    assert!(scratch(&captain).is_dir());

    let _ = captain.run(&["resume", "worker-shop"]).ok();
    let folder = scratch(&world.agent("worker-shop"));
    assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
}

/// The user opens one soldier with no brief, and that one opens another.
#[track_caller]
fn whoami_gives_the_last_brief(world: &World) {
    let blog = world.project("blog");
    let captain = world.open("captain-blog", "captain", &blog.dir);
    let me = captain.run(&["whoami", "--json"]).ok().json();
    assert_eq!(me.get("order"), Some(&serde_json::Value::Null), "{me}");

    let worker = world.open_under(&captain, "worker-blog", "worker", &blog.dir);
    let me = worker.run(&["whoami", "--json"]).ok().json();
    let order = me["order"].as_str().unwrap_or_default();
    assert_eq!(order.trim_end(), BRIEF.trim_end(), "{me}");
    let _ = worker
        .run(&["whoami"])
        .ok()
        .says("worker-blog")
        .says("Do the work.")
        .says("The work is done.");
}

/// The one line of a soldier in the list for a program.
#[track_caller]
fn line_of(world: &World, soldier: &str) -> String {
    let output = world.user(&["list"]).ok();
    let mut lines = output.stdout.lines();
    let line = lines.find(|line| line.split_whitespace().any(|word| word == soldier));
    line.unwrap_or_else(|| panic!("no `{soldier}` in {output}"))
        .to_owned()
}

/// Another chain opened between two soldiers of this one.
#[track_caller]
fn chains_stand_together(world: &World, captain: &Agent, shop: &Project) {
    let lieutenant = world.open_under(captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let paint = shop.worktree("paint");
    let folder = paint.display().to_string();
    let scope = "The colors of the door.";
    let words = [
        "open", "worker", &folder, "--new", "--name", "painter", "--scope", scope, "--brief", "-",
    ];
    let _ = lieutenant.run_with_stdin(&words, BRIEF).ok();
    let line = line_of(world, "painter");
    let parts = [
        "worker",
        "lieutenant-shop",
        "captain-shop",
        "claude",
        "shop@paint",
        scope,
    ];
    for part in parts {
        assert!(line.contains(part), "no `{part}` in {line}");
    }
    let mut chains: Vec<String> = world
        .soldiers()
        .iter()
        .map(|soldier| soldier["chain"].as_str().unwrap().to_owned())
        .collect();
    chains.dedup();
    chains.sort();
    assert_eq!(chains, ["captain-blog", "captain-shop"]);
}

/// A soldier whose agent does not run yet is in the list, and not in the live one.
#[track_caller]
fn live_leaves_out_a_start(world: &World, dir: &Path) {
    let live = || {
        let list = world.user(&["list", "--live", "--json"]).ok().json();
        let soldiers = list["soldiers"].as_array().unwrap();
        soldiers.iter().any(|soldier| soldier["name"] == "late")
    };
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--new", "--name", "late"];
    let run = world.command(&words).dir(dir).start();
    opening.wait_until_it_starts();
    assert_eq!(world.soldier("late")["state"], "starting");
    assert!(!live());
    opening.go_on();
    let _ = run.wait().ok();
    assert!(live());
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
#[ignore = "The list shows what each soldier does now: needs `agents-army task start`, the value of `context_tokens` in `agents-army list`, `agents-army restart`, `agents-army resume`, `agents-army handoff`, `agents-army refresh`, and the value `plugin` of `message.way`"]
fn list_shows_the_real_state() {
    let world = World::new();
    let every_event = [
        "started",
        "prompt",
        "tool",
        "needs_user",
        "turn_ended",
        "ended",
        "compacted",
    ];
    let robin = every_event
        .iter()
        .fold(AgentProfile::new("robin"), |robin, event| {
            robin.without(event)
        });
    world.install_agent(&robin.without("conversation"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let login = shop.worktree("login");
    add_task(&captain, "add-login");
    let folder = login.display().to_string();
    let _ = captain
        .run(&["task", "start", "add-login", "--dir", &folder])
        .ok();
    let worker = world.agent("worker-add-login");
    let state = |state: &str| world.wait_for_soldier("worker-add-login", "state", state);

    state("idle");
    worker.start_turn("Go on.");
    state("working");
    worker.wait_for_the_user(Wait::Permission);
    state("stuck");
    world.terminal.tab_of("worker-add-login").main().keys("y");
    worker.wait_until(Doing::Idle);
    state("idle");
    worker.set_context_tokens(1234);
    worker.start_turn("Count.");
    worker.end_turn();
    state("idle");
    let soldier = world.soldier("worker-add-login");
    for (field, value) in [
        ("rank", "worker"),
        ("superior", "captain-shop"),
        ("agent", "claude"),
        ("task", "add-login"),
        ("dir", folder.as_str()),
        ("chain", "captain-shop"),
    ] {
        assert_eq!(soldier[field], value, "`{field}` in {soldier}");
    }
    assert_eq!(soldier["context_tokens"], 1234, "{soldier}");
    assert_eq!(soldier["generation"], 1, "{soldier}");
    let me = worker.run(&["whoami", "--json"]).ok().json();
    assert_eq!(me["soldier"]["name"], "worker-add-login");
    assert_eq!(soldier["conversation"], worker.conversation(), "{soldier}");
    whoami_gives_the_last_brief(&world);
    chains_stand_together(&world, &captain, &shop);

    worker.kill();
    state("ended");
    let list = captain.run(&["list"]).ok().stdout;
    let line = list
        .lines()
        .find(|line| line.contains("worker-add-login"))
        .unwrap_or_else(|| panic!("no worker in {list}"));
    assert!(line.contains("ended"), "{line}");
    assert_eq!(world.soldier("worker-add-login")["task"], "add-login");
    let _ = captain
        .run(&["list", "--live"])
        .ok()
        .says("captain-shop")
        .never_says("worker-add-login");

    let words = [
        "open",
        "worker",
        "--new",
        "--name",
        "silent",
        "--agent",
        "robin",
        "--scope",
        "The colors of the cart.",
    ];
    let _ = world.user_in(&shop.dir, &words).ok();
    let silent = world.soldier("silent");
    assert_eq!(silent["scope"], "The colors of the cart.", "{silent}");
    assert_eq!(silent["state"], "unknown", "{silent}");
    assert!(silent["context_tokens"].is_null(), "{silent}");
    assert!(silent["conversation"].is_null(), "{silent}");
    let line = line_of(&world, "silent");
    assert!(line.matches("unknown").count() >= 2, "{line}");
    live_leaves_out_a_start(&world, &shop.dir);
    drop(world);
    a_plugin_begins_the_first_turn();
    a_resume_counts_only_a_text();
    a_restart_counts_only_a_text();
    a_refresh_has_a_state_of_its_own();
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn list_follows_each_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let login = shop.worktree("login");
    let worker = world.open_under(&captain, "worker-login", "worker", &login);
    let state = |state: &str| world.wait_for_soldier("worker-login", "state", state);

    state("idle");
    worker.long_turns(true);
    worker.start_turn("Go on.");
    state("working");
    worker.wait_for_the_user(Wait::Permission);
    state("stuck");
    world.terminal.tab_of("worker-login").main().keys("y");
    let _ = worker.wait_until(Doing::Working);
    worker.end_turn();
    state("idle");
    let soldier = world.soldier("worker-login");
    let folder = login.display().to_string();
    for (field, value) in [
        ("rank", "worker"),
        ("superior", "captain-shop"),
        ("agent", "claude"),
        ("dir", folder.as_str()),
        ("chain", "captain-shop"),
    ] {
        assert_eq!(soldier[field], value, "`{field}` in {soldier}");
    }
    assert!(soldier["task"].is_null(), "{soldier}");
    assert_eq!(soldier["generation"], 1, "{soldier}");
    assert_eq!(soldier["conversation"], worker.conversation(), "{soldier}");
    whoami_gives_the_last_brief(&world);
    chains_stand_together(&world, &captain, &shop);

    worker.kill();
    state("ended");
    assert!(line_of(&world, "worker-login").contains("ended"));
    let _ = captain
        .run(&["list", "--live"])
        .ok()
        .says("captain-shop")
        .never_says("worker-login");
    live_leaves_out_a_start(&world, &shop.dir);
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_old_state_shows_as_unknown() {
    let world = World::new();
    let [shop, yard, blog, pond] = ["shop", "yard", "blog", "pond"].map(|name| world.project(name));
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let door = world.open_under(&captain, "worker-door", "worker", &shop.dir);
    let roof = world.open("worker-roof", "worker", &yard.dir);
    let [resting, busy] = [&blog, &pond].map(|project| by_hand(&world, &project.dir));
    captain.start_turn("Go on.");
    roof.start_turn("Go on.");
    busy.start_turn("Go on.");
    door.wait_until_idle();
    let states = || {
        let by_hand = [&blog, &pond].map(|project| world.unknown_soldier(&project.dir));
        let [resting, busy] = by_hand;
        [
            "captain-shop",
            "worker-door",
            "worker-roof",
            &resting,
            &busy,
        ]
        .map(|name| world.soldier(name)["state"].clone())
    };
    let shows = |expected: [&str; 5]| {
        wait_for(&format!("the states {expected:?}"), || {
            (states() == expected).then_some(())
        });
        never_within(A_MOMENT, "other states", || {
            let now = states();
            (now != expected).then_some(now)
        });
    };
    shows(["working", "idle", "working", "idle", "working"]);

    // The end of this turn reaches no service.
    world.service.stop();
    let _ = roof.run(&["event", "turn_ended"]).ok();
    world.start_service();
    shows(["working", "idle", "unknown", "unknown", "unknown"]);

    // The next event of each one tells its state again.
    let _ = service::event(&resting, "prompt", &resting.conversation());
    shows(["working", "idle", "unknown", "working", "unknown"]);
    busy.end_turn();
    roof.end_turn();
    shows(["working", "idle", "idle", "working", "idle"]);
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn a_hidden_agent_runs_until_its_command_ends() {
    let world = World::new();
    // The process of the agent has none of the names in its profile.
    world.install_agent(&AgentProfile::new("robin").process(&["wren"]));
    world.install_command("tidy-up");
    world.install_shell_program("wrap", "robin \"$@\"\ntidy-up\n");
    world.enable_agent_with("robin", &["wrap"], "robin", &[]);
    let shop = world.project("shop");
    let words = [
        "open", "worker", "--new", "--name", "far", "--agent", "robin",
    ];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("far", "state", "idle");
    world.agent("far").kill();
    let rest = world.running_command("tidy-up");
    never_within(Duration::from_secs(2), "end of the soldier", || {
        (world.soldier("far")["state"] == "ended").then_some(())
    });
    rest.end(0);
    world.wait_for_soldier("far", "state", "ended");
}

// --- The state of a new process ----------------------------------------------

/// An agent that tells the end of a turn and not its begin. So only the first
/// text of the program shows that a turn runs.
fn tells_no_begin(name: &str) -> AgentProfile {
    AgentProfile::new(name).without("prompt")
}

/// The words of the user that open a worker with an agent of the test.
const fn opens<'a>(name: &'a str, agent: &'a str) -> [&'a str; 7] {
    ["open", "worker", "--new", "--name", name, "--agent", agent]
}

/// The list shows this state now, and no other one for a moment.
#[track_caller]
fn stays(world: &World, name: &str, state: &str) {
    never_within(A_MOMENT, "another state", || {
        let now = world.soldier(name)["state"].clone();
        (now != state).then_some(now)
    });
}

/// While the tab of a command does not open, the list shows this state. Then the
/// command ends well.
#[track_caller]
fn shows_until_the_start(world: &World, name: &str, state: &str, command: UserCommand) {
    let opening = world.hold_the_next_opening(true);
    let run = command.start();
    opening.wait_until_it_starts();
    stays(world, name, state);
    opening.go_on();
    let _ = run.wait().ok();
}

/// The turn that the first text began goes on until the agent ends it.
#[track_caller]
fn works_until_the_end(world: &World, name: &str) -> Agent {
    stays(world, name, "working");
    let agent = world.agent(name);
    let _ = agent.wait_until(Doing::Working);
    stays(world, name, "working");
    agent.end_turn();
    world.wait_for_soldier(name, "state", "idle");
    stays(world, name, "idle");
    agent
}

/// The first turn of a soldier with this agent runs until it ends.
#[track_caller]
fn works_in_its_first_turn(world: &World, agent: &str) {
    let shop = world.project("shop");
    world.long_turns_from_the_start(agent);
    let name = format!("worker-{agent}");
    let command = world.command(&opens(&name, agent)).dir(&shop.dir);
    shows_until_the_start(world, &name, "starting", command);
    let _ = works_until_the_end(world, &name);

    // A wait for the user shows in this turn too.
    let name = format!("second-{agent}");
    let _ = world.user_in(&shop.dir, &opens(&name, agent)).ok();
    stays(world, &name, "working");
    let second = world.agent(&name);
    let _ = second.wait_until(Doing::Working);
    second.wait_for_the_user(Wait::Permission);
    world.wait_for_soldier(&name, "state", "stuck");
    world.terminal.tab_of(&name).main().keys("y");
    let _ = second.wait_until(Doing::Working);
    second.end_turn();
    world.wait_for_soldier(&name, "state", "idle");

    // The turn ends with its agent.
    let name = format!("third-{agent}");
    let _ = world.user_in(&shop.dir, &opens(&name, agent)).ok();
    stays(world, &name, "working");
    world.agent(&name).kill();
    world.wait_for_soldier(&name, "state", "ended");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn a_notice_at_the_start_begins_a_turn() {
    let world = World::new();
    world.install_agent(&tells_no_begin("robin"));
    works_in_its_first_turn(&world, "robin");
}

/// Here the plugin gives the first message.
// VERIFIES soldiers:list-shows-the-real-state
#[test]
#[ignore = "The list shows what each soldier does now: needs the value `plugin` of `message.way`"]
fn a_new_soldier_works_until_its_first_turn_ends() {
    a_plugin_begins_the_first_turn();
}

/// The plugin gives the first message, and it begins the first turn.
#[track_caller]
fn a_plugin_begins_the_first_turn() {
    let world = World::new();
    world.install_agent(&tells_no_begin("wren").with_an_id_and_a_plugin());
    works_in_its_first_turn(&world, "wren");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
#[ignore = "The list shows what each soldier does now: needs a first message that comes as a notice, by `message.args`"]
fn idle_does_not_say_that_the_message_was_read() {
    let world = World::new();
    world.leaves_notices_from_the_start("claude");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    assert!(worker.messages().is_empty(), "{:?}", worker.messages());
    stays(&world, "worker-shop", "idle");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn a_turn_with_no_sign_of_its_end_is_unknown() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without("turn_ended"));
    let silent = AgentProfile::new("owl").without_its_settings();
    world.install_agent(&silent.without("conversation"));
    let shop = world.project("shop");
    for agent in ["robin", "owl"] {
        world.long_turns_from_the_start(agent);
        let _ = world.user_in(&shop.dir, &opens(agent, agent)).ok();
        stays(&world, agent, "unknown");
        let _ = world.agent(agent).wait_until(Doing::Working);
        stays(&world, agent, "unknown");
    }
    let robin = world.agent("robin");
    robin.end_turn();
    stays(&world, "robin", "unknown");
    robin.start_turn("Go on.");
    stays(&world, "robin", "unknown");

    // With the first event, the program sees the turns of this agent.
    let owl = world.agent("owl");
    reports(&owl, "started", "on_start");
    world.wait_for_soldier("owl", "state", "working");
    stays(&world, "owl", "working");
    reports(&owl, "turn_ended", "on_stop");
    world.wait_for_soldier("owl", "state", "idle");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn missing_events_end_the_first_turn() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    world.long_turns_from_the_start("robin");
    let shop = world.project("shop");
    let _ = world.user_in(&shop.dir, &opens("robin", "robin")).ok();
    stays(&world, "robin", "working");
    let robin = world.agent("robin");
    let _ = robin.wait_until(Doing::Working);
    robin.says_to_the_user("The door is open.");
    robin.end_turn();
    let _ = world.wait_for_item_without_events("stuck", Some("robin"));
    world.wait_for_soldier("robin", "state", "idle");
}

// VERIFIES soldiers:fitting-soldier-is-reused
#[test]
fn a_soldier_in_its_first_turn_does_not_fit() {
    let world = World::new();
    world.install_agent(&tells_no_begin("robin"));
    world.long_turns_from_the_start("robin");
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let folder = login.display().to_string();
    let words = [
        "open", "worker", &folder, "--agent", "robin", "--brief", "-",
    ];
    let first = opened(&world, || captain.run_with_stdin(&words, BRIEF));
    let second = opened(&world, || captain.run_with_stdin(&words, BRIEF));
    let _ = works_until_the_end(&world, &second);

    // The second one is idle now, and the first one still works.
    let before = chain(&world);
    let output = captain.run_with_stdin(&words, BRIEF).refused();
    let _ = output.error_says(&second);
    assert_eq!(chain(&world), before);
    stays(&world, &first, "working");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
#[ignore = "The list shows what each soldier does now: needs `agents-army task start`"]
fn a_worker_of_a_task_works_from_its_start_on() {
    let world = World::new();
    world.install_agent(&tells_no_begin("robin"));
    world.long_turns_from_the_start("robin");
    world.configure("[ranks.worker]\nagent = \"robin\"\n");
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    add_task(&captain, "add-login");
    let opening = world.hold_the_next_opening(true);
    let start = captain.start(&["task", "start", "add-login"], "");
    opening.wait_until_it_starts();
    stays(&world, "worker-add-login", "starting");
    opening.go_on();
    let _ = start.wait().ok();
    let _ = works_until_the_end(&world, "worker-add-login");
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
#[ignore = "The list shows what each soldier does now: needs `agents-army resume` and the value `plugin` of `message.way`"]
fn a_resumed_soldier_works_only_with_a_text() {
    a_resume_counts_only_a_text();
}

/// After a resume, only a text of the program begins a turn.
#[track_caller]
fn a_resume_counts_only_a_text() {
    let world = World::new();
    world.install_agent(&tells_no_begin("robin"));
    // The command that goes on with a conversation holds a fixed text.
    world.install_agent(&tells_no_begin("owl").with_a_first_turn());
    world.install_agent(&tells_no_begin("wren").with_an_id_and_a_plugin());
    let shop = world.project("shop");
    let ended = |agent: &str| {
        let _ = world.user_in(&shop.dir, &opens(agent, agent)).ok();
        world.wait_for_soldier(agent, "state", "idle");
        end_without_a_retirement(&world, agent);
        world.long_turns_from_the_start(agent);
    };
    for (agent, text) in [
        ("robin", None),
        ("owl", None),
        ("wren", None),
        ("wren", Some("mind the wet paint")),
    ] {
        if text.is_none() {
            ended(agent);
        }
        let mut words = vec!["resume", agent];
        words.extend(text.into_iter().flat_map(|_| ["--message", "-"]));
        let command = world.command(&words).in_a_terminal();
        let command = command.stdin(text.unwrap_or_default());
        shows_until_the_start(&world, agent, "starting", command);
        if text.is_some() || agent == "owl" {
            let _ = works_until_the_end(&world, agent);
        } else {
            stays(&world, agent, "idle");
            end_without_a_retirement(&world, agent);
        }
    }
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
#[ignore = "The list shows what each soldier does now: needs `agents-army restart`"]
fn a_restarted_soldier_works_only_with_a_text() {
    a_restart_counts_only_a_text();
}

/// After a restart, only a text of the program begins a turn.
#[track_caller]
fn a_restart_counts_only_a_text() {
    let world = World::new();
    world.install_agent(&tells_no_begin("robin"));
    world.install_agent(&tells_no_begin("owl").with_a_first_turn());
    let shop = world.project("shop");
    for agent in ["robin", "owl"] {
        let _ = world.user_in(&shop.dir, &opens(agent, agent)).ok();
        world.wait_for_soldier(agent, "state", "idle");
        world.long_turns_from_the_start(agent);
        let command = world.command(&["restart", agent]);
        shows_until_the_start(&world, agent, "starting", command);
        if agent == "owl" {
            let _ = works_until_the_end(&world, agent);
        } else {
            stays(&world, agent, "idle");
        }
    }
}

// VERIFIES soldiers:list-shows-the-real-state
#[test]
#[ignore = "The list shows what each soldier does now: needs `agents-army handoff` and `agents-army refresh`"]
fn a_refresh_shows_until_the_next_start() {
    a_refresh_has_a_state_of_its_own();
}

/// A soldier is `refreshing` until its next generation runs.
#[track_caller]
fn a_refresh_has_a_state_of_its_own() {
    let world = World::new();
    world.install_agent(&tells_no_begin("robin"));
    let shop = world.project("shop");
    let _ = world.user_in(&shop.dir, &opens("robin", "robin")).ok();
    world.wait_for_soldier("robin", "state", "idle");
    let robin = world.agent("robin");
    robin.start_turn("Go on in a fresh context.");
    let _ = handoff::ready(&robin, "refresh");
    let _ = robin.run(&["refresh"]).ok();
    world.long_turns_from_the_start("robin");
    let opening = world.hold_the_next_opening(true);
    robin.end_turn();
    opening.wait_until_it_starts();
    stays(&world, "robin", "refreshing");
    opening.go_on();
    wait_for("turn of the next generation", || {
        let state = world.soldier("robin")["state"].clone();
        assert!(state == "refreshing" || state == "working", "{state}");
        (state == "working").then_some(())
    });
    let next = works_until_the_end(&world, "robin");
    assert_ne!(next.pid(), robin.pid());
}

// VERIFIES soldiers:promotion-takes-everything-along
#[test]
#[ignore = "A soldier with a new rank or name keeps all of its work: needs `agents-army promote`"]
fn no_promotion_comes_in_the_first_turn() {
    let world = World::new();
    world.install_agent(&tells_no_begin("robin"));
    world.long_turns_from_the_start("robin");
    let shop = world.project("shop");
    let _ = world.user_in(&shop.dir, &opens("robin", "robin")).ok();
    let words = ["promote", "robin", "lieutenant"];
    let _ = world.user(&words).refused();
    let soldier = world.soldier("robin");
    assert_eq!(soldier["rank"], "worker", "{soldier}");
    assert_eq!(soldier["state"], "working", "{soldier}");
    let robin = works_until_the_end(&world, "robin");
    let _ = world.user(&words).ok();
    assert_eq!(world.soldier("robin")["rank"], "lieutenant");
    assert!(!robin.runs());
}

// VERIFIES soldiers:soldier-comes-back-as-it-was
#[test]
#[ignore = "An ended soldier comes back as it was: needs `agents-army retire` and `agents-army resume`"]
fn soldier_comes_back_as_it_was() {
    let world = World::new();
    world.configure("[places]\ndesktop = \"roost\"\n");
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let folder = shop.dir.display().to_string();
    let words = ["open", "captain", &folder, "--desktop", "3", "--brief", "-"];
    let _ = general.run_with_stdin(&words, BRIEF).ok();
    let captain = world.agent("captain-shop");
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    captain.start_turn("The word is heron.");
    captain.end_turn();
    let conversation = captain.conversation();
    let desktop = |soldier: &str| {
        let window = world.terminal.tab_of(soldier).desktop_window;
        world.desktop.desktop_of(&window)
    };
    assert_eq!(desktop("captain-shop").as_deref(), Some("3"));

    world.terminal.tab_of("captain-shop").close();
    world.wait_for_soldier("captain-shop", "state", "ended");
    world.write(
        "~/.config/agents-army/rules/mine.toml",
        "[a-new-rule]\ntext = \"Drink some water.\"\n",
    );
    let _ = world.user(&["resume", "captain-shop"]).ok();
    let back = world.agent("captain-shop");
    assert_eq!(back.conversation(), conversation);
    assert!(knows(&back, "The word is heron."));
    assert!(back.rules().contains("Drink some water."));
    assert_eq!(desktop("captain-shop").as_deref(), Some("3"));
    let soldier = world.soldier("captain-shop");
    assert_eq!(soldier["rank"], "captain");
    assert_eq!(soldier["superior"], "general");
    assert_eq!(world.soldier("worker-shop")["superior"], "captain-shop");
    assert!(worker.runs());

    // The superior brings a retired soldier back.
    let _ = back.run(&["retire", "worker-shop", "--now"]).ok();
    let _ = back.run(&["resume", "worker-shop"]).ok();
    let again = world.agent("worker-shop");
    assert_eq!(again.conversation(), worker.conversation());
    assert_eq!(world.soldier("worker-shop")["superior"], "captain-shop");
    a_name_in_use_stops_the_return(&world, &shop.dir);

    // Another desktop stays.
    for option in [&["--desktop", "5"][..], &[]] {
        world.terminal.tab_of("captain-shop").close();
        world.wait_for_soldier("captain-shop", "state", "ended");
        let _ = world
            .user(&[&["resume", "captain-shop"], option].concat())
            .ok();
        let _ = world.agent("captain-shop");
        assert_eq!(desktop("captain-shop").as_deref(), Some("5"));
    }
    a_soldier_with_no_terminal_starts_later(&world, &shop.dir);
    opening_that_runs_refuses_a_resume();
}

#[track_caller]
fn opening_that_runs_refuses_a_resume() {
    let world = World::new();
    let shop = world.project("shop");
    let opening = world.hold_the_next_opening(true);
    let words = ["open", "worker", "--new", "--name", "worker-late"];
    let first = world.command(&words).dir(&shop.dir).start();
    opening.wait_until_it_starts();
    let why = |name: &str| {
        let output = world.user(&["resume", name]).ends_with(1);
        output.stderr.replace(name, "<name>")
    };
    // The reason is another one than for a soldier that nobody knows.
    let during_the_opening = why("worker-late");
    assert_ne!(during_the_opening, why("worker-lost"));
    assert!(world.agents().is_empty());

    opening.go_on();
    let _ = first.wait().ends_with(0);
    // Nor is it the one for a soldier that runs.
    assert_ne!(during_the_opening, why("worker-late"));
    assert_eq!(chain(&world), ["worker-late"]);
    assert_eq!(world.agents().len(), 1);
}

/// A new soldier took the name of a retired one.
#[track_caller]
fn a_name_in_use_stops_the_return(world: &World, dir: &Path) {
    let first = world.open("worker-late", "worker", dir);
    let _ = world.user(&["retire", "worker-late", "--now"]).ok();
    let second = world.open("worker-late", "worker", dir);
    let before = chain(world);
    let _ = world
        .user(&["resume", "worker-late"])
        .refused()
        .says("worker-late");
    assert_eq!(chain(world), before);
    assert!(second.runs());
    let mut agents = world.agents().into_iter();
    assert!(!agents.any(|agent| agent.conversation() == first.conversation()));
}

/// No profile fits the terminal, so the soldier waits for one of the user.
#[track_caller]
fn a_soldier_with_no_terminal_starts_later(world: &World, dir: &Path) {
    let captain = world.agent("captain-shop");
    let _ = captain.wait_until_idle();
    fs::remove_file(world.path("~/.config/agents-army/terminals/lark.toml")).unwrap();
    let folder = dir.display().to_string();
    let words = [
        "open", "worker", &folder, "--new", "--name", "far-away", "--brief", "-",
    ];
    let _ = captain.run_with_stdin(&words, BRIEF);
    world.wait_for_soldier("far-away", "state", "starting");
    // It is no interrupted opening, so it also waits after a crash.
    world.service.crash();
    world.service.wait_until_ready();
    assert_eq!(world.soldier("far-away")["state"], "starting");
    let words = ["agents-army", "resume", "far-away"];
    let terminal = world.in_terminal_with(&words, dir, WIDE, &[]);
    let agent = world.agent_on(&terminal);
    assert_eq!(agent.soldier(), Some("far-away"));
    assert!(agent.first_message().contains("Do the work."));
    world.wait_for_soldier("far-away", "state", "idle");
}

// VERIFIES soldiers:adoption-keeps-the-conversation
#[test]
#[ignore = "An adopted soldier keeps its conversation: needs `agents-army adopt`"]
fn adoption_keeps_the_conversation() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = by_hand(&world, &shop.dir);
    let name = world.unknown_soldier(&shop.dir);

    // The command waits for the end of the turn.
    agent.start_turn("One more thing.");
    world.wait_for_soldier(&name, "state", "working");
    let mut adoption = world.command(&["adopt", &name, "captain"]).start();
    never_within(A_MOMENT, "an adoption during a turn", || {
        (!adoption.runs() || !agent.runs() || !chain(&world).is_empty()).then_some(())
    });
    agent.end_turn();
    let _ = adoption.wait().ok();
    assert_eq!(chain(&world), ["captain-shop"]);
    let captain = world.agent("captain-shop");
    assert_eq!(captain.conversation(), agent.conversation());
    assert!(knows(&captain, "The word is heron."));
    assert!(!captain.rules().is_empty());
    let brief = captain.wait_for_message("captain-shop");
    assert!(
        brief.contains(&scratch(&captain).display().to_string()),
        "{brief}"
    );
    let soldier = world.soldier("captain-shop");
    assert_eq!(soldier["rank"], "captain");
    assert_eq!(soldier["superior"], "user");
    world.wait_for_soldier("captain-shop", "state", "idle");
    let output = world.user(&["adopt", "captain-shop", "worker"]).refused();
    let rank = output.text().replace("captain-shop", "");
    assert!(rank.contains("captain"), "{output}");
    assert_eq!(world.soldier("captain-shop")["rank"], "captain");
    assert!(captain.runs());

    // An agent before its first turn, and one that cannot continue.
    world.install_agent(&AgentProfile::new("robin").without("resume"));
    for (project, program, turn) in [("blog", "claude", false), ("wiki", "robin", true)] {
        let project = world.project(project);
        let tab = world.in_lark(&project.dir, &[program]);
        let agent = world.agent_on(tab.main());
        agent.wait_until_idle();
        if turn {
            agent.start_turn("Hello.");
            agent.end_turn();
        }
        let name = world.unknown_soldier(&project.dir);
        let _ = world.user(&["adopt", &name, "captain"]).refused();
        assert!(agent.runs());
        assert_eq!(chain(&world), ["captain-shop"]);
    }
    an_adoption_names_its_agent(&world);
    the_conversation_tells_the_agent(&world);
    a_separate_git_folder_stops_no_adoption(&world, &shop);
}

/// The command runs in another folder, so only the soldier tells its checkout.
#[track_caller]
fn a_separate_git_folder_stops_no_adoption(world: &World, shop: &Project) {
    world.configure("");
    let aside = with_a_separate_git_folder(world, shop, "aside", "~/store/other.git");
    let agent = by_hand(world, &aside);
    let name = world.unknown_soldier(&aside);
    let new = opened(world, || world.user(&["adopt", &name, "captain"]));
    assert_eq!(new, "captain-aside");
    let captain = world.agent("captain-aside");
    assert_eq!(captain.dir(), aside);
    assert_eq!(captain.conversation(), agent.conversation());
    assert_eq!(world.soldier(&new)["dir"], aside.display().to_string());
}

/// The list decides which command an adopted agent gets, and an adoption takes
/// it by itself only where nothing else fits.
#[track_caller]
fn an_adoption_names_its_agent(world: &World) {
    let by_hand = |program: &str, project: &str| {
        let dir = world.project(project).dir;
        let agent = world.agent_on(world.in_lark(&dir, &[program]).main());
        agent.wait_until_idle();
        agent.start_turn("The word is birch.");
        agent.end_turn();
        (world.unknown_soldier(&dir), agent)
    };
    world.install_agent(&AgentProfile::new("codex"));
    world.enable_agent("codex-safe", &["env", "codex"], "codex");
    let (name, agent) = by_hand("codex", "mill");
    let before = chain(world);
    let _ = world
        .user(&["adopt", &name, "captain"])
        .refused()
        .error_says("codex-safe")
        .error_says("env");
    // The profile of `claude` does not count for this process.
    let words = ["adopt", &name, "captain", "--agent", "claude"];
    let _ = world.user(&words).refused().error_says("codex-safe");
    assert!(agent.runs());
    assert_eq!(chain(world), before);
    let words = ["adopt", &name, "captain", "--agent", "codex-safe"];
    let _ = world.user(&words).ok().says("codex-safe").says("env");
    let captain = world.agent("captain-mill");
    assert_eq!(captain.conversation(), agent.conversation());
    assert!(knows(&captain, "The word is birch."));
    assert_eq!(world.soldier("captain-mill")["agent"], "codex-safe");

    // One entry has the profile, so nobody has to name it.
    world.disable_agent("codex-safe");
    let (name, _) = by_hand("codex", "dam");
    let _ = world.user(&["adopt", &name, "captain"]).ok().says("codex");
    assert_eq!(world.soldier("captain-dam")["agent"], "codex");

    world.disable_agent("codex");
    let (name, agent) = by_hand("codex", "lake");
    let _ = world
        .user(&["adopt", &name, "captain"])
        .refused()
        .error_says("codex")
        .error_says("agents.list");
    assert!(agent.runs());
    assert!(!chain(world).contains(&"captain-lake".to_owned()));
}

/// Three profiles fit the process of an agent, and two of them find its
/// conversation. Only these two count, so the agent is unknown, and an adoption
/// takes none of them by itself. The one with `--agent` leaves one profile.
#[track_caller]
fn the_conversation_tells_the_agent(world: &World) {
    let farm = world.project("farm");
    world.install_agent(&AgentProfile::new("finch").process(&["heron"]));
    world.install_agent(&AgentProfile::new("heron"));
    let ibis = AgentProfile::new("ibis").process(&["heron"]);
    world.install_agent(&ibis);
    let text = ibis.toml();
    let same_files = text.replace("~/.ibis/sessions/", "~/.heron/sessions/");
    assert_ne!(same_files, text);
    world.write("~/.config/agents-army/agents/ibis.toml", &same_files);
    world.configure("[agents]\ndefault = \"finch\"\n");
    let agent = world.agent_on(world.in_lark(&farm.dir, &["heron"]).main());
    agent.wait_until_idle();
    agent.start_turn("The word is maple.");
    agent.end_turn();

    let name = world.unknown_soldier(&farm.dir);
    // Before the program finds the conversation, all three count.
    let output = wait_for("refusal that names two agents", || {
        let output = world.user(&["adopt", &name, "captain"]).refused();
        (!output.text().contains("finch")).then_some(output)
    });
    let _ = output.error_says("heron").error_says("ibis");
    assert_eq!(unknown_agent(world, &farm.dir), "unknown");
    assert!(agent.runs());
    let words = ["adopt", &name, "captain", "--agent", "heron"];
    let _ = world.user(&words).ok();
    let captain = world.agent("captain-farm");
    assert_eq!(captain.program(), "heron");
    assert_eq!(captain.conversation(), agent.conversation());
    assert!(knows(&captain, "The word is maple."));
    assert_eq!(world.soldier("captain-farm")["agent"], "heron");
}

/// The old process runs until the end of its turn, and the next generation
/// starts after it.
#[track_caller]
fn a_refresh_ends_the_old_process_first(world: &World, old: &Agent) {
    let beside = world.unsaved_text_beside("captain-blog", "buy red ink");
    old.start_turn("Go on in a fresh context.");
    let _ = old.run(&["handoff", "new"]).ok();
    let _ = old.run_with_stdin(&["handoff", "story", "-"], STORY).ok();
    let _ = old.run(&["refresh"]).ok();
    assert!(old.runs());
    old.end_turn();
    let next = wait_for("next generation", || {
        let agent = world.agent("captain-blog");
        (agent.pid() != old.pid()).then_some(agent)
    });
    assert!(!is_running(old.pid()), "two processes for one soldier");
    assert_ne!(next.conversation(), old.conversation());
    world.wait_for_soldier("captain-blog", "state", "idle");
    assert_eq!(world.soldier("captain-blog")["generation"], 2);
    // What the user started beside the agent runs on.
    assert_eq!(beside.end(), None);
    assert!(beside.screen().contains("buy red ink"));
}

/// The part of the tab with the agent closes, and the other part stays.
#[track_caller]
fn a_retirement_ends_only_the_agent(world: &World) {
    let old = world.agent("captain-blog");
    let beside = world.unsaved_text_beside("captain-blog", "buy blue ink");
    let _ = world.user(&["retire", "captain-blog", "--now"]).ok();
    assert!(!chain(world).iter().any(|name| name == "captain-blog"));
    assert!(!is_running(old.pid()));
    assert_eq!(beside.end(), None);
    assert!(beside.screen().contains("buy blue ink"));
}

/// No profile knows the terminal where the user opens this soldier.
#[track_caller]
fn a_terminal_out_of_reach_stops_the_change(world: &World) {
    let words = ["agents-army", "open", "worker", "--name", "far-away"];
    let wiki = world.project("wiki");
    let terminal = world.in_terminal_with(&words, &wiki.dir, WIDE, &[]);
    let agent = world.agent_on(&terminal);
    world.wait_for_soldier("far-away", "state", "idle");
    let conversation = agent.conversation();
    for words in [
        &["restart", "far-away"][..],
        &["promote", "far-away", "lieutenant"],
    ] {
        let output = world.user(words).refused().says("agents-army resume");
        assert!(output.text().contains("far-away"), "{output}");
        // The step before it is to end the agent in its terminal.
        assert!(output.text().to_lowercase().contains("end"), "{output}");
        assert!(agent.runs());
        let soldier = world.soldier("far-away");
        assert_eq!(soldier["rank"], "worker");
        assert_eq!(soldier["state"], "idle");
    }

    // The two steps bring the same conversation back.
    agent.end();
    world.wait_for_soldier("far-away", "state", "ended");
    let _ = world.user(&["resume", "far-away"]).ok();
    let back = world.agent("far-away");
    assert_ne!(back.pid(), agent.pid());
    assert_eq!(back.conversation(), conversation);
}

/// The old process ends after the accepted refresh, so the refresh waits for the
/// two steps of the user.
#[track_caller]
fn a_refresh_waits_for_its_terminal(world: &World) {
    let words = ["agents-army", "open", "worker", "--name", "far-refresh"];
    let moss = world.project("moss");
    let terminal = world.in_terminal_with(&words, &moss.dir, WIDE, &[]);
    let agent = world.agent_on(&terminal);
    world.wait_for_soldier("far-refresh", "state", "idle");
    agent.start_turn("Go on in a fresh context.");
    let _ = agent.run(&["handoff", "new"]).ok();
    let _ = agent.run_with_stdin(&["handoff", "story", "-"], STORY).ok();
    let _ = agent.run(&["refresh"]).ok();
    agent.end_turn();
    let item = world.wait_for_item("stuck", Some("far-refresh"));
    assert_eq!(item["title"], "terminal: agents-army resume far-refresh");
    let inbox = world.in_terminal(&["agents-army", "inbox", item["id"].as_str().unwrap()]);
    let _ = inbox.wait_until("both steps", |screen| {
        let mut words = screen.split(|sign: char| !sign.is_alphabetic());
        let ends = words.any(|word| word.eq_ignore_ascii_case("end"));
        ends && screen.contains("agents-army resume far-refresh")
    });
    inbox.close();
    assert!(agent.runs());
    assert_eq!(world.soldier("far-refresh")["generation"], 1);

    agent.end();
    world.wait_for_soldier("far-refresh", "state", "ended");
    let _ = world.user(&["resume", "far-refresh"]).ok();
    let next = world.agent("far-refresh");
    assert_ne!(next.conversation(), agent.conversation());
    world.wait_for_soldier("far-refresh", "state", "idle");
    assert_eq!(world.soldier("far-refresh")["generation"], 2);
}

// VERIFIES soldiers:soldier-comes-back-as-it-was
#[test]
#[ignore = "An ended soldier comes back as it was: needs `agents-army retire`, `agents-army resume`, and `agents-army promote`"]
fn a_return_finds_the_superior_by_its_name() {
    let world = World::new();
    let shop = world.project("shop");
    let farm = world.project("farm");
    let retire = |name: &str| {
        let _ = world.user(&["retire", name, "--now"]).ok();
    };
    // The refusal names the superior that is missing.
    let refused = |name: &str, superior: &str| {
        let before = chain(&world);
        let _ = world.user(&["resume", name]).refused().says(superior);
        assert_eq!(chain(&world), before);
    };
    let returns_under = |name: &str, superior: &str| {
        let _ = world.user(&["resume", name]).ok();
        assert_eq!(world.soldier(name)["superior"], superior);
        assert!(world.agent(name).runs());
    };

    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    retire("worker-shop");
    retire("captain-shop");
    refused("worker-shop", "captain-shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    returns_under("worker-shop", "captain-shop");

    let general = world.open("general", "general", &shop.dir);
    let barn = world.project("barn");
    for (name, project) in [("captain-farm", &farm), ("captain-barn", &barn)] {
        let _ = world.open_under(&general, name, "captain", &project.dir);
        retire(name);
    }
    retire("general");
    refused("captain-farm", "general");

    // The name `general` stands for the general, whatever its name is.
    let words = ["open", "aide", "--scope", "News", "--superior", "user"];
    let aide = opened(&world, || world.user(&words));
    let promote = || world.user(&["promote", &aide, "general"]);
    wait_for("end of the turn", || (promote().code == 0).then_some(()));
    assert_ne!(aide, "general");
    returns_under("captain-farm", &aide);
    // Also an ended one counts, until it is in the archive.
    world.agent(&aide).end();
    world.wait_for_soldier(&aide, "state", "ended");
    returns_under("captain-barn", &aide);
}

// VERIFIES soldiers:soldier-comes-back-as-it-was
#[test]
#[ignore = "An ended soldier comes back as it was: needs `agents-army resume` and the failure of an opening whose agent ends at once"]
fn a_message_comes_with_the_return() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    worker.start_turn("Look at the door.");
    worker.end_turn();
    let end = |agent: &Agent| {
        agent.end();
        world.wait_for_soldier("worker-shop", "state", "ended");
    };
    end(&worker);
    let resume = ["resume", "worker-shop", "--message", "-"];
    let known = world.agents().len();
    // A soldier starts its text with its state, here as in each other message.
    for text in ["paint it red", "", "\n"] {
        let _ = captain.run_with_stdin(&resume, text).refused();
        assert_eq!(world.soldier("worker-shop")["state"], "ended");
        assert_eq!(world.agents().len(), known);
    }

    // A failed resume sends nothing.
    world.program_fails("claude", "Please log in");
    let text = "order: feed the swans";
    let _ = captain.run_with_stdin(&resume, text).failed();
    world.program_works("claude");
    let text = "order: paint it red\n  and let it dry";
    let _ = captain.run_with_stdin(&resume, text).ok();
    let worker = world.agent("worker-shop");
    let message = worker.wait_for_message("paint it red");
    let first = message.lines().next().unwrap();
    assert!(first.contains(" from captain-shop, captain"), "{message}");
    assert!(message.contains(&marked(text)), "{message}");
    let _ = worker.wait_until_idle();
    world.wait_for_soldier("worker-shop", "state", "idle");
    assert!(!knows(&worker, "feed the swans"));
    let sent = captain.run(&["message", "list", "--json"]).ok();
    let _ = sent.says("paint it red").never_says("feed the swans");

    end(&worker);
    let command = world.command(&resume).stdin("mind the wet paint");
    let _ = command.in_a_terminal().run().ok();
    let worker = world.agent("worker-shop");
    let message = worker.wait_for_message("mind the wet paint");
    let first = message.lines().next().unwrap();
    assert!(first.contains(" from user"), "{message}");
}

// VERIFIES soldiers:adoption-keeps-the-conversation
#[test]
#[ignore = "An adopted soldier keeps its conversation: needs `agents-army adopt`"]
fn an_adoption_cuts_no_turn_after_a_start() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = by_hand(&world, &shop.dir);
    agent.start_turn("One more thing.");
    world.wait_for_soldier(&world.unknown_soldier(&shop.dir), "state", "working");
    world.service.stop();
    world.start_service();

    // The state shows as unknown, and the turn still runs.
    let name = world.unknown_soldier(&shop.dir);
    world.wait_for_soldier(&name, "state", "unknown");
    let mut adoption = world.command(&["adopt", &name, "captain"]).start();
    never_within(Duration::from_secs(2), "an adoption during a turn", || {
        (!adoption.runs() || !agent.runs() || !chain(&world).is_empty()).then_some(())
    });
    agent.end_turn();
    let _ = adoption.wait().ok();
    assert_eq!(chain(&world), ["captain-shop"]);
    let captain = world.agent("captain-shop");
    assert_eq!(captain.conversation(), agent.conversation());
}

// VERIFIES soldiers:adoption-keeps-the-conversation
#[test]
#[ignore = "An adopted soldier keeps its conversation: needs `agents-army adopt`"]
fn an_adoption_waits_for_a_turn_that_no_service_saw() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin").tells_that_it_rests());
    let shop = world.project("shop");
    let tab = world.in_lark(&shop.dir, &["robin"]);
    let agent = world.agent_on(tab.main());
    agent.wait_until_idle();
    agent.start_turn("The word is heron.");
    agent.end_turn();
    let name = world.unknown_soldier(&shop.dir);
    world.wait_for_soldier(&name, "state", "idle");

    world.service.stop();
    agent.start_turn("One more thing.");
    let entry = json!({ "id": agent.conversation(), "alive": "yes", "state": "works" });
    let states = json!({ "sessions": [entry] }).to_string();
    world.write("~/.robin/states.json", &states);
    world.start_service();
    let name = world.unknown_soldier(&shop.dir);
    let mut adoption = world.command(&["adopt", &name, "captain"]).start();
    never_within(Duration::from_secs(2), "an adoption during a turn", || {
        (!adoption.runs() || !agent.runs() || !chain(&world).is_empty()).then_some(())
    });
    agent.end_turn();
    let _ = adoption.wait().ok();
    let captain = world.agent("captain-shop");
    assert_eq!(captain.conversation(), agent.conversation());
    assert!(knows(&captain, "One more thing."));
}

// VERIFIES soldiers:adoption-keeps-the-conversation
#[test]
#[ignore = "An adopted soldier keeps its conversation: needs `agents-army retire` and `agents-army adopt`"]
fn an_adoption_needs_a_known_conversation() {
    let world = World::new();
    let general = world.open("general", "general", &world.project("shop").dir);
    let robin = AgentProfile::new("robin").without("fields.conversation");
    world.install_agent(&robin);
    let blog = world.project("blog");
    let agent = world.agent_on(world.in_lark(&blog.dir, &["robin"]).main());
    agent.wait_until_idle();
    agent.start_turn("The word is heron.");
    agent.end_turn();
    let unknown = world.unknown_soldier(&blog.dir);
    let known = chain(&world);
    let output = world.user(&["adopt", &unknown, "captain"]).refused();
    let _ = output.error_says("agents-army adopt --conversation");
    assert!(agent.runs());
    assert_eq!(chain(&world), known);

    // The user learns which soldier had the conversation before.
    let wiki = world.project("wiki");
    let first = world.open("captain-wiki", "captain", &wiki.dir);
    first.start_turn("The word is wren.");
    first.end_turn();
    world.wait_for_soldier("captain-wiki", "state", "idle");
    let _ = world.user(&["retire", "captain-wiki", "--now"]).ok();
    let by_hand = service::continues(&world, &wiki.dir, &first.conversation());
    let unknown = world.unknown_soldier(&wiki.dir);
    let action = format!("adopt {unknown} worker general");
    let output = general.run(&["ask", "--authorize", &action]).ok();
    let id = output.stdout.trim().strip_prefix("id=").unwrap();
    let mut items = world.pending().into_iter();
    let item = items.find(|item| item["id"] == id).unwrap();
    let title = item["title"].as_str().unwrap();
    assert!(title.contains("captain-wiki"), "{item}");
    let _ = world.user(&["answer", id, "1"]).ok();
    let words = [
        "adopt",
        &unknown,
        "worker",
        "--superior",
        "general",
        "--name",
        "worker-wiki",
        "--order",
        id,
    ];
    let _ = general.run(&words).ok().says("captain-wiki");
    assert!(!by_hand.runs());
    let adopted = world.agent("worker-wiki");
    assert_eq!(adopted.conversation(), first.conversation());
}

// VERIFIES soldiers:one-process-for-one-conversation
#[test]
#[ignore = "One conversation has one process: needs `agents-army restart`, `agents-army retire`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, `agents-army handoff`, `agents-army refresh`, and the dashboard"]
fn one_process_for_one_conversation() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let ended_before = |old: &Agent, new: &Agent| {
        assert_ne!(old.pid(), new.pid());
        assert_eq!(old.conversation(), new.conversation());
        assert!(!is_running(old.pid()), "two processes for one conversation");
        let same = world
            .agents()
            .into_iter()
            .filter(|agent| agent.conversation() == new.conversation());
        assert_eq!(same.count(), 1);
    };

    // No profile knows this terminal.
    let terminal = world.in_terminal_with(&["claude"], &shop.dir, WIDE, &[]);
    let agent = world.agent_on(&terminal);
    agent.wait_until_idle();
    agent.start_turn("The word is heron.");
    agent.end_turn();
    let conversation = agent.conversation();
    let name = world.unknown_soldier(&shop.dir);
    let _ = world
        .user(&["adopt", &name, "captain"])
        .refused()
        .says("agents-army adopt")
        .says("--conversation")
        .says(&conversation);
    assert!(agent.runs());
    assert!(chain(&world).is_empty());

    // The two steps of the user.
    agent.end();
    let words = [
        "adopt",
        "--conversation",
        &conversation,
        "--agent",
        "claude",
        "captain",
    ];
    let _ = world.user_in(&shop.dir, &words).ok();
    let captain = world.agent("captain-shop");
    ended_before(&agent, &captain);
    assert!(knows(&captain, "The word is heron."));

    let by_hand = by_hand(&world, &blog.dir);
    let name = world.unknown_soldier(&blog.dir);
    let words = ["adopt", &name, "worker", "--name", "worker-blog"];
    let _ = world.user(&words).ok();
    let adopted = world.agent("worker-blog");
    ended_before(&by_hand, &adopted);
    world.wait_for_soldier("worker-blog", "state", "idle");

    let _ = world.user(&["restart", "worker-blog"]).ok();
    let restarted = world.agent("worker-blog");
    ended_before(&adopted, &restarted);
    world.wait_for_soldier("worker-blog", "state", "idle");

    let words = [
        "promote",
        "worker-blog",
        "captain",
        "--name",
        "captain-blog",
    ];
    let _ = world.user(&words).ok();
    let promoted = world.agent("captain-blog");
    ended_before(&restarted, &promoted);

    a_refresh_ends_the_old_process_first(&world, &promoted);
    a_retirement_ends_only_the_agent(&world);
    a_terminal_out_of_reach_stops_the_change(&world);
    a_refresh_waits_for_its_terminal(&world);
}

// VERIFIES soldiers:conversation-stays-in-its-folder
#[test]
#[ignore = "A soldier keeps its folder with its conversation: needs `agents-army adopt` and `agents-army promote`"]
fn conversation_stays_in_its_folder() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let cart = shop.worktree("cart");
    let names_the_home = |output: Output| {
        let output = output.refused().says("agents-army open");
        let text = output.text().replace("shop@login", "");
        let text = text.replace("shop@cart", "");
        assert!(text.contains("Projects/shop"), "{output}");
    };

    let worker = world.open("worker-login", "worker", &login);
    names_the_home(world.user(&["promote", "worker-login", "captain"]));
    assert_eq!(world.soldier("worker-login")["rank"], "worker");
    assert!(worker.runs());

    let agent = by_hand(&world, &cart);
    let name = world.unknown_soldier(&cart);
    names_the_home(world.user(&["adopt", &name, "captain"]));
    assert!(agent.runs());
    assert_eq!(chain(&world), ["worker-login"]);
}

// VERIFIES soldiers:promotion-takes-everything-along
#[test]
#[ignore = "A soldier with a new rank or name keeps all of its work: needs `agents-army task start`, `agents-army task show`, `agents-army promote`, `agents-army move`, `agents-army handoff`, `agents-army script`, and `agents-army run`"]
fn promotion_takes_everything_along() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("The word is heron.");
    worker.end_turn();
    let question = worker.ask("Which way?");
    worker.send_script("push-the-login", &["push"]);
    let _ = worker.run(&["handoff", "new", "--for", "reboot"]).ok();
    let _ = world
        .user(&["message", "worker-shop", "info: the shop moves"])
        .ok();
    let has_the_message = |agent: &Agent| {
        let list = agent.run(&["message", "list", "--json"]).ok().json();
        let messages = list["messages"].as_array().unwrap();
        messages
            .iter()
            .any(|message| message["first_line"] == "info: the shop moves")
    };
    assert!(has_the_message(&worker));
    let handoffs = |agent: &Agent| {
        let list = agent.run(&["handoff", "list", "--json"]).ok().json();
        list["handoffs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|handoff| handoff["id"].clone())
            .collect::<Vec<_>>()
    };
    let before = handoffs(&worker);
    assert_eq!(before.len(), 1);
    world.wait_for_soldier("worker-shop", "state", "idle");

    let words = [
        "promote",
        "worker-shop",
        "captain",
        "--name",
        "captain-shop",
    ];
    fs::write(scratch(&worker).join("notes.txt"), "The form is red.").unwrap();
    // The program refuses it at once during a turn.
    worker.start_turn("One more thing.");
    world.wait_for_soldier("worker-shop", "state", "working");
    let soldier = world.soldier("worker-shop");
    let _ = world.user(&words).refused();
    assert_eq!(world.soldier("worker-shop"), soldier);
    assert_eq!(chain(&world), ["worker-shop"]);
    assert!(worker.runs());
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");

    let _ = world.user(&words).ok();
    assert_eq!(chain(&world), ["captain-shop"]);
    let captain = world.agent("captain-shop");
    let notes = fs::read_to_string(scratch(&captain).join("notes.txt"));
    assert_eq!(notes.unwrap(), "The form is red.");
    assert_eq!(captain.conversation(), worker.conversation());
    assert!(knows(&captain, "The word is heron."));
    assert_eq!(handoffs(&captain), before);
    assert!(has_the_message(&captain));

    let _ = world.user(&["answer", &question, "2"]).ok();
    let _ = captain.wait_for_message("the second way");
    let _ = world
        .user(&["run", "captain-shop/push-the-login", "--yes"])
        .ok();
    let _ = captain.wait_for_message("push-the-login");

    // The tasks and the subordinates stay with a new name.
    add_task(&captain, "add-login");
    let _ = captain.run(&["task", "start", "add-login"]).ok();
    let other = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    world.wait_for_soldier("captain-shop", "state", "idle");
    let words = ["promote", "captain-shop", "captain", "--name", "head-shop"];
    let _ = world.user(&words).ok();
    let head = world.agent("head-shop");
    assert_eq!(task_status(&head, "add-login"), "doing");
    for soldier in ["worker-add-login", "lieutenant-shop"] {
        assert_eq!(world.soldier(soldier)["superior"], "head-shop");
    }

    // No lieutenant stands under a lieutenant.
    world.wait_for_soldier("head-shop", "state", "idle");
    let _ = world
        .user(&["promote", "head-shop", "lieutenant"])
        .refused()
        .says("lieutenant-shop");
    assert_eq!(world.soldier("head-shop")["rank"], "captain");
    assert!(head.runs());
    assert!(other.runs());
    drop(world);
    a_general_can_have_another_name();
}

/// A promotion changes no name by itself, and `general` stands for the general
/// with each name.
#[track_caller]
fn a_general_can_have_another_name() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("general", "general", &shop.dir);
    let before = world.soldier("general");
    let words = ["promote", "general", "aide", "--superior", "user"];
    for more in [
        &["--scope", "News"][..],
        &["--scope", "News", "--name", "general"],
        &["--name", "aide-news"],
    ] {
        let _ = world.user(&[&words[..], more].concat()).ends_with(2);
        assert_eq!(world.soldier("general"), before, "after {more:?}");
    }
    let more = ["--scope", "News", "--name", "aide-news"];
    let _ = world.user(&[&words[..], &more].concat()).ok();
    assert_eq!(chain(&world), ["aide-news"]);

    let promote = || world.user(&["promote", "aide-news", "general"]);
    wait_for("end of the turn", || (promote().code == 0).then_some(()));
    assert_eq!(chain(&world), ["aide-news"]);
    assert_eq!(world.soldier("aide-news")["rank"], "general");
    let words = ["open", "captain", "--superior", "general"];
    let first = opened(&world, || world.user_in(&shop.dir, &words));
    assert_eq!(world.soldier(&first)["superior"], "aide-news");
    let farm = world.project("farm");
    let second = opened(&world, || world.user_in(&farm.dir, &["open", "captain"]));
    assert_eq!(world.soldier(&second)["superior"], "user");
    let _ = world.user(&["move", &second, "general"]).ok();
    assert_eq!(world.soldier(&second)["superior"], "aide-news");
}

// VERIFIES soldiers:failed-change-restores-the-soldier
#[test]
#[ignore = "A failed change leaves the soldier as it was: needs `agents-army restart`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, the dashboard, and the failure of an opening whose agent ends at once"]
fn failed_change_restores_the_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("The word is heron.");
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let by_hand = by_hand(&world, &blog.dir);
    let name = world.unknown_soldier(&blog.dir);
    world.program_fails("claude", "Please log in");

    let words = [
        "promote",
        "worker-shop",
        "captain",
        "--name",
        "captain-shop",
    ];
    let failed = world.user(&words).refused();
    let _ = failed.says("agents-army resume").says("worker-shop");
    assert_eq!(chain(&world), ["worker-shop"]);
    let soldier = world.soldier("worker-shop");
    assert_eq!(soldier["rank"], "worker");
    assert_eq!(soldier["state"], "ended");

    // An adopted soldier had no rank before, so its own command brings it back.
    let _ = world
        .user(&["adopt", &name, "captain"])
        .refused()
        .says(&by_hand.conversation());
    assert_eq!(chain(&world), ["worker-shop"]);

    world.program_works("claude");
    let _ = world.user(&["resume", "worker-shop"]).ok();
    let back = world.agent("worker-shop");
    assert_eq!(back.conversation(), worker.conversation());
    assert!(knows(&back, "The word is heron."));
    world.wait_for_soldier("worker-shop", "state", "idle");
    world.program_fails("claude", "Please log in");
    let failed = world.user(&["restart", "worker-shop"]).refused();
    let _ = failed.says("agents-army resume").says("worker-shop");
    assert_eq!(world.soldier("worker-shop")["state"], "ended");
    let item = world.wait_for_item("stuck", Some("worker-shop"));
    let inbox = world.in_terminal(&["agents-army", "inbox", item["id"].as_str().unwrap()]);
    let _ = inbox.shows("agents-army resume worker-shop");
    inbox.close();
    world.program_works("claude");
    a_folder_that_is_gone_ends_nothing(&world, &shop);
}

#[track_caller]
fn a_folder_that_is_gone_ends_nothing(world: &World, shop: &Project) {
    let captain = world.open("captain-tea", "captain", &shop.dir);
    let login = shop.worktree("login");
    let worker = world.open_under(&captain, "worker-login", "worker", &login);
    fs::remove_dir_all(&login).unwrap();
    let output = captain.run(&["restart", "worker-login"]);
    assert_ne!(output.code, 0, "{output}");
    let _ = output.error_says(&login.to_string_lossy());
    assert!(worker.runs());
    assert_eq!(world.agent("worker-login").pid(), worker.pid());
}

const STORY: &str = "## Goal\n\nThe login works.\n\n## Done\n\nThe form.\n\n\
    ## Findings\n\nThe word is heron.\n\n\
    ## Orders that bind\n\nNone\n\n## Running work\n\nNone\n\n\
    ## Next steps\n\n1. The button.\n\n\
    ## Words of the user\n\nNone\n";

/// The command names the earlier soldier of a name, and where its records are.
#[track_caller]
fn names_the_records(world: &World, output: Output, name: &str) {
    assert_eq!(output.code, 0, "{output}");
    let home = world.path("~/").display().to_string();
    let words = output.stderr.split_whitespace().map(|word| {
        word.trim_matches(|sign: char| !sign.is_alphanumeric() && sign != '/' && sign != '~')
    });
    let mut paths = words.map(|word| {
        let below = |rest| Path::new(&home).join(rest);
        word.strip_prefix("~/")
            .map_or_else(|| PathBuf::from(word), below)
    });
    let named = paths.any(|path| path.is_absolute() && path.exists());
    assert!(named, "no place of the records in {output}");
    let _ = output.error_says(name);
}

/// An adoption and a promotion can give the name of a retired soldier too.
#[track_caller]
fn changed_name_starts_empty(world: &World) {
    let tea = world.project("tea");
    let retire = || {
        let _ = world.user(&["retire", "worker-tea", "--now"]).ok();
    };
    let first = world.open("worker-tea", "worker", &tea.dir);
    let _ = first.run(&["handoff", "new"]).ok();
    retire();
    let is_empty = || {
        world.wait_for_soldier("worker-tea", "state", "idle");
        let agent = world.agent("worker-tea");
        let list = agent.run(&["handoff", "list", "--json"]).ok().json();
        assert_eq!(list["handoffs"], serde_json::json!([]));
    };

    let _ = by_hand(world, &tea.dir);
    let unknown = world.unknown_soldier(&tea.dir);
    let words = ["adopt", &unknown, "worker", "--name", "worker-tea"];
    names_the_records(world, world.user(&words), "worker-tea");
    is_empty();
    retire();

    let _ = world.open("captain-tea", "captain", &tea.dir);
    let words = ["promote", "captain-tea", "worker", "--name", "worker-tea"];
    names_the_records(world, world.user(&words), "worker-tea");
    is_empty();
}

// VERIFIES soldiers:old-name-starts-empty
#[test]
#[ignore = "A reused name starts empty: needs `agents-army retire`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, `agents-army handoff`, `agents-army script`, and `agents-army run`"]
fn old_name_starts_empty() {
    let world = World::new();
    let shop = world.project("shop");
    let first = world.open("worker-shop", "worker", &shop.dir);
    let _ = first.run(&["handoff", "new"]).ok();
    let _ = first.run_with_stdin(&["handoff", "story", "-"], STORY).ok();
    let list = first.run(&["handoff", "list", "--json"]).ok().json();
    let handoff = list["handoffs"][0]["id"].as_str().unwrap().to_owned();
    let question = first.ask("Which way to the shop?");
    let script = first.send_script("push-it", &["true"]);
    let _ = world.user(&["retire", "worker-shop", "--now"]).ok();
    assert!(chain(&world).is_empty());

    let words = ["open", "worker", "--new", "--name", "worker-shop"];
    names_the_records(&world, world.user_in(&shop.dir, &words), "worker-shop");
    let second = world.agent("worker-shop");
    let _ = second.wait_until_idle();
    assert_ne!(second.conversation(), first.conversation());
    let list = second.run(&["handoff", "list", "--json"]).ok().json();
    assert_eq!(list["handoffs"], serde_json::json!([]));
    for message in second.messages() {
        assert!(!message.contains("heron"), "{message}");
    }
    assert_eq!(world.soldier("worker-shop")["generation"], 1);

    let _ = world
        .user(&["handoff", "show", &handoff])
        .ok()
        .says("The word is heron.");

    // The question and the script of the first one stay with it.
    let other = second.send_script("push-it", &["true"]);
    assert_ne!(other, script);
    for id in [&script, &other] {
        let items = world.pending();
        assert!(items.iter().any(|item| item["id"] == **id), "{items:?}");
    }
    let _ = world.user(&["answer", &question, "1"]).ok();
    never_within(A_MOMENT, "an answer for the second soldier", || {
        let messages = second.messages();
        let got = messages.iter().any(|text| text.contains("the first way"));
        got.then_some(messages)
    });
    // Only the script of the first one waits then.
    let _ = second.run(&["script", "withdraw", "push-it"]).ok();
    let run = world.user(&["run", "--yes"]).ok();
    never_within(A_MOMENT, "a result for the second soldier", || {
        let messages = second.messages();
        let got = messages.iter().any(|text| text.contains("push-it"));
        got.then(|| (messages, run.text()))
    });

    // Of two retired ones, the last one comes back.
    let _ = world.user(&["retire", "worker-shop", "--now"]).ok();
    let _ = world.user(&["resume", "worker-shop"]).ok();
    let back = world.agent("worker-shop");
    assert_eq!(back.conversation(), second.conversation());
    changed_name_starts_empty(&world);
    drop(world);
    the_tasks_of_an_ended_captain_go_over();
}

// VERIFIES soldiers:old-name-starts-empty
#[test]
#[ignore = "A reused name starts empty: needs `agents-army handoff`"]
fn a_fresh_soldier_takes_the_tasks_over() {
    the_tasks_of_an_ended_captain_go_over();
}

/// An opening with `--new` takes the name of a captain that ended.
#[track_caller]
fn the_tasks_of_an_ended_captain_go_over() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-login", "worker", &shop.dir);
    let other = world.open("captain-blog", "captain", &blog.dir);
    add_task(&captain, "add-login");
    add_task(&captain, "add-logout");
    let handoff = handoff::ready(&captain, "refresh");
    captain.end();
    captain.wait_for_the_end();
    world.wait_for_soldier("captain-shop", "state", "ended");

    let (below, outside) = ("info: the form is ready", "info: the blog is ready");
    let _ = worker.run(&["message", "captain-shop", below]).ok();
    let _ = other.run(&["message", "captain-shop", outside]).ok();
    let id_of = |agent: &Agent, line: &str| {
        let list = agent.run(&["message", "list", "--json"]).ok().json();
        let mut all = list["messages"].as_array().unwrap().iter();
        let entry = all.rfind(|entry| entry["first_line"] == line).unwrap();
        entry["id"].as_str().unwrap().to_owned()
    };
    let (id_below, id_outside) = (id_of(&worker, below), id_of(&other, outside));

    let opened = world.user_in(&shop.dir, &["open", "captain", "--new"]).ok();
    let value = |key: &str| {
        let mut lines = opened.stdout.lines();
        let value = lines.find_map(|line| line.strip_prefix(&format!("{key}=")));
        value.unwrap_or_else(|| panic!("no `{key}` in {opened}"))
    };
    assert_eq!(value("open_tasks"), "2");
    let left: Vec<&str> = value("not_delivered").split_whitespace().collect();
    assert!(left.contains(&id_outside.as_str()), "{left:?}");
    assert!(!left.contains(&id_below.as_str()), "{left:?}");

    let fresh = world.agent("captain-shop");
    assert_ne!(fresh.pid(), captain.pid());
    assert_ne!(fresh.conversation(), captain.conversation());
    let _ = fresh.wait_for_message("the form is ready");
    let first = fresh.first_message();
    assert!(
        first.contains(&format!("agents-army handoff show {handoff}")),
        "{first}"
    );
    let list = fresh.run(&["task", "list"]).ok();
    let _ = list.says("add-login").says("add-logout");
    never_within(A_MOMENT, "message for the ended soldier", || {
        let texts = fresh.messages().join("\n");
        texts.contains(outside).then_some(texts)
    });

    // It reads the story and the log of the last handoff, and nothing more of it.
    let words = ["handoff", "show", &handoff];
    let _ = fresh.run(&words).ok().says("the word heron");
    let _ = fresh
        .run(&[&words[..], &["--file", "log.md"]].concat())
        .ok();
    for file in ["conversation", "state.json"] {
        let output = fresh
            .run(&[&words[..], &["--file", file]].concat())
            .ends_with(1);
        assert!(output.stdout.is_empty(), "{output}");
    }
    let story = ["handoff", "story", "--id", &handoff, "-"];
    let _ = fresh.run_with_stdin(&story, STORY).failed();
    assert_eq!(world.soldier("captain-shop")["generation"], 1);
}
