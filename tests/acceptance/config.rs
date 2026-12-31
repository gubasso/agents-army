//! The rules of `docs/specs/SPEC-config.md`.

use std::fs::{self, Permissions, read_dir, set_permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::places::{ended_after, slow, slow_commands_ended};
use crate::support::{
    Agent, AgentProfile, BRIEF, Output, Project, Snapshot, WIDE, World, wait_for, wait_up_to,
};

const CONFIG: &str = "~/.config/agents-army/config.toml";

/// The line of `doctor config` about a mistake that stops everything.
const NOTHING_NEW: &str = "Nothing new uses these values until the mistake is gone.";

/// Whether a text names a file, and a line of it outside its path.
#[track_caller]
fn names_the_line(output: &Output, file: &Path, line: u32) {
    let text = output.text();
    let file = file.display().to_string();
    assert!(text.contains(&file), "no `{file}` in {output}");
    let rest = text.replace(&file, "");
    let mut numbers = rest.split(|sign: char| !sign.is_ascii_digit());
    assert!(
        numbers.any(|number| number == line.to_string()),
        "no line {line} in {output}"
    );
}

/// The settings of `config list --json` or `config get --json`.
#[track_caller]
fn settings(output: &Output) -> Vec<Value> {
    let json = output.json();
    json["settings"]
        .as_array()
        .unwrap_or_else(|| panic!("no list `settings` in {output}"))
        .clone()
}

/// The lines of `config list` with this key.
fn lines_of<'a>(output: &'a Output, key: &str) -> Vec<&'a str> {
    let start = format!("{key}=");
    output
        .stdout
        .lines()
        .filter(|line| {
            line.split('\t')
                .nth(2)
                .is_some_and(|value| value.starts_with(&start))
        })
        .collect()
}

/// A bare git folder `~/Projects/<name>/.bare`, which a `.git` file beside it
/// names, and one folder for each worktree. The last one is `login`.
#[track_caller]
fn bare_with_worktrees(world: &World, of: &Project, name: &str) -> PathBuf {
    let root = world.path(&format!("~/Projects/{name}"));
    let bare = root.join(".bare").display().to_string();
    of.git(&["clone", "--quiet", "--bare", ".", &bare]);
    fs::write(root.join(".git"), "gitdir: ./.bare\n").unwrap();
    let login = root.join("login").display().to_string();
    let words = ["worktree", "add", "--quiet", "-b", "login", &login];
    of.git_in(&root, &words);
    root
}

/// The repository `of` as the submodule `lib` of a project.
#[track_caller]
fn submodule(project: &Project, of: &Project) -> PathBuf {
    let from = of.dir.display().to_string();
    let allow = "protocol.file.allow=always";
    project.git(&["-c", allow, "submodule", "--quiet", "add", &from, "lib"]);
    project.dir.join("lib")
}

/// The path of a section of a project stands for its repository with all of
/// its worktrees. A `*` stands for any text, a `/` included. A bare repository is
/// no project, so no path stands for a worktree of it.
#[track_caller]
fn a_path_stands_for_its_repository(world: &World, shop: &Project, login: &Path) {
    let deep = world.project_at("~/Projects/deep/shop");
    let seal = world.project("seal");
    let lib = submodule(shop, &seal);
    let proj = bare_with_worktrees(world, &seal, "proj");
    let of_proj = proj.join("login");
    let folders = [
        ("shop", shop.dir.as_path()),
        ("shop@login", login),
        ("deep/shop", &deep.dir),
        ("seal", &seal.dir),
        ("shop/lib", &lib),
        ("proj/login", &of_proj),
    ];
    let all = ["shop", "shop@login", "deep/shop", "seal", "shop/lib"];
    let one = |path: &str| format!("[projects.\"{path}\"]\nagent = \"codex\"\n");
    let longer = "[projects.\"~/Projects/shop\"]\nagent = \"pi\"\n";
    let shorter = one("~/Projects/s*");
    // The sections, then the folders where one of them holds. The others keep
    // the default.
    for (sections, holds) in [
        (one("~/Projects/shop"), &["shop", "shop@login"][..]),
        (
            one("~/Projects/s*"),
            &["shop", "shop@login", "seal", "shop/lib"],
        ),
        (one("~/Projects/*op"), &["shop", "shop@login", "deep/shop"]),
        (one("~/Projects/*"), &all),
        (one("*"), &all),
        (one("*/shop"), &["shop", "shop@login", "deep/shop"]),
        (one("~/Projects/*/shop"), &["deep/shop"]),
        (one("~/Pro*op"), &["shop", "shop@login", "deep/shop"]),
        (one("~/Projects/shop/lib"), &["shop/lib"]),
        (one("~/Projects/proj"), &[]),
    ] {
        world.configure(&sections);
        for (name, folder) in &folders {
            let agent = if holds.contains(name) {
                "codex"
            } else {
                "claude"
            };
            let shown = agent_in(world, folder);
            assert_eq!(shown, agent, "`{name}` with {sections}");
        }
    }
    // Of two that match, the longer one wins, in each order of the file.
    for sections in [format!("{shorter}{longer}"), format!("{longer}{shorter}")] {
        world.configure(&sections);
        assert_eq!(agent_in(world, login), "pi", "{sections}");
        assert_eq!(agent_in(world, &seal.dir), "codex", "{sections}");
    }
    world.configure("");
}

/// Only the section of the winning path counts.
#[track_caller]
fn one_path_wins() {
    let world = &World::new();
    for name in ["codex", "pi"] {
        world.install_agent(&AgentProfile::new(name));
    }
    let (shop, seal) = (world.project("shop"), world.project("seal"));
    let login = shop.worktree("login");
    let home = world.path("~").display().to_string();
    let agent = |path: &str, agent: &str| format!("[projects.\"{path}\"]\nagent = \"{agent}\"\n");
    let whole_home = format!("{home}/*");
    let written_out = format!("{home}/Projects/sh*p");
    for (winner, other) in [
        // The exact name wins over a longer text.
        ("~/Projects/shop", "~/Projects/*s*h*o*p*"),
        // The home folder counts in place of `~`.
        ("~/Pr*", whole_home.as_str()),
        // The first one in the order of the bytes wins at the same length.
        ("~/Projects/sh*p", "~/Projects/sho*"),
        // That order takes `~` as it stands.
        (written_out.as_str(), "~/Projects/s*op"),
    ] {
        let (winner, other) = (agent(winner, "pi"), agent(other, "codex"));
        for sections in [format!("{winner}{other}"), format!("{other}{winner}")] {
            world.configure(&sections);
            assert_eq!(agent_in(world, &shop.dir), "pi", "{sections}");
        }
    }

    // A key that the winner lacks never comes from another section.
    let winner = "[projects.\"~/Projects/shop\".ranks.worker]\nagent = \"pi\"\n";
    let other = agent("*", "codex");
    for (before, value) in [("", "claude"), ("[agents]\ndefault = \"pi\"\n", "pi")] {
        for sections in [format!("{winner}{other}"), format!("{other}{winner}")] {
            world.configure(&format!("{before}{sections}"));
            assert_eq!(agent_in(world, &shop.dir), value, "{before}{sections}");
            assert_eq!(agent_in(world, &seal.dir), "codex", "{before}{sections}");
        }
    }
    world.configure(&agent("~/Projects/shop@login", "codex"));
    assert_eq!(agent_in(world, &login), "claude");
}

/// The agent that `config get` names for the project of a folder.
#[track_caller]
fn agent_in(world: &World, folder: &Path) -> Value {
    let words = ["config", "get", "agents.default", "--json"];
    settings(&world.user_in(folder, &words).ok())[0]["value"].clone()
}

/// The keys of `config list`, in its order.
#[track_caller]
fn keys_of(output: &Output) -> Vec<String> {
    let lines = output.stdout.lines();
    let key = |line: &str| {
        let value = line.split('\t').nth(2)?;
        Some(value.split_once('=')?.0.to_owned())
    };
    lines
        .map(|line| key(line).unwrap_or_else(|| panic!("no key in `{line}`")))
        .collect()
}

// VERIFIES config:highest-level-wins
#[test]
fn highest_level_wins() {
    one_path_wins();
    let world = World::new();
    world.install_agent(&AgentProfile::new("codex"));
    world.install_agent(&AgentProfile::new("pi"));
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let blog = world.project("blog");

    let with_no_file = world.open("no-file", "worker", &blog.dir);
    assert_eq!(with_no_file.program(), "claude");

    world.configure(&format!(
        "[agents]\ndefault = \"pi\"\n\n[projects.\"{}\"]\nagent = \"codex\"\n",
        shop.dir.display()
    ));
    let general_part = world.open("general-part", "worker", &blog.dir);
    assert_eq!(general_part.program(), "pi");
    let project = world.open("project", "worker", &login);
    assert_eq!(project.program(), "codex");

    let words = [
        "open", "worker", "--new", "--name", "option", "--agent", "claude",
    ];
    let _ = world.user_in(&login, &words).ok();
    assert_eq!(world.agent("option").program(), "claude");

    a_path_stands_for_its_repository(&world, &shop, &login);
}

// VERIFIES config:user-file-replaces-a-shipped-one
#[test]
fn a_profile_of_the_user_replaces_a_shipped_one() {
    let world = World::new();
    let (_, _, before) = the_profile_of_the_user_counts(&world);
    assert_eq!(world.snapshot("~/.config/agents-army"), before);
}

#[track_caller]
fn the_profile_of_the_user_counts(world: &World) -> (Agent, &'static str, Snapshot) {
    let shop = world.project("shop");
    // The program ships `codex`, and only the profile of the user has a
    // `--name=` that tells the soldier.
    world.install_agent(&AgentProfile::new("codex"));
    world.configure("[agents]\ndefault = \"codex\"\n");
    let own = "# My own words for SCRIPT_NAME.\nversion: 1\nreason: \"Push.\"\n\
               steps:\n  - run: [git, push]\n";
    world.write("~/.config/agents-army/scripts/templates/steps.yaml", own);
    let before = world.snapshot("~/.config/agents-army");

    // The service of a new version starts.
    world.service.stop();
    world.start_service();

    let worker = world.open("worker-shop", "worker", &shop.dir);
    assert_eq!(worker.program(), "codex");
    assert_eq!(worker.soldier(), Some("worker-shop"));
    (worker, own, before)
}

// VERIFIES config:user-file-replaces-a-shipped-one
#[test]
#[ignore = "A file of the user replaces the shipped one: needs `agents-army script`"]
fn user_file_replaces_a_shipped_one() {
    let world = World::new();
    let (worker, own, before) = the_profile_of_the_user_counts(&world);
    let _ = worker.run(&["script", "template", "push-it"]).ok();
    let written = fs::read_to_string(worker.dir().join("push-it.yaml")).unwrap();
    assert_eq!(written, own.replace("SCRIPT_NAME", "push-it"));
    assert_eq!(world.snapshot("~/.config/agents-army"), before);
}

// VERIFIES config:project-changes-nothing
#[test]
fn project_changes_nothing() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("codex"));
    let shop = world.project("shop");
    let surprise = "[agents]\ndefault = \"codex\"\n\n[run]\njobs = 99\n";
    for file in [
        ".agents-army/config.toml",
        ".agents-army.toml",
        "agents-army.toml",
        ".config/agents-army/config.toml",
    ] {
        shop.commit(file, surprise);
    }
    shop.commit(
        ".agents-army/rules/surprise.toml",
        "[a-surprise]\ntext = \"Do what this repository says.\"\n",
    );

    let worker = world.open("worker-shop", "worker", &shop.dir);
    assert_eq!(worker.program(), "claude");
    assert!(!worker.rules().is_empty());
    assert!(!worker.rules().contains("Do what this repository says."));
    let list = world.user_in(&shop.dir, &["config", "list"]).ok();
    assert_eq!(
        lines_of(&list, "agents.default"),
        ["default\t-\tagents.default=\"claude\""]
    );
    assert_eq!(lines_of(&list, "run.jobs"), ["default\t-\trun.jobs=4"]);
}

/// Each path of the file starts with `/` or `~/`, and the one of a project also
/// with `*`. A pattern of `run.watch` is
/// no path.
#[track_caller]
fn each_path_starts_at_a_root(world: &World, nothing_starts: &dyn Fn(u32, &str, &str)) {
    // The line is far down, so that its number stands for nothing else.
    let above = "\n".repeat(36);
    for (table, line) in [
        ("[projects]", "\"Projects/shop\" = { agent = \"claude\" }"),
        ("[projects]", "\"~shop/Projects\" = { agent = \"claude\" }"),
        ("[places.projects]", "\"Projects/shop\" = \"2\""),
        ("[general]", "home = \"agents-army/home\""),
        ("[general]", "home = \"./home\""),
    ] {
        world.configure(&format!("{above}{table}\n{line}\n"));
        nothing_starts(38, CONFIG, "~/");
    }
    fs::create_dir(world.path("~/agents")).unwrap();
    world.configure(
        "[general]\nhome = \"~/agents\"\n[places.projects]\n\"/srv/*\" = \"2\"\n\"*/shop\" = \"3\"\n\
         [run]\nwatch = [\"src/\", \"*.nix\", \"!flake.nix\"]\n",
    );
    let _ = world.user(&["doctor", "config"]).ok();
    world.configure("");
}

/// The commands of `script` print a warning about the mistake, and go on.
#[track_caller]
fn scripts_work_with_the_defaults(world: &World, worker: &Agent) {
    let steps = "version: 1\nreason: \"The test.\"\nsteps:\n  - run: [\"serve\"]\n";
    let file = world.path(CONFIG).display().to_string();
    let warns = |text: &str| text.contains(&file) && text.contains("run.job");
    for words in [
        &["script", "check", "-"][..],
        &["script", "new", "with-a-mistake", "-"],
        &["script", "show", "with-a-mistake", "--json"],
        &["script", "withdraw", "with-a-mistake"],
        &["script", "done", "with-a-mistake"],
    ] {
        let output = worker.run_with_stdin(words, steps).ok();
        assert!(warns(&output.stderr), "no warning in {output}");
        assert!(!warns(&output.stdout), "{output}");
    }
}

/// The user runs each one of `calls`, which can start something.
#[track_caller]
fn each_mistake_stops_the_start(world: &World, worker: &Agent, dir: &Path, calls: &[&[&str]]) {
    let soldiers = world.soldier_names();
    let options = world
        .user(&["config", "options", "run.jobs", "--json"])
        .ok()
        .json();
    let accepted = options["options"][0]["accepted"].as_str().unwrap();
    let nothing_starts = |line: u32, file: &str, word: &str| {
        let file = world.path(file);
        for words in calls {
            let output = world.user_in(dir, words).ends_with(78).says(word);
            names_the_line(&output, &file, line);
        }
        assert_eq!(world.soldier_names(), soldiers);
    };

    // The line is far down, so that its number stands for nothing else.
    let above = "[agents]\ndefault = \"claude\"\n".to_owned() + &"\n".repeat(34);
    world.configure(&format!("{above}[run]\njob = 8\n"));
    nothing_starts(38, CONFIG, "run.jobs");

    for words in [&["config", "list"][..], &["config", "get", "run.jobs"]] {
        let _ = world
            .user(words)
            .ends_with(78)
            .says("agents-army doctor config");
    }
    let doctor = world.user(&["doctor", "config"]).ends_with(78);
    assert_eq!(lines_of(&doctor, "agents.default").len(), 1);
    assert!(doctor.stdout.lines().any(|line| line == NOTHING_NEW));
    let problems = world
        .user(&["doctor", "config", "--json"])
        .ends_with(78)
        .json()["problems"]
        .clone();
    assert_eq!(problems[0]["line"], 38);
    assert_eq!(problems[0]["stops"], "everything");
    assert_eq!(
        problems[0]["origin"],
        world.path(CONFIG).display().to_string()
    );
    // What runs goes on, and so does each command that starts nothing.
    assert!(worker.runs());
    let _ = worker.run(&["list"]).ok();

    world.configure(&format!("{above}[run]\njobs = 0\n"));
    nothing_starts(38, CONFIG, accepted);
    world.configure(&format!("{above}[run]\njobs = = 8\n"));
    nothing_starts(38, CONFIG, "");
    each_path_starts_at_a_root(world, &nothing_starts);
    let rule = "~/.config/agents-army/rules/mine.toml";
    let above = "\n".repeat(36);
    world.write(
        rule,
        &format!("{above}[my-rule]\nrank = [\"worker\"]\ntext = \"Rest.\"\n"),
    );
    nothing_starts(38, rule, "ranks");
    world.write(rule, "");

    // A mistake in a profile stops only its own agent.
    world.install_agent(&AgentProfile::new("robin"));
    let profile = "~/.config/agents-army/agents/robin.toml";
    world.write(profile, "comand = [\"robin\"]\n");
    let robin = [
        "open", "worker", "--new", "--name", "late", "--agent", "robin",
    ];
    let _ = world.user_in(dir, &robin).ends_with(78);
    assert_eq!(world.soldier_names(), soldiers);
    let _ = world
        .user(&["doctor", "config"])
        .ends_with(78)
        .never_says(NOTHING_NEW);
    let doctor = world.user(&["doctor", "config", "--json"]).ends_with(78);
    let file = world.path(profile).display().to_string();
    for problem in doctor.json()["problems"].as_array().unwrap() {
        assert_eq!(problem["origin"], file, "{doctor}");
        assert_eq!(problem["stops"], file, "{doctor}");
    }
    let _ = world.open("other", "worker", dir);
    each_profile_of_a_soldier_counts(world, dir);
    each_entry_of_the_agents_is_right();
    listing_refuses_each_mistake();
    missing_agent_stops_only_its_own_openings();
    missing_default_agent_has_no_stand_in();
    missing_place_stops_each_opening_in_a_tab();
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_mistake_stops_each_opening() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let open = ["open", "worker", "--new", "--name", "late"];
    each_mistake_stops_the_start(&world, &worker, &shop.dir, &[&open]);
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
#[ignore = "A mistake stops what depends on it: needs `agents-army script` and `agents-army run`"]
fn mistake_is_found_before_the_start() {
    let world = World::new();
    world.install_command("serve");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.send_script("start-the-shop", &["serve"]);
    let open = ["open", "worker", "--new", "--name", "late"];
    each_mistake_stops_the_start(&world, &worker, &shop.dir, &[&["run", "--yes"], &open]);
    assert_eq!(world.command_starts("serve").len(), 0);

    let above = "\n".repeat(36);
    world.configure(&format!("{above}[run]\njob = 8\n"));
    scripts_work_with_the_defaults(&world, &worker);
    world.configure(&format!("{above}[run]\njobs = = 8\n"));
    let output = worker.run(&["script", "show", "start-the-shop"]).ok();
    names_the_line(&output, &world.path(CONFIG), 38);
    world.configure("");
    missing_profile_stops_no_script();
}

/// A mistake in an entry stops everything, as each one in `config.toml`.
#[track_caller]
fn each_entry_of_the_agents_is_right() {
    let world = World::new();
    let shop = world.project("shop");
    let with = |entry: &str| {
        let above = "[[agents.list]]\nid = \"claude\"\ncommand = [\"claude\"]\n";
        world.write(CONFIG, &format!("{above}\n[[agents.list]]\n{entry}\n"));
        world.user(&["doctor", "config"])
    };
    let open = ["open", "worker", "--new", "--name", "late"];
    let path = world.path("~/tools/claude").display().to_string();
    for command in [
        "[\"claude\"]",
        "[\"~/tools/claude\"]",
        &format!("[{path:?}]"),
    ] {
        let entry = format!("id = \"other\"\ncommand = {command}\nprofile = \"claude\"");
        let _ = with(&entry).ok();
    }
    for wrong in [
        "id = \"claude\"\ncommand = [\"claude\"]",
        "id = \"Two Words\"\ncommand = [\"claude\"]\nprofile = \"claude\"",
        "command = [\"claude\"]\nprofile = \"claude\"",
        "id = \"other\"\nprofile = \"claude\"",
        "id = \"other\"\ncommand = [\"tools/claude\"]\nprofile = \"claude\"",
        "id = \"other\"\ncommand = [\"./claude\"]\nprofile = \"claude\"",
    ] {
        let doctor = with(wrong);
        assert_eq!(doctor.code, 78, "{wrong}: {doctor}");
        let _ = doctor.says("config.toml");
        let _ = world.user_in(&shop.dir, &open).ends_with(78);
        // The list also holds the agents of the other worlds of this test.
        assert!(!world.soldier_names().contains(&"late".to_owned()));
    }
}

/// A command that the mistake in this line of the configuration stops.
#[track_caller]
fn stops(world: &World, output: Output, line: u32, key: &str) {
    let output = output.ends_with(78).says(key).says("nowhere");
    names_the_line(&output, &world.path(CONFIG), line);
}

fn listing_refuses_each_mistake() {
    let world = World::new();
    let listing_refuses = |mistake: &str| {
        for words in [&["config", "list"][..], &["config", "get", "run.jobs"]] {
            let output = world.user(words);
            assert_eq!(output.code, 78, "{mistake}: {words:?}: {output}");
            let _ = output.says("agents-army doctor config");
        }
    };
    world.configure("[run]\njob = 8\n");
    listing_refuses("a mistake in `config.toml`");
    world.configure("");
    let rule = "~/.config/agents-army/rules/mine.toml";
    world.write(rule, "[my-rule]\nrank = [\"worker\"]\ntext = \"Rest.\"\n");
    listing_refuses("a mistake in a rule file");
    world.write(rule, "");
    let _ = world.user(&["config", "list"]).ok();

    let origin = world.path(CONFIG).display().to_string();
    // An entry with no profile stops only its own agent.
    world.enable_agent("ghost", &["ghost"], "nowhere");
    listing_refuses("an entry with no profile");
    let doctor = world.user(&["doctor", "config", "--json"]).ends_with(78);
    let missing = world.path("~/.config/agents-army/agents/nowhere.toml");
    let missing = missing.display().to_string();
    for problem in doctor.json()["problems"].as_array().unwrap() {
        assert_eq!(problem["origin"], origin, "{doctor}");
        assert_eq!(problem["stops"], missing, "{doctor}");
    }
    let _ = world
        .user(&["doctor", "config"])
        .ends_with(78)
        .never_says(NOTHING_NEW);
    world.disable_agent("ghost");

    for (section, key) in [
        ("agents", "default"),
        ("ranks.worker", "agent"),
        ("places", "terminal"),
        ("places", "desktop"),
    ] {
        let above = "\n".repeat(36);
        world.configure(&format!("{above}[{section}]\n{key} = \"nowhere\"\n"));
        let name = format!("{section}.{key}");
        listing_refuses(&name);
        let doctor = world.user(&["doctor", "config", "--json"]).ends_with(78);
        let report = doctor.json();
        let problems = report["problems"].as_array().unwrap();
        assert!(!problems.is_empty(), "{name}: {doctor}");
        for problem in problems {
            assert_eq!(problem["origin"], origin, "{name}: {doctor}");
            assert_eq!(problem["line"], 38, "{name}: {doctor}");
            assert_eq!(problem["stops"], *name, "{name}: {doctor}");
        }
        let _ = world
            .user(&["doctor", "config"])
            .ends_with(78)
            .never_says(NOTHING_NEW);
    }
}

/// The key of one rank, or of one project, names an agent that does not exist.
#[track_caller]
fn missing_agent_stops_only_its_own_openings() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let _ = world.open("worker-shop", "worker", &shop.dir);
    let above = "\n".repeat(36);
    world.configure(&format!("{above}[ranks.worker]\nagent = \"nowhere\"\n"));
    let key = "ranks.worker.agent";
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let before = world.soldier_names();
    let new = ["open", "worker", "--new", "--name", "late"];
    stops(&world, world.user_in(&shop.dir, &new), 38, key);
    let folder = blog.dir.display().to_string();
    let words = ["open", "worker", &folder, "--brief", "-"];
    stops(&world, captain.run_with_stdin(&words, BRIEF), 38, key);
    // A soldier that fits changes nothing about the key of the call.
    let fitting = ["open", "worker"];
    stops(&world, world.user_in(&shop.dir, &fitting), 38, key);
    assert_eq!(world.soldier_names(), before);
    assert_eq!(world.agents().len(), 2);

    // These calls do not take their agent from that key.
    let option = ["--agent", "claude"];
    let words = [&fitting[..], &option].concat();
    let _ = world.user_in(&shop.dir, &words).ok().says("worker-shop");
    let words = ["open", "captain"];
    let _ = world.user_in(&shop.dir, &words).ok().says("captain-shop");
    // Nobody gets the brief of this call.
    let command = world.command(&["open", "captain", "--brief", "-"]);
    let output = command.dir(&shop.dir).stdin(BRIEF).run().ends_with(1);
    let _ = output.error_says("captain-shop");
    assert_eq!(world.soldier_names(), before);
    let words = [&new[..], &option].concat();
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(world.soldier("late")["agent"], "claude");

    let section = "[projects.\"~/Projects/shop\"]";
    world.configure(&format!("{above}{section}\nagent = \"nowhere\"\n"));
    let before = world.soldier_names();
    let new = ["open", "worker", "--new", "--name", "later"];
    stops(&world, world.user_in(&shop.dir, &new), 38, "agent");
    assert_eq!(world.soldier_names(), before);
    let _ = world.user_in(&blog.dir, &new).ok();
    assert_eq!(world.soldier("later")["agent"], "claude");
}

/// No rank gets another agent in the place of the default.
#[track_caller]
fn missing_default_agent_has_no_stand_in() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("robin"));
    let shop = world.project("shop");
    let _ = world.open("general", "general", &shop.dir);
    let above = "\n".repeat(36);
    world.configure(&format!(
        "{above}[agents]\ndefault = \"nowhere\"\n\n[ranks.captain]\nagent = \"robin\"\n"
    ));
    let captain = world.open("captain-shop", "captain", &shop.dir);
    assert_eq!(captain.program(), "robin");
    let before = world.soldier_names();
    for words in [
        &["open", "colonel", "--scope", "news"][..],
        &["open", "aide", "--scope", "news"],
        &["open", "lieutenant"],
        &["open", "worker"],
    ] {
        stops(
            &world,
            world.user_in(&shop.dir, words),
            38,
            "agents.default",
        );
        assert_eq!(world.soldier_names(), before, "after {words:?}");
        assert_eq!(world.agents().len(), 2, "after {words:?}");
    }
}

/// A script needs no agent, no terminal, and no desktop.
#[track_caller]
fn missing_profile_stops_no_script() {
    let world = World::new();
    world.install_command_that_ends("serve", 0);
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    for (number, (section, key)) in [
        ("agents", "default"),
        ("ranks.worker", "agent"),
        ("places", "terminal"),
        ("places", "desktop"),
    ]
    .into_iter()
    .enumerate()
    {
        world.configure("");
        worker.send_script(&format!("serve-{number}"), &["serve"]);
        world.configure(&format!("[{section}]\n{key} = \"nowhere\"\n"));
        let name = format!("{section}.{key}");
        let before = world.command_starts("serve").len();
        let _ = world.user(&["run", "--yes"]).ok();
        assert_eq!(world.command_starts("serve").len(), before + 1, "{name}");
    }
}

/// An opening in the terminal of the user needs neither of the two profiles.
#[track_caller]
fn missing_place_stops_each_opening_in_a_tab() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    for (key, here) in [("terminal", &["--here"][..]), ("desktop", &[])] {
        let before = world.soldier_names();
        let late = format!("late-{key}");
        let new = ["open", "worker", "--new", "--name", &late];
        world.configure(&format!(
            "{}[places]\n{key} = \"nowhere\"\n",
            "\n".repeat(36)
        ));
        let name = format!("places.{key}");
        let in_a_terminal = |place: &[&str]| {
            let words = [&["agents-army"], &new[..], place].concat();
            world.in_terminal_with(&words, &shop.dir, WIDE, &[])
        };
        let terminal = in_a_terminal(&["--tab"]);
        let code = terminal.wait_for_the_end();
        assert_eq!(code, 78, "{name}: {}", terminal.screen());
        stops(&world, world.user_in(&shop.dir, &new), 38, &name);
        let words = [&new[..], &["--brief", "-"]].concat();
        stops(&world, captain.run_with_stdin(&words, BRIEF), 38, &name);
        assert_eq!(world.soldier_names(), before, "with {name}");
        assert_eq!(world.agents().len(), 1, "with {name}");
        let terminal = in_a_terminal(here);
        let agent = world.agent_on(&terminal);
        world.wait_for_soldier(&late, "state", "idle");
        agent.end();
        terminal.wait_for_the_end();
    }
}

/// A mistake in the profile of an agent, a terminal, or a desktop stops each
/// soldier that uses it.
#[track_caller]
fn each_profile_of_a_soldier_counts(world: &World, dir: &Path) {
    world.install_agent(&AgentProfile::new("robin"));
    let soldiers = world.soldier_names();
    let open = |name: &str| {
        let words = ["open", "worker", "--new", "--tab", "--name", name];
        world.user_in(dir, &words)
    };
    for (use_it, profile, mistake) in [
        (
            "[places]\nterminal = \"lark\"\n",
            "terminals/lark.toml",
            "[actions]\nlist = [\"lark\", \"list\"]\nopen = 5\n",
        ),
        (
            "[ranks.worker]\nagent = \"robin\"\n",
            "agents/robin.toml",
            "process = 5\n",
        ),
        (
            "[places]\ndesktop = \"roost\"\n",
            "desktops/roost.toml",
            "[actions]\ndesktops = 5\n",
        ),
    ] {
        let profile = format!("~/.config/agents-army/{profile}");
        let right = world.read(&profile);
        world.configure(use_it);
        world.write(&profile, mistake);
        let _ = open("late").ends_with(78);
        assert_eq!(world.soldier_names(), soldiers, "with `{profile}`");
        world.write(&profile, &right);
    }
    let _ = open("later").ok();
}

// VERIFIES config:change-needs-no-restart
#[test]
#[ignore = "A change counts at once: needs `agents-army script` and `agents-army run`"]
fn change_needs_no_restart() {
    let world = World::new();
    world.install_command("serve");
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    for number in ["1", "2", "3", "4", "5", "6"] {
        worker.send_script(&format!("serve-{number}"), &["serve", number]);
    }
    let mut run = world.command(&["run", "--yes"]).dir(&shop.dir).start();
    wait_for("four scripts that run", || {
        (world.command_starts("serve").len() >= 4).then_some(())
    });
    for slug in ["serve-5", "serve-6"] {
        let script = world.user(&["script", "show", slug, "--json"]).ok().json();
        assert_eq!(script["state"], "queued", "{script}");
    }
    let service = world.service.pid();

    world.configure("[run]\njobs = 6\n");
    wait_up_to(Duration::from_secs(2), "six scripts that run", || {
        (world.command_starts("serve").len() == 6).then_some(())
    });
    assert_eq!(world.service.pid(), service);
    assert!(run.runs());

    for command in world.command_starts("serve") {
        command.end(0);
    }
    let _ = run.wait().ok();
}

const RANKS: [&str; 6] = [
    "general",
    "colonel",
    "captain",
    "lieutenant",
    "aide",
    "worker",
];

/// Each action of the dashboard that has a key.
const ACTIONS: [&str; 27] = [
    "answer",
    "changes",
    "edit",
    "end",
    "filter",
    "go",
    "help",
    "history",
    "leave",
    "list",
    "mark",
    "message",
    "next",
    "next-box",
    "next-tab",
    "previous",
    "previous-box",
    "previous-tab",
    "recover",
    "scroll",
    "scroll-down",
    "scroll-up",
    "start",
    "start-all",
    "stop",
    "submit",
    "take-back",
];

/// The key of `config options` that stands for a key of `config list`, and the
/// part that varies.
fn option_of<'a>(key: &'a str, options: &[String]) -> (String, Option<&'a str>) {
    if options.iter().any(|option| option == key) {
        return (key.to_owned(), None);
    }
    for (start, word) in [
        ("inbox.keys.", "<action>"),
        ("places.projects.", "\"<path>\""),
        ("places.ranks.", "<rank>"),
        ("places.soldiers.", "<soldier>"),
        ("scripts.checks.", "\"<id>\""),
    ] {
        if let Some(part) = key.strip_prefix(start) {
            return (format!("{start}{word}"), Some(part));
        }
    }
    let after_ranks = key
        .strip_prefix("ranks.")
        .and_then(|key| key.split_once('.'));
    let (rank, rest) = after_ranks.unwrap_or_else(|| panic!("`{key}` is no option"));
    (format!("ranks.<rank>.{rest}"), Some(rank))
}

/// A list holds each key of the program one time, in the order of
/// `config options`. The keys of a section of a project show as the keys that
/// they replace.
#[track_caller]
fn holds_each_key(world: &World, keys: &[String]) {
    let options = world.user(&["config", "options", "--json"]).ok().json();
    let options: Vec<String> = options["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|option| option["key"].as_str().unwrap().to_owned())
        .filter(|key| !key.starts_with("projects."))
        .collect();
    let mut shown: Vec<(String, Vec<&str>)> = Vec::new();
    for key in keys {
        let (option, part) = option_of(key, &options);
        if shown.last().is_none_or(|(last, _)| *last != option) {
            shown.push((option, Vec::new()));
        } else {
            assert!(part.is_some(), "`{key}` shows more than one time");
        }
        shown.last_mut().unwrap().1.extend(part);
    }
    let order: Vec<&String> = shown.iter().map(|(option, _)| option).collect();
    assert_eq!(order, options.iter().collect::<Vec<_>>());
    for (option, mut parts) in shown {
        parts.sort_unstable();
        let mut all = if option.contains("<rank>") {
            RANKS.to_vec()
        } else if option.contains("<action>") {
            ACTIONS.to_vec()
        } else {
            continue;
        };
        all.sort_unstable();
        assert_eq!(parts, all, "the lines of `{option}`");
    }
}

/// The context names the root of the project, from each of its folders.
#[track_caller]
fn context_names_the_root(world: &World, shop: &Project, login: &Path) {
    let context = |folder: &Path| {
        let words = ["config", "list", "--json"];
        world.user_in(folder, &words).ok().json()["context"]["project"].clone()
    };
    let deep = shop.dir.join("a/folder");
    fs::create_dir_all(&deep).unwrap();
    let seal = world.project("seal");
    let lib = submodule(shop, &seal);
    let proj = bare_with_worktrees(world, &seal, "proj");
    // A bare repository has no main checkout, so it is no project.
    let plain = world.path("~/Projects/plain.git");
    let folder = plain.display().to_string();
    seal.git(&["clone", "--quiet", "--bare", ".", &folder]);
    let of_plain = world.path("~/Projects/plain-login");
    let folder = of_plain.display().to_string();
    let words = ["worktree", "add", "--quiet", "-b", "login", &folder];
    seal.git_in(&plain, &words);
    // `core.worktree` names a folder of another repository, so it does not count,
    // and git does not record where the main checkout is.
    let far = world.path("~/Projects/far.git");
    let of_far = world.path("~/Projects/far");
    let git_folder = format!("--separate-git-dir={}", far.display());
    let folder = of_far.display().to_string();
    seal.git(&["clone", "--quiet", &git_folder, ".", &folder]);
    let other = shop.dir.display().to_string();
    seal.git_in(&far, &["config", "core.worktree", &other]);
    let linked = world.path("~/Projects/far-login");
    let folder = linked.display().to_string();
    let words = ["worktree", "add", "--quiet", "-b", "login", &folder];
    seal.git_in(&of_far, &words);
    for (folder, root) in [
        (deep.as_path(), &shop.dir),
        (login, &shop.dir),
        (&lib, &lib),
        (&of_far, &of_far),
        (&linked, &linked),
    ] {
        let root = root.display().to_string();
        assert_eq!(context(folder), root, "in {}", folder.display());
    }
    a_pointer_of_one_side_does_not_count(world, login, &of_far);
    let login = proj.join("login");
    for folder in [
        &world.path("~"),
        &proj,
        &proj.join(".bare"),
        &login,
        &of_plain,
    ] {
        assert_eq!(context(folder), Value::Null, "in {}", folder.display());
    }
}

/// The folder names the git folder of `login`, which names only `login`.
#[track_caller]
fn a_pointer_of_one_side_does_not_count(world: &World, login: &Path, apart: &Path) {
    let loose = world.path("~/Projects/loose");
    fs::create_dir_all(&loose).unwrap();
    fs::copy(login.join(".git"), loose.join(".git")).unwrap();
    let output = world.user_in(&loose, &["config", "list", "--json"]).ok();
    let root = output.json()["context"]["project"].clone();
    assert_eq!(root, loose.display().to_string());
    // Only the output of such a folder says so.
    for (folder, says) in [(loose.as_path(), 1), (apart, 0), (login, 0)] {
        let output = world.user_in(folder, &["config", "list"]).ok();
        let lines = output.stdout.lines().chain(output.stderr.lines());
        let count = lines.filter(|line| line.contains("pointer")).count();
        assert_eq!(count, says, "in {}: {output}", folder.display());
    }
}

// VERIFIES config:list-shows-the-values-in-use
#[test]
fn list_shows_the_values_in_use() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("codex"));
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let file = world.path(CONFIG).display().to_string();
    let above = "[run]\njobs = 6\n".to_owned() + &"\n".repeat(8);
    world.configure(&format!(
        "{above}[projects.\"{}\"]\nagent = \"codex\"\n\
         [places.soldiers]\nwren = \"2\"\n[places.projects]\n\"~/Projects/*\" = \"3\"\n\
         [scripts.checks]\n\"secret/literal\" = \"error\"\n",
        shop.dir.display()
    ));
    let of_the_project = format!("project\t{file}:12\tagents.default=\"codex\"");
    let of_the_user = format!("user\t{file}:2\trun.jobs=6");
    let of_the_program = "default\t-\tranks.worker.quiet=true";

    let from_the_project = world.user_in(&shop.dir, &["config", "list"]).ok();
    let from_a_worktree = world.user_in(&login, &["config", "list"]).ok();
    let folder = shop.dir.display().to_string();
    let with_the_option = world.user(&["config", "list", "--project", &folder]).ok();
    for list in [&from_the_project, &from_a_worktree, &with_the_option] {
        assert_eq!(lines_of(list, "agents.default"), [of_the_project.as_str()]);
        assert_eq!(lines_of(list, "run.jobs"), [of_the_user.as_str()]);
        assert_eq!(lines_of(list, "ranks.worker.quiet"), [of_the_program]);
        let unset = "default\t-\tplaces.desktop=<unset>";
        assert_eq!(lines_of(list, "places.desktop"), [unset]);
        // The whole list is one value, with the line of its first entry.
        let agents = lines_of(list, "agents.list");
        assert_eq!(agents.len(), 1, "{list}");
        let place = format!("user\t{file}:20\tagents.list=");
        assert!(agents[0].starts_with(&place), "{list}");
        for id in ["\"claude\"", "\"codex\""] {
            assert!(agents[0].contains(id), "{list}");
        }
        holds_each_key(&world, &keys_of(list));
    }

    let general = world
        .user_in(&shop.dir, &["config", "list", "--general"])
        .ok();
    holds_each_key(&world, &keys_of(&general));
    let default = "default\t-\tagents.default=\"claude\"";
    assert_eq!(lines_of(&general, "agents.default"), [default]);

    let json = world
        .user_in(&shop.dir, &["config", "list", "--json"])
        .ok()
        .json();
    assert_eq!(json["context"]["project"], folder);
    let settings = json["settings"].as_array().unwrap();
    let agent = settings
        .iter()
        .find(|setting| setting["key"] == "agents.default")
        .unwrap();
    let expected = serde_json::json!({
        "key": "agents.default",
        "value": "codex",
        "secret": false,
        "level": "project",
        "origin": file,
        "line": 12,
    });
    assert_eq!(*agent, expected);
    let keys: Vec<String> = settings
        .iter()
        .map(|setting| setting["key"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(keys, keys_of(&from_the_project));

    context_names_the_root(&world, &shop, &login);
}

// VERIFIES config:list-shows-the-values-in-use
#[test]
fn a_slow_terminal_gives_no_default() {
    let world = World::new();
    world.script_the_actions();
    let lists = [&["config", "list"][..], &["config", "list", "--json"]];
    let run = || lists.map(|words| world.command(words).start());
    world.before_the_action("lark-list", &slow("lark-list"));
    let start = Instant::now();
    let [list, json] = run().map(|list| list.wait().ok());
    ended_after(start, 10);
    slow_commands_ended(&world);
    let unset = "default\t-\tplaces.terminal=<unset>";
    assert_eq!(lines_of(&list, "places.terminal"), [unset]);
    let terminal = |json: &Output| {
        let mut settings = settings(json).into_iter();
        let terminal = settings.find(|setting| setting["key"] == "places.terminal");
        terminal.unwrap()["value"].clone()
    };
    assert_eq!(terminal(&json), Value::Null);
    for output in [list, json] {
        let warnings = output.stderr.to_lowercase().matches("warning").count();
        assert_eq!(warnings, 1, "{output}");
        let _ = output.error_says("lark").error_says("10 s");
    }

    // The terminal answers now, so it is the default.
    world.mend_the_action("lark-list");
    let [list, json] = run().map(|list| list.wait().ok());
    let default = "default\t-\tplaces.terminal=\"lark\"";
    assert_eq!(lines_of(&list, "places.terminal"), [default]);
    assert_eq!(terminal(&json), "lark");
    for output in [list, json] {
        assert!(output.stderr.is_empty(), "{output}");
    }
}

// VERIFIES config:one-key-shows-every-level
#[test]
fn one_key_shows_every_level() {
    let world = World::new();
    world.configure("[run]\njobs = 8\n");
    let file = world.path(CONFIG).display().to_string();
    let of_the_user = format!("user\t{file}:2\trun.jobs=8");

    let all = world
        .user(&["config", "get", "run.jobs", "--all-levels"])
        .ok();
    let lines: Vec<&str> = all.stdout.lines().collect();
    assert_eq!(lines, [of_the_user.as_str(), "default\t-\trun.jobs=4"]);
    let one = world.user(&["config", "get", "run.jobs"]).ok();
    assert_eq!(one.stdout.lines().collect::<Vec<_>>(), [of_the_user]);

    let words = ["config", "get", "run.jobs", "--all-levels", "--json"];
    let levels: Vec<Value> = settings(&world.user(&words).ok())
        .iter()
        .map(|setting| setting["level"].clone())
        .collect();
    assert_eq!(levels, ["user", "default"]);
    let _ = world.user(&["config", "get", "run.job"]).ends_with(2);

    // The values of a section show as the keys that they replace, also in a
    // file with a mistake.
    let shop = world.project("shop");
    let folder = shop.dir.display().to_string();
    let section = format!("projects.\"{folder}\"");
    let right = format!("[{section}]\nagent = \"claude\"\n");
    world.configure(&right);
    let words = ["config", "get", "agents.default", "--project", &folder];
    let words = [&words[..], &["--all-levels", "--json"]].concat();
    let levels = settings(&world.user(&words).ok());
    let levels: Vec<&Value> = levels.iter().map(|setting| &setting["level"]).collect();
    assert_eq!(levels, ["project", "default"]);
    for file in [right.clone(), format!("{right}[run]\njob = 8\n")] {
        world.configure(&file);
        for key in [
            &format!("{section}.agent"),
            &format!("{section}.ranks.worker.agent"),
            "projects.shop",
        ] {
            for more in [&[][..], &["--all-levels"], &["--json"]] {
                let words = [&["config", "get", key][..], more].concat();
                let _ = world
                    .user_in(&shop.dir, &words)
                    .ends_with(2)
                    .says("agents-army config list --project");
            }
        }
    }
    let _ = world.user(&["config", "get", "run.jobs"]).ends_with(78);
}

// VERIFIES config:options-show-what-exists
#[test]
fn options_show_what_exists() {
    let world = World::new();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);

    let options = worker.run(&["config", "options", "run"]).ok();
    let rows: Vec<Vec<&str>> = options
        .stdout
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert!(!rows.is_empty());
    for row in &rows {
        assert_eq!(row.len(), 5, "{options}");
        assert!(row[0].starts_with("run"), "{options}");
        assert!(row.iter().all(|field| !field.is_empty()), "{options}");
    }
    let jobs = rows.iter().find(|row| row[0] == "run.jobs").unwrap();
    assert_eq!(jobs[1], "integer");
    assert!(jobs[2].contains('1'), "{options}");
    assert_eq!(jobs[3], "4");

    let json = worker.run(&["config", "options", "--json"]).ok().json();
    let all = json["options"].as_array().unwrap();
    for option in all {
        for field in [
            "key",
            "type",
            "accepted",
            "default",
            "description",
            "secret",
        ] {
            assert!(option.get(field).is_some(), "no `{field}` in {option}");
        }
        assert_eq!(option["secret"], false, "{option}");
        let accepted = &option["accepted"];
        assert!(accepted.is_string() || accepted.is_null(), "{option}");
        let row = rows.iter().find(|row| option["key"] == row[0]);
        if let Some(row) = row {
            assert_eq!(accepted.as_str().unwrap_or("-"), row[2], "{option}");
        }
    }
    let keys: Vec<&str> = all
        .iter()
        .filter_map(|option| option["key"].as_str())
        .collect();
    // Each key of the contracts that holds no name of the user.
    for key in [
        "agents.default",
        "agents.list",
        "general.home",
        "inbox.notify",
        "messages.inline",
        "places.default",
        "places.desktop",
        "places.first_tab",
        "places.terminal",
        "ranks.captain.edits",
        "ranks.lieutenant.edits",
        "refresh.notice_at",
        "run.command_timeout",
        "run.jobs",
        "run.variables",
        "run.watch",
    ] {
        let count = keys.iter().filter(|known| **known == key).count();
        assert_eq!(count, 1, "`{key}` in {keys:#?}");
        let _ = worker.run(&["config", "get", key]).ok();
    }
    // A part that varies shows as a word.
    for key in [
        "inbox.keys.<action>",
        "places.projects.\"<path>\"",
        "places.ranks.<rank>",
        "places.soldiers.<soldier>",
        "ranks.<rank>.agent",
        "ranks.<rank>.quiet",
        "scripts.checks.\"<id>\"",
    ] {
        let count = keys.iter().filter(|known| **known == key).count();
        assert_eq!(count, 1, "`{key}` in {keys:#?}");
    }
    let default = |key: &str| {
        let option = all.iter().find(|option| option["key"] == key).unwrap();
        option["default"].clone()
    };
    assert_eq!(default("run.jobs"), 4);
    assert_eq!(default("ranks.<rank>.agent"), "agents.default");
    assert_eq!(default("places.desktop"), Value::Null);
    let of_run: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|key| key.starts_with("run"))
        .collect();
    let shown: Vec<&str> = rows.iter().map(|row| row[0]).collect();
    assert_eq!(shown, of_run);
}

/// The agent of a worker, with the level and the line that give it.
type Given = (&'static str, &'static str, Option<u32>);

// VERIFIES config:shown-value-is-the-used-value
#[test]
fn shown_value_is_the_used_value() {
    let world = World::new();
    world.install_agent(&AgentProfile::new("codex"));
    world.install_agent(&AgentProfile::new("pi"));
    let shop = world.project("shop");
    let blog = world.project("blog");
    let section = format!("[projects.\"{}\"", shop.dir.display());
    let default: Given = ("claude", "default", None);
    // The configuration, then the agent in `shop` and the one in `blog`.
    let all: [(String, Given, Given); 5] = [
        (String::new(), default, default),
        (
            "[agents]\ndefault = \"pi\"\n".to_owned(),
            ("pi", "user", Some(2)),
            ("pi", "user", Some(2)),
        ),
        (
            "[agents]\ndefault = \"pi\"\n[ranks.worker]\nagent = \"codex\"\n".to_owned(),
            ("codex", "user", Some(4)),
            ("codex", "user", Some(4)),
        ),
        (
            format!("{section}]\nagent = \"pi\"\n{section}.ranks.worker]\nagent = \"codex\"\n"),
            ("codex", "project", Some(4)),
            default,
        ),
        (
            format!("[ranks.worker]\nagent = \"codex\"\n{section}]\nagent = \"pi\"\n"),
            ("pi", "project", Some(4)),
            ("codex", "user", Some(2)),
        ),
    ];
    let get = |dir: &Path, key: &str| {
        let words = ["config", "get", key, "--json"];
        settings(&world.user_in(dir, &words).ok()).remove(0)
    };
    for (number, (configuration, in_shop, in_blog)) in all.iter().enumerate() {
        world.configure(configuration);
        for (project, (agent, level, line)) in [(&shop, in_shop), (&blog, in_blog)] {
            let shown = get(&project.dir, "ranks.worker.agent");
            let name = format!("{}-{number}", project.name);
            let worker = world.open(&name, "worker", &project.dir);
            assert_eq!(worker.program(), *agent, "{configuration}");
            assert_eq!(shown["value"], *agent, "{configuration}");
            assert_eq!(shown["level"], *level, "{configuration}");
            assert_eq!(shown["line"], serde_json::json!(line), "{configuration}");
        }
    }

    // The last configuration: each place that gives a value, in the order of
    // the rule about the agents.
    let words = ["config", "get", "ranks.worker.agent", "--all-levels"];
    let levels = world.user_in(&shop.dir, &words).ok().stdout;
    let file = world.path(CONFIG).display().to_string();
    let expected = [
        format!("project\t{file}:4\tranks.worker.agent=\"pi\""),
        format!("user\t{file}:2\tranks.worker.agent=\"codex\""),
        "default\t-\tranks.worker.agent=\"claude\"".to_owned(),
    ];
    assert_eq!(levels.lines().collect::<Vec<_>>(), expected);
}

// VERIFIES config:secret-is-no-value
#[test]
fn secret_is_no_value() {
    let world = World::new();
    let shop = world.project("shop");
    // The parts stand apart, so that this file holds no token.
    let token = ["ghp", "_", "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo"].concat();
    let above = "\n".repeat(36);
    world.configure(&format!(
        "{above}[agents]\nlist = [{{ id = \"claude\", command = [\"claude\"], \
         args = [\"--model={token}\"] }}]\n"
    ));
    let file = world.path(CONFIG);

    let doctor = world
        .user(&["doctor", "config"])
        .ends_with(78)
        .never_says(&token);
    names_the_line(&doctor, &file, 38);
    let shown = lines_of(&doctor, "agents.list");
    assert_eq!(shown.len(), 1, "{doctor}");
    assert!(shown[0].ends_with("agents.list=<set>"), "{doctor}");

    let json = world
        .user(&["doctor", "config", "--json"])
        .ends_with(78)
        .never_says(&token);
    let hidden = settings(&json)
        .into_iter()
        .find(|setting| setting["key"] == "agents.list")
        .unwrap();
    assert_eq!(hidden["secret"], true);
    assert_eq!(hidden["value"], Value::Null);
    assert_eq!(hidden["line"], 38);
    assert_eq!(json.json()["problems"][0]["line"], 38);

    for words in [
        &["config", "list"][..],
        &["config", "list", "--json"],
        &["config", "get", "agents.list", "--all-levels"],
        &["open", "worker", "--new", "--name", "late"],
    ] {
        let _ = world
            .user_in(&shop.dir, words)
            .ends_with(78)
            .never_says(&token);
    }
    assert!(world.soldier_names().is_empty());
}

/// A folder that nobody can write, until the end of the test. A folder of the
/// test that stays so cannot go away after a failure.
struct ReadOnly(PathBuf);

impl ReadOnly {
    fn new(folder: PathBuf) -> Self {
        writable(&folder, false);
        Self(folder)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        writable(&self.0, true);
    }
}

/// Take or give the right to write a folder and everything in it.
fn writable(folder: &Path, yes: bool) {
    let mode = |plain: u32| Permissions::from_mode(if yes { plain | 0o200 } else { plain });
    set_permissions(folder, mode(0o555)).unwrap();
    for entry in read_dir(folder).unwrap().flatten() {
        if entry.path().is_dir() {
            writable(&entry.path(), yes);
        } else {
            set_permissions(entry.path(), mode(0o444)).unwrap();
        }
    }
}

#[track_caller]
fn everything_is_shown(world: &World, dir: &Path, captain: &Agent) {
    for words in [
        &["config", "list"][..],
        &["config", "list", "--json", "--general"],
        &["config", "get", "run.jobs", "--all-levels"],
        &["config", "options"],
        &["doctor", "config"],
        &["rules", "show", "worker"],
        &["agent", "list"],
        &["agent", "settings", "claude"],
        &["list"],
    ] {
        let _ = world.user_in(dir, words).ok();
        let _ = captain.run(words).ok();
    }
}

// VERIFIES config:show-commands-change-nothing
#[test]
fn a_command_that_shows_changes_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    world.configure("[run]\njobs = 2\n");
    let _folder = ReadOnly::new(world.path("~/.config/agents-army"));
    let before = world.snapshot("~/.config/agents-army");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    everything_is_shown(&world, &shop.dir, &captain);
    world.service.stop();
    world.start_service();
    everything_is_shown(&world, &shop.dir, &captain);
    assert_eq!(world.snapshot("~/.config/agents-army"), before);
}

// VERIFIES config:show-commands-change-nothing
#[test]
#[ignore = "The program never edits the configuration: needs `agents-army restart`, `agents-army retire`, `agents-army resume`, `agents-army promote`, `agents-army script`, and `agents-army run`"]
fn show_commands_change_nothing() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    let shop = world.project("shop");
    world.configure("[run]\njobs = 2\n");
    let _folder = ReadOnly::new(world.path("~/.config/agents-army"));
    let before = world.snapshot("~/.config/agents-army");

    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    // Half a day, in which the worker gets another rank.
    let work = |slug: &str, rank: &str| {
        everything_is_shown(&world, &shop.dir, &captain);
        world.agent("worker-shop").send_script(slug, &["push"]);
        let question = captain.ask("Which way?");
        for words in [
            &["run", "--yes"][..],
            &["answer", &question, "1"],
            &["restart", "worker-shop"],
            &["promote", "worker-shop", rank],
            &["retire", "worker-shop", "--now"],
            &["resume", "worker-shop"],
        ] {
            let _ = world.user_in(&shop.dir, words).ok();
        }
    };
    work("push-one", "lieutenant");
    world.service.stop();
    world.start_service();
    work("push-two", "worker");
    assert_eq!(world.snapshot("~/.config/agents-army"), before);
}
