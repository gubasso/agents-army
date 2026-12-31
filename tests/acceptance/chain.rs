//! The rules of `docs/specs/SPEC-chain.md`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::dashboard;
use crate::support::{Agent, AgentProfile, BRIEF, Output, WIDE, World, never_within, wait_for};

/// The superiors that the table of the ranks allows.
const ALLOWED: [(&str, &[&str]); 6] = [
    ("general", &["user"]),
    ("colonel", &["general"]),
    ("captain", &["general", "colonel", "user"]),
    ("lieutenant", &["captain", "user"]),
    ("aide", &["general", "captain", "user"]),
    ("worker", &["captain", "lieutenant", "general", "user"]),
];

#[track_caller]
fn superior(world: &World, soldier: &str) -> String {
    let soldier = world.soldier(soldier);
    soldier["superior"].as_str().unwrap().to_owned()
}

/// Ask the user for an authorization, and give its id.
#[track_caller]
fn ask_for(agent: &Agent, action: &str) -> String {
    let words = ["ask", "Can I do this?", "--authorize", action];
    let output = agent.run(&words).ok();
    let id = output
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("id="));
    id.unwrap_or_else(|| panic!("no line `id=` in {output}"))
        .to_owned()
}

/// An authorization that the user gave.
#[track_caller]
fn authorized(world: &World, agent: &Agent, action: &str) -> String {
    let id = ask_for(agent, action);
    let _ = world.user(&["answer", &id, "1"]).ok();
    id
}

/// The user starts `claude` by hand in `lark`. The result is the agent and its
/// name in the list.
#[track_caller]
fn by_hand(world: &World, dir: &Path) -> (Agent, String) {
    let agent = world.agent_on(world.in_lark(dir, &["claude"]).main());
    agent.wait_until_idle();
    agent.start_turn("Hello.");
    agent.end_turn();
    (agent, world.unknown_soldier(dir))
}

// VERIFIES chain:coordinators-delegate
#[test]
#[ignore = "A captain and a lieutenant only coordinate: needs the denial of an edit by `tools.edit` and `ranks.<rank>.edits`"]
fn coordinators_delegate() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    shop.commit("src/cart.rs", "fn cart() {}\n");
    let cart = shop.dir.join("src/cart.rs");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let worker = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    for coordinator in [&captain, &lieutenant] {
        coordinator.start_turn("Correct the cart.");
        for file in [&cart, &shop.dir.join("new.rs"), &login.join("README.md")] {
            let before = fs::read_to_string(file).ok();
            let reason = coordinator.edit_file(file, "fn card() {}\n");
            let reason = reason.unwrap_or_else(|| panic!("no refusal for {}", file.display()));
            assert!(reason.contains("agents-army task start"), "{reason}");
            assert_eq!(fs::read_to_string(file).ok(), before);
        }
        // A file outside its project is no work of the project.
        let scratch = Path::new(coordinator.env("AGENTS_ARMY_SCRATCH").unwrap()).join("notes");
        assert_eq!(coordinator.edit_file(&scratch, "A note."), None);
        coordinator.end_turn();
    }
    worker.start_turn("Correct the cart.");
    assert_eq!(worker.edit_file(&cart, "fn card() {}\n"), None);
    worker.end_turn();
    assert_eq!(fs::read_to_string(&cart).unwrap(), "fn card() {}\n");

    // Without the event, only the text of the rule stands against the edit.
    world.install_agent(&AgentProfile::new("robin").without("tool"));
    world.configure("[ranks.captain]\nagent = \"robin\"\n");
    let blog = world.project("blog");
    let captain = world.open("captain-blog", "captain", &blog.dir);
    assert_eq!(captain.program(), "robin");
    assert!(captain.rules().contains("Do no task yourself"));
    let doctor = world.user(&["doctor", "agents"]);
    let text = doctor.stdout.to_lowercase();
    for word in ["robin", "tool", "rule"] {
        assert!(text.contains(word), "no `{word}` in {doctor}");
    }

    a_profile_without_edit_tools_denies_none(&world);
    the_first_field_with_a_path_counts(&world);
    the_user_allows_edits();
}

/// The agent reports each tool, but its profile names none that edits a file.
#[track_caller]
fn a_profile_without_edit_tools_denies_none(world: &World) {
    world.install_agent(&AgentProfile::new("owl").without("tools.edit"));
    world.configure("[ranks.captain]\nagent = \"owl\"\n");
    let forum = world.project("forum");
    let captain = world.open("captain-forum", "captain", &forum.dir);
    assert_eq!(captain.program(), "owl");
    assert!(captain.rules().contains("Do no task yourself"));
    let file = forum.dir.join("README.md");
    captain.start_turn("Correct the first page.");
    assert_eq!(captain.edit_file(&file, "Another text.\n"), None);
    captain.end_turn();
    assert_eq!(fs::read_to_string(&file).unwrap(), "Another text.\n");
    let doctor = world.user(&["doctor", "agents"]);
    let mut lines = doctor.stdout.lines();
    let named = lines.any(|line| line.contains("owl") && line.contains("tools.edit"));
    assert!(named, "{doctor}");
}

/// The profile names two fields for the path of an edited file.
#[track_caller]
fn the_first_field_with_a_path_counts(world: &World) {
    world.install_agent(&AgentProfile::new("wren").path_in_two_fields());
    world.configure("[ranks.captain]\nagent = \"wren\"\n");
    let wiki = world.project("wiki");
    let captain = world.open("captain-wiki", "captain", &wiki.dir);
    assert_eq!(captain.program(), "wren");
    let inside = wiki.dir.join("README.md");
    let outside = Path::new(captain.env("AGENTS_ARMY_SCRATCH").unwrap()).join("notes");
    let before = fs::read_to_string(&inside).unwrap();
    captain.start_turn("Correct the first page.");
    for fields in [
        &[("path", inside.as_path())][..],
        &[("target", &inside)],
        &[("target", &inside), ("path", &outside)],
    ] {
        let reason = captain.edit_file_of(fields, "Another text.\n");
        let reason = reason.unwrap_or_else(|| panic!("no refusal for {fields:?}"));
        assert!(reason.contains("agents-army task start"), "{reason}");
        assert_eq!(fs::read_to_string(&inside).unwrap(), before);
    }
    let fields = [("target", outside.as_path()), ("path", &inside)];
    assert_eq!(captain.edit_file_of(&fields, "A note."), None);
    captain.end_turn();
}

/// The configuration allows the edits for a rank, in one project or in each one.
/// The same soldiers go on from one change to the next.
#[track_caller]
fn the_user_allows_edits() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let blog = world.project("blog");
    let mut soldiers = Vec::new();
    for (name, project) in [("shop", &shop), ("blog", &blog)] {
        let captain = world.open(&format!("captain-{name}"), "captain", &project.dir);
        let lieutenant = format!("lieutenant-{name}");
        let lieutenant = world.open_under(&captain, &lieutenant, "lieutenant", &project.dir);
        let mut files = vec![project.dir.join("README.md")];
        if name == "shop" {
            files.push(login.join("README.md"));
        }
        soldiers.push((captain, files.clone()));
        soldiers.push((lieutenant, files));
    }

    let in_shop = |rank: &str| format!("[projects.\"{}\".ranks.{rank}]\n", shop.dir.display());
    // The configuration, and who can edit: the captain and the lieutenant of
    // `shop`, and then the ones of `blog`.
    for (text, can_edit) in [
        (String::new(), [false; 4]),
        (
            in_shop("captain") + "edits = true\n",
            [true, false, false, false],
        ),
        (String::new(), [false; 4]),
        (
            "[ranks.lieutenant]\nedits = true\n".to_owned(),
            [false, true, false, true],
        ),
        (
            "[ranks.lieutenant]\nedits = true\n".to_owned()
                + &in_shop("lieutenant")
                + "edits = false\n",
            [false, false, false, true],
        ),
    ] {
        world.configure(&text);
        for ((soldier, files), can_edit) in soldiers.iter().zip(can_edit) {
            for file in files {
                assert_eq!(
                    edits(soldier, file),
                    can_edit,
                    "{} with {text}",
                    file.display()
                );
            }
        }
    }

    // The text of the rule stays.
    world.configure("[ranks.captain]\nedits = true\n[ranks.lieutenant]\nedits = true\n");
    let wiki = world.project("wiki");
    let captain = world.open("captain-wiki", "captain", &wiki.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-wiki", "lieutenant", &wiki.dir);
    for soldier in [&captain, &lieutenant] {
        assert!(soldier.rules().contains("Do no task yourself"));
    }
}

/// Add a line to a file with the edit tool. The result is false for a denial,
/// which leaves the file as it is.
#[track_caller]
fn edits(soldier: &Agent, file: &Path) -> bool {
    let before = fs::read_to_string(file).unwrap();
    let after = format!("{before}One more line.\n");
    soldier.start_turn("Add a line.");
    let denial = soldier.edit_file(file, &after);
    soldier.end_turn();
    let content = fs::read_to_string(file).unwrap();
    if let Some(reason) = denial {
        assert!(reason.contains("agents-army task start"), "{reason}");
        assert_eq!(content, before);
        return false;
    }
    assert_eq!(content, after);
    true
}

/// The error names each rank of a list, outside the names of the soldiers.
#[track_caller]
fn names_the_superiors(output: &Output, allowed: &[&str], soldiers: &[&str]) {
    let mut text = output.stderr.clone();
    for soldier in soldiers {
        text = text.replace(soldier, "");
    }
    for superior in allowed {
        assert!(text.contains(superior), "no `{superior}` in {output}");
    }
}

/// The name, the rank, and the superior of each soldier.
#[track_caller]
fn places(world: &World) -> Vec<[String; 3]> {
    let fields = ["name", "rank", "superior"];
    let soldiers = world.soldiers();
    let soldiers = soldiers.iter();
    soldiers
        .map(|soldier| fields.map(|field| soldier[field].to_string()))
        .collect()
}

/// A lieutenant opens no soldier of its own rank.
#[track_caller]
fn an_opening_obeys_the_table(world: &World, dir: &Path, lieutenant: &Agent) {
    let folder = dir.display().to_string();
    let words = [
        "open",
        "lieutenant",
        &folder,
        "--new",
        "--name",
        "late",
        "--brief",
        "-",
    ];
    let before = world.soldiers();
    let output = lieutenant.run_with_stdin(&words, BRIEF).refused();
    names_the_superiors(&output, &["captain", "user"], &["lieutenant-one"]);
    assert_eq!(world.soldiers().len(), before.len());
}

#[track_caller]
fn a_colonel_leads_no_worker(world: &World, dir: &Path, colonel: &str) {
    let words = [
        "open",
        "worker",
        "--new",
        "--name",
        "late",
        "--superior",
        colonel,
    ];
    let output = world.user_in(dir, &words).refused();
    let allowed = ["captain", "lieutenant", "general", "user"];
    names_the_superiors(&output, &allowed, &[colonel]);
}

// VERIFIES chain:rank-has-allowed-superiors
#[test]
fn an_opening_has_an_allowed_superior() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open("captain-one", "captain", &shop.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-one", "lieutenant", &shop.dir);
    let _ = world.open_under(&general, "colonel-one", "colonel", &shop.dir);
    an_opening_obeys_the_table(&world, &shop.dir, &lieutenant);
    let before = places(&world);
    a_colonel_leads_no_worker(&world, &shop.dir, "colonel-one");
    assert_eq!(places(&world), before);
}

// VERIFIES chain:rank-has-allowed-superiors
#[test]
#[ignore = "A rank stands only under an allowed superior: needs `agents-army adopt`, `agents-army promote`, and `agents-army move`"]
fn rank_has_allowed_superiors() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open("captain-one", "captain", &shop.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-one", "lieutenant", &shop.dir);
    an_opening_obeys_the_table(&world, &shop.dir, &lieutenant);

    // One soldier of each rank moves to one of each rank, by the table.
    let _ = world.open_under(&general, "colonel-one", "colonel", &shop.dir);
    let _ = world.open_under(&general, "aide-one", "aide", &shop.dir);
    let _ = world.open("worker-one", "worker", &shop.dir);
    let _ = world.open_under(&general, "colonel-two", "colonel", &shop.dir);
    let second = world.open("captain-two", "captain", &blog.dir);
    let _ = world.open_under(&second, "lieutenant-two", "lieutenant", &blog.dir);
    let _ = world.open_under(&second, "aide-captain-two-news", "aide", &blog.dir);
    let _ = world.open_under(&second, "worker-two", "worker", &blog.dir);
    let targets = [
        ("general", "general"),
        ("colonel", "colonel-two"),
        ("captain", "captain-two"),
        ("lieutenant", "lieutenant-two"),
        ("aide", "aide-captain-two-news"),
        ("worker", "worker-two"),
        ("user", "user"),
    ];
    for (rank, allowed) in ALLOWED {
        let one = if rank == "general" {
            rank.to_owned()
        } else {
            format!("{rank}-one")
        };
        let mut place = superior(&world, &one);
        for (superior_rank, target) in targets {
            // An aide of a captain has another home and another name, so none
            // moves there. `aide-captain-two-news` shows that this place exists.
            if one == target || (rank == "aide" && superior_rank == "captain") {
                continue;
            }
            let output = world.user(&["move", &one, target]);
            if allowed.contains(&superior_rank) {
                // A move to the same place changes nothing.
                if place != target {
                    let _ = output.ok();
                }
                target.clone_into(&mut place);
            } else {
                names_the_superiors(&output.refused(), allowed, &[&one, target]);
            }
            assert_eq!(superior(&world, &one), place, "after the move to {target}");
        }
    }

    // An opening, an adoption, and a promotion obey the same table. The news
    // about the last move can change a state, so no state is compared.
    let before = places(&world);
    let words = [
        "promote",
        "worker-one",
        "lieutenant",
        "--superior",
        "lieutenant-two",
    ];
    let output = world.user(&words).refused();
    names_the_superiors(
        &output,
        &["captain", "user"],
        &["worker-one", "lieutenant-two"],
    );
    a_colonel_leads_no_worker(&world, &shop.dir, "colonel-two");
    assert_eq!(places(&world), before);
    let wiki = world.project("wiki");
    let (agent, name) = by_hand(&world, &wiki.dir);
    let words = ["adopt", &name, "captain", "--superior", "worker-two"];
    let output = world.user(&words).refused();
    names_the_superiors(&output, &["general", "colonel", "user"], &["worker-two"]);
    assert!(world.soldier(&name)["rank"].is_null());
    assert!(agent.runs());
}

// VERIFIES chain:tree-stays-valid
#[test]
fn an_ended_captain_is_still_a_superior() {
    let world = World::new();
    let wiki = world.project("wiki");
    a_worker_opens_under_an_ended_captain(&world, &wiki.dir);
}

// VERIFIES chain:tree-stays-valid
#[test]
#[ignore = "The tree stays valid: needs `agents-army retire`, `agents-army resume`, `agents-army adopt`, and `agents-army move`"]
fn tree_stays_valid() {
    let world = World::new();
    let shop = world.project("shop");
    let earlier = world.open("general", "general", &shop.dir);
    let _ = world.user(&["retire", "general", "--now"]).ok();
    let general = world.open("general", "general", &shop.dir);
    assert_ne!(general.conversation(), earlier.conversation());
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&captain, "worker-shop", "worker", &shop.dir);
    let home = general.dir().to_owned();
    let (_, by_hand) = by_hand(&world, &home);
    let before = world.soldiers();

    let commands: [&[&str]; 8] = [
        &["resume", "general"],
        // A second general.
        &["open", "general", "--new"],
        &["adopt", &by_hand, "general"],
        // A circle.
        &["move", "captain-shop", "captain-shop"],
        &["move", "captain-shop", "worker-shop"],
        // A superior that does not exist.
        &["move", "worker-shop", "captain-nobody"],
        &["open", "worker", "--new", "--superior", "captain-nobody"],
        &[
            "adopt",
            &by_hand,
            "aide",
            "--scope",
            "news",
            "--superior",
            "captain-nobody",
        ],
    ];
    for words in commands {
        let output = world.user_in(&shop.dir, words).refused();
        assert_eq!(world.soldiers(), before, "after {output}");
        assert_eq!(world.agents().len(), 4, "after {output}");
    }
    assert!(general.runs());
    ended_soldier_is_a_superior(&world);
}

/// The user opens a worker under the captain `captain-wiki`.
#[track_caller]
fn opens_below(world: &World, dir: &Path, name: &str) -> Output {
    let words = ["open", "worker", "--new", "--name", name];
    let words = [&words[..], &["--superior", "captain-wiki"]].concat();
    world.user_in(dir, &words)
}

#[track_caller]
fn a_worker_opens_under_an_ended_captain(world: &World, dir: &Path) {
    let captain = world.open("captain-wiki", "captain", dir);
    captain.kill();
    world.wait_for_soldier("captain-wiki", "state", "ended");
    let _ = opens_below(world, dir, "worker-wiki").ok();
    world.wait_for_soldier("worker-wiki", "state", "idle");
    assert_eq!(superior(world, "worker-wiki"), "captain-wiki");
}

/// The world has a general, and `worker-shop` runs under another captain. An
/// ended soldier can come back, and a retired one cannot.
#[track_caller]
fn ended_soldier_is_a_superior(world: &World) {
    let wiki = world.project("wiki");
    a_worker_opens_under_an_ended_captain(world, &wiki.dir);
    let open = |name: &str| opens_below(world, &wiki.dir, name);
    let move_it = ["move", "worker-shop", "captain-wiki"];
    let _ = world.user(&move_it).ok();
    assert_eq!(superior(world, "worker-shop"), "captain-wiki");
    assert_eq!(world.soldier("captain-wiki")["state"], "ended");

    // The state of a soldier can change here, because the retirement is told.
    let tree = || {
        let mut soldiers = world.soldiers();
        let parts = |one: &mut Value| ["name", "rank", "superior"].map(|part| one[part].take());
        soldiers.iter_mut().map(parts).collect::<Vec<_>>()
    };
    let stays = |refused: &dyn Fn() -> Output| {
        let before = tree();
        let agents = world.agents().len();
        let output = refused().refused();
        assert_eq!(tree(), before, "after {output}");
        assert_eq!(world.agents().len(), agents, "after {output}");
    };
    let _ = world.user(&["retire", "captain-wiki", "--now"]).ok();
    assert_ne!(superior(world, "worker-shop"), "captain-wiki");
    stays(&|| open("worker-late"));
    stays(&|| world.user(&move_it));

    // A colonel needs a general that runs.
    world.agent("general").kill();
    world.wait_for_soldier("general", "state", "ended");
    stays(&|| world.user(&["open", "colonel", "--new", "--scope", "news"]));
}

// VERIFIES chain:orphan-moves-to-allowed-superior
#[test]
#[ignore = "A soldier without its superior moves up to an allowed one: needs `agents-army retire`"]
fn an_ended_soldier_moves_when_its_superior_retires() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let colonel = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let captain = world.open_under(&colonel, "captain-shop", "captain", &shop.dir);
    let lieutenant = world.open_under(&captain, "lieutenant-shop", "lieutenant", &shop.dir);
    let worker = world.open_under(&lieutenant, "worker-shop", "worker", &shop.dir);
    for agent in [&worker, &lieutenant, &captain] {
        let name = agent.soldier().unwrap().to_owned();
        agent.kill();
        world.wait_for_soldier(&name, "state", "ended");
    }
    // The captain ended too, and it still is the nearest one. Then the colonel
    // comes next, and a worker cannot stand under it.
    for (retired, place) in [
        ("lieutenant-shop", "captain-shop"),
        ("captain-shop", "general"),
    ] {
        assert_eq!(superior(&world, "worker-shop"), retired);
        let _ = world.user(&["retire", retired, "--now"]).ok();
        assert_eq!(superior(&world, "worker-shop"), place);
        assert_eq!(world.soldier("worker-shop")["state"], "ended");
    }
    let _ = world.user(&["retire", "colonel-move", "--now"]).ok();
    let _ = world.user(&["retire", "general", "--now"]).ok();
    assert_eq!(superior(&world, "worker-shop"), "user");
}

// VERIFIES chain:orphan-moves-to-allowed-superior
#[test]
#[ignore = "A soldier without its superior moves up to an allowed one: needs `agents-army prune`"]
fn orphan_moves_to_allowed_superior() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let wiki = world.project("wiki");
    let general = world.open("general", "general", &shop.dir);
    let colonel = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let first = world.open_under(&colonel, "captain-shop", "captain", &shop.dir);
    let _ = world.open_under(&first, "worker-shop", "worker", &shop.dir);
    let other = world.open_under(&general, "colonel-wait", "colonel", &shop.dir);
    // Here a lieutenant that ended stands between.
    let second = world.open_under(&colonel, "captain-blog", "captain", &blog.dir);
    let lieutenant = world.open_under(&second, "lieutenant-blog", "lieutenant", &blog.dir);
    let _ = world.open_under(&lieutenant, "worker-blog", "worker", &blog.dir);
    let third = world.open("captain-wiki", "captain", &wiki.dir);
    let _ = world.open_under(&third, "worker-wiki", "worker", &wiki.dir);
    let ends = |agent: &Agent| {
        let name = agent.soldier().unwrap().to_owned();
        agent.kill();
        world.wait_for_soldier(&name, "state", "ended");
    };
    for agent in [&first, &lieutenant, &third] {
        ends(agent);
    }
    // A superior that ended can come back, so nothing moves yet.
    for (soldier, place) in [
        ("worker-shop", "captain-shop"),
        ("worker-blog", "lieutenant-blog"),
        ("worker-wiki", "captain-wiki"),
    ] {
        assert_eq!(superior(&world, soldier), place);
    }

    let _ = world.user(&["prune"]).ok();
    for (soldier, place) in [
        ("worker-shop", "general"),
        ("worker-blog", "captain-blog"),
        ("worker-wiki", "user"),
        ("captain-blog", "colonel-move"),
        ("colonel-move", "general"),
    ] {
        assert_eq!(superior(&world, soldier), place, "of {soldier}");
        // The news about its superior can start a turn.
        world.wait_for_soldier(soldier, "state", "idle");
    }

    // A captain that runs loses its colonel, and then its general.
    ends(&colonel);
    let _ = world.user(&["prune"]).ok();
    assert_eq!(superior(&world, "captain-blog"), "general");
    ends(&general);
    let _ = world.user(&["prune"]).ok();
    for (soldier, place) in [
        ("captain-blog", "user"),
        ("worker-blog", "captain-blog"),
        ("worker-shop", "user"),
        // Only a colonel waits for the next general.
        ("colonel-wait", "general"),
    ] {
        assert_eq!(superior(&world, soldier), place, "of {soldier}");
    }
    assert!(second.runs());
    let general = world.open("general", "general", &shop.dir);
    assert_eq!(superior(&world, "colonel-wait"), "general");
    assert_eq!(world.soldier("colonel-wait")["chain"], "general");
    assert!(other.runs());
    assert!(general.runs());
}

/// The general opens no worker under the captain, also with its name.
#[track_caller]
fn nobody_opens_below_another_superior(general: &Agent, dir: &Path) {
    let folder = dir.display().to_string();
    let words = [
        "open",
        "worker",
        &folder,
        "--new",
        "--superior",
        "captain-shop",
        "--brief",
        "-",
    ];
    let output = general.run_with_stdin(&words, BRIEF).refused();
    assert!(output.stderr.contains("captain-shop"), "{output}");
}

// VERIFIES chain:direct-superior-commands
#[test]
#[ignore = "Only the user and the direct superior command a soldier: needs `agents-army restart`, `agents-army retire`, `agents-army resume`, `agents-army promote`, and the refusal of `--superior` with the name of the superior that can do it"]
fn direct_superior_commands() {
    let world = World::new();
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let captain = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let worker = world.open_under(&captain, "worker-one", "worker", &shop.dir);
    let other = world.open_under(&captain, "worker-two", "worker", &shop.dir);
    let ended = world.open_under(&captain, "worker-ended", "worker", &shop.dir);
    ended.end();
    world.wait_for_soldier("worker-ended", "state", "ended");
    let before = world.soldiers();

    for caller in [&general, &other] {
        for words in [
            &["retire", "worker-one"][..],
            &["retire", "worker-one", "--now"],
            &["restart", "worker-one"],
            &["promote", "worker-one", "lieutenant"],
            &["resume", "worker-ended"],
        ] {
            let output = caller.run(words).refused();
            assert!(output.stderr.contains("captain-shop"), "{output}");
            assert_eq!(world.soldiers(), before, "after {output}");
            assert!(worker.runs());
        }
    }
    nobody_opens_below_another_superior(&general, &shop.dir);
    assert_eq!(world.soldiers(), before);

    // The direct superior and the user can do it.
    let _ = captain.run(&["restart", "worker-one"]).ok();
    let again = world.agent("worker-one");
    assert_ne!(again.pid(), worker.pid());
    let _ = world.user(&["restart", "worker-one"]).ok();
    assert_ne!(world.agent("worker-one").pid(), again.pid());
    let _ = captain.run(&["resume", "worker-ended"]).ok();
    world.wait_for_soldier("worker-ended", "state", "idle");
    let _ = captain.run(&["retire", "worker-ended", "--now"]).ok();
    // The same counts for a soldier that its superior retired.
    let output = general.run(&["resume", "worker-ended"]).refused();
    assert!(output.stderr.contains("captain-shop"), "{output}");
    let _ = captain.run(&["retire", "worker-one", "--now"]).ok();
    let _ = world.user(&["retire", "worker-two", "--now"]).ok();
    assert_eq!(world.soldiers().len(), 2);
}

// VERIFIES chain:user-decides-a-move
#[test]
#[ignore = "A move needs the decision of the user: needs `agents-army adopt`, `agents-army promote`, and `agents-army move`"]
fn user_decides_a_move() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let _ = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let lead = world.open("captain-blog", "captain", &blog.dir);
    let stays = |words: &[&str], soldier: &str| {
        let place = superior(&world, soldier);
        let _ = general.run(words).refused();
        assert_eq!(superior(&world, soldier), place, "after {words:?}");
    };

    // No authorization, one without an answer, and one with a no.
    let to_general = |soldier| ["move", soldier, "general"];
    stays(&to_general("captain-shop"), "captain-shop");
    let open = ask_for(&general, "move captain-shop general");
    let refused_with = |words: &[&str], id: &str, soldier: &str| {
        stays(&[words, &["--order", id]].concat(), soldier);
    };
    refused_with(&to_general("captain-shop"), &open, "captain-shop");
    let _ = world.user(&["answer", &open, "2"]).ok();
    refused_with(&to_general("captain-shop"), &open, "captain-shop");

    // One for another soldier, another superior, or another action.
    let id = authorized(&world, &general, "move captain-shop general");
    refused_with(&to_general("captain-blog"), &id, "captain-blog");
    refused_with(
        &["move", "captain-shop", "colonel-move"],
        &id,
        "captain-shop",
    );
    let _ = general
        .run(&["move", "captain-shop", "general", "--order", &id])
        .ok();
    assert_eq!(superior(&world, "captain-shop"), "general");

    // The user needs none, and the used one serves no second time.
    let _ = world.user(&["move", "captain-shop", "user"]).ok();
    assert_eq!(superior(&world, "captain-shop"), "user");
    refused_with(&to_general("captain-shop"), &id, "captain-shop");

    // An adoption.
    let wiki = world.project("wiki");
    let (agent, name) = by_hand(&world, &wiki.dir);
    let adopt = ["adopt", &name, "worker", "--name", "worker-wiki"];
    let other = authorized(&world, &general, "move captain-blog general");
    stays(&adopt, &name);
    refused_with(&adopt, &other, &name);
    assert!(agent.runs());
    let id = authorized(&world, &general, &format!("adopt {name} worker general"));
    let _ = general.run(&[&adopt[..], &["--order", &id]].concat()).ok();
    assert_eq!(superior(&world, "worker-wiki"), "general");

    // A promotion to another superior.
    world.wait_for_soldier("worker-wiki", "state", "idle");
    let promote = [
        "promote",
        "worker-wiki",
        "captain",
        "--superior",
        "colonel-move",
    ];
    stays(&promote, "worker-wiki");
    refused_with(&promote, &id, "worker-wiki");
    assert_eq!(world.soldier("worker-wiki")["rank"], "worker");
    let id = authorized(&world, &general, "promote worker-wiki captain colonel-move");
    let _ = general
        .run(&[&promote[..], &["--order", &id]].concat())
        .ok();
    assert_eq!(superior(&world, "worker-wiki"), "colonel-move");

    // One that changes no superior is no move.
    let _ = world.open_under(&lead, "worker-blog", "worker", &blog.dir);
    let _ = lead.run(&["promote", "worker-blog", "lieutenant"]).ok();
    let soldier = world.soldier("worker-blog");
    assert_eq!(soldier["rank"], "lieutenant");
    assert_eq!(soldier["superior"], "captain-blog");
}

/// The captain `captain-shop` leads the project of this folder, under the general.
#[track_caller]
fn no_second_captain_opens(world: &World, dir: &Path, callers: &[&Agent]) {
    let folder = dir.display().to_string();
    let open = ["open", "captain", &folder, "--brief", "-", "--new"];
    let before = world.soldiers();

    let names_both = |output: Output| {
        let output = output.refused();
        // The first captain stands in the chain of the general.
        let _ = output.error_says("captain-shop").error_says("general");
        assert_eq!(world.soldiers(), before);
    };
    for caller in callers {
        names_both(caller.run_with_stdin(&open, BRIEF));
    }
    for superior in ["general", "colonel-move"] {
        let words = ["open", "captain", "--superior", superior, "--new"];
        names_both(world.user_in(dir, &words));
    }
    // With no `--new`, the user sees the captain that fits.
    let words = ["open", "captain", "--superior", "general"];
    let _ = world.user_in(dir, &words).ok().says("captain-shop");
    assert_eq!(world.soldiers(), before);
}

// VERIFIES chain:one-captain-per-project
#[test]
fn a_second_captain_does_not_open() {
    let world = World::new();
    let shop = world.project("shop");
    let fix = shop.worktree("fix");
    let general = world.open("general", "general", &shop.dir);
    let _ = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let colonel = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    no_second_captain_opens(&world, &fix, &[&general, &colonel]);
}

// VERIFIES chain:one-captain-per-project
#[test]
#[ignore = "One captain leads a project in each chain: needs `agents-army promote` and `agents-army move`"]
fn one_captain_per_project() {
    let world = World::new();
    let shop = world.project("shop");
    let fix = shop.worktree("fix");
    let general = world.open("general", "general", &shop.dir);
    let first = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let colonel = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let worker = world.open_under(&general, "worker-shop", "worker", &shop.dir);
    no_second_captain_opens(&world, &fix, &[&general, &colonel]);
    // A promotion and a move come to the same rule.
    let words = ["promote", "worker-shop", "captain", "--name", "second"];
    let _ = world.user(&words).refused().says("captain-shop");
    assert_eq!(world.soldier("worker-shop")["rank"], "worker");
    assert!(worker.runs());
    let _ = world.open("of-the-user", "captain", &shop.dir);
    for target in ["general", "colonel-move"] {
        let output = world.user(&["move", "of-the-user", target]).refused();
        assert!(output.text().contains("captain-shop"), "{output}");
        assert_eq!(superior(&world, "of-the-user"), "user");
    }

    // A captain that ended leads nothing.
    first.kill();
    world.wait_for_soldier("captain-shop", "state", "ended");
    let _ = world.user(&["move", "of-the-user", "general"]).ok();
    assert_eq!(superior(&world, "of-the-user"), "general");
}

// VERIFIES chain:captain-of-another-chain-warns
#[test]
fn an_opened_captain_of_another_chain_warns() {
    openings_warn(&World::new());
}

/// Two captains of `shop` stand under the user and one under the general, and the
/// same holds for `blog` with one captain each.
#[track_caller]
fn openings_warn(world: &World) {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let first = world.open("captain-first", "captain", &shop.dir);
    let folder = shop.dir.display().to_string();
    let words = [
        "open",
        "captain",
        &folder,
        "--name",
        "captain-second",
        "--brief",
        "-",
    ];
    let output = general.run_with_stdin(&words, BRIEF).ok();
    let _ = output.says("captain-first");
    assert_eq!(superior(world, "captain-second"), "general");
    assert!(world.agent("captain-second").runs());
    assert!(first.runs());

    // The chain of the second one is the one of the general.
    let words = ["open", "captain", "--new", "--name", "captain-third"];
    let output = world.user_in(&shop.dir, &words).ok();
    let text = output.text();
    let warning = text.lines().find(|line| line.contains("captain-second"));
    let warning = warning.unwrap_or_else(|| panic!("no warning in {output}"));
    assert!(warning.contains("general"), "{output}");
    assert_eq!(superior(world, "captain-third"), "user");

    // The captain of another chain takes no place for the user either.
    let blog = world.project("blog");
    let _ = world.open("captain-blog", "captain", &blog.dir);
    let words = [
        "open",
        "captain",
        "--superior",
        "general",
        "--name",
        "captain-fourth",
    ];
    let output = world.user_in(&blog.dir, &words).ok();
    let _ = output.error_says("captain-blog");
    assert_eq!(superior(world, "captain-fourth"), "general");
}

// VERIFIES chain:captain-of-another-chain-warns
#[test]
#[ignore = "A captain in another chain is only a warning: needs `agents-army restart`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, and `agents-army move`"]
fn captain_of_another_chain_warns() {
    let world = World::new();
    openings_warn(&world);
    let warns = |words: &[&str], other: &str| {
        let output = world.user(words).ok();
        let text = output.text();
        let warning = text.lines().find(|line| line.contains(other));
        let warning = warning.unwrap_or_else(|| panic!("no warning in {output}"));
        assert!(warning.contains("user"), "no chain in {output}");
    };
    warns(&["restart", "captain-fourth"], "captain-blog");
    let fourth = world.agent("captain-fourth");
    world.wait_for_soldier("captain-fourth", "state", "idle");
    fourth.end();
    world.wait_for_soldier("captain-fourth", "state", "ended");
    warns(&["resume", "captain-fourth"], "captain-blog");
    assert!(world.agent("captain-blog").runs());

    // Each other one comes into a chain of its own.
    for (project, name, change) in [
        ("tea", "captain-new", "adopt"),
        ("farm", "captain-late", "promote"),
        ("wiki", "captain-far", "move"),
    ] {
        let project = world.project(project);
        let known = format!("{name}-before");
        let _ = world.open(&known, "captain", &project.dir);
        match change {
            "adopt" => {
                let (_, by_hand) = by_hand(&world, &project.dir);
                warns(&["adopt", &by_hand, "captain", "--name", name], &known);
            }
            "promote" => {
                let _ = world.open("worker-late", "worker", &project.dir);
                world.wait_for_soldier("worker-late", "state", "idle");
                warns(
                    &["promote", "worker-late", "captain", "--name", name],
                    &known,
                );
            }
            _ => {
                let _ = world.open(name, "captain", &project.dir);
                warns(&["move", name, "general"], &known);
                assert_eq!(superior(&world, name), "general");
            }
        }
        assert_eq!(world.soldier(name)["rank"], "captain");
        assert!(world.agent(&known).runs());
    }
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
fn an_agent_by_hand_is_in_the_list() {
    agents_by_hand_are_listed(&World::new(), |_, _, _| {});
}

// VERIFIES chain:unknown-soldier-stands-under-user
#[test]
#[ignore = "A soldier that the program did not start stands under the user: needs `agents-army retire`"]
fn unknown_soldier_stands_under_user() {
    agents_by_hand_are_listed(&World::new(), |general, agent, name| {
        for words in [&["retire", name][..], &["retire", name, "--now"]] {
            let _ = general.run(words).refused();
            assert!(agent.runs());
        }
    });
}

/// The user starts two agents by hand. `then` gets the general, each of them, and
/// its name.
#[track_caller]
fn agents_by_hand_are_listed(world: &World, then: impl Fn(&Agent, &Agent, &str)) {
    // Without its settings, the agent tells nothing, and only its process shows.
    world.install_agent(&AgentProfile::new("robin").without_its_settings());
    let shop = world.project("shop");
    let blog = world.project("blog");
    let general = world.open("general", "general", &shop.dir);
    let first = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    // Before its first turn, two profiles fit the agent.
    let _ = first.wait_until_idle();
    first.start_turn("Hello.");
    first.end_turn();
    let terminal = world.in_terminal_with(&["robin"], &blog.dir, WIDE, &[]);
    let second = world.agent_on(&terminal);

    for (agent, dir) in [(&first, &shop.dir), (&second, &blog.dir)] {
        let dir = dir.display().to_string();
        let soldier = wait_for("soldier with no rank", || {
            let list = general.run(&["list", "--json"]).ok().json();
            let soldiers = list["soldiers"].as_array().unwrap();
            let mut unknown = soldiers.iter().filter(|soldier| soldier["rank"].is_null());
            // While several profiles count, the agent is `unknown`.
            let program = agent.program();
            unknown
                .find(|soldier| soldier["dir"] == dir && soldier["agent"] == program)
                .cloned()
        });
        assert_eq!(soldier["superior"], "user", "{soldier}");
        assert!(soldier["task"].is_null(), "{soldier}");
        let name = soldier["name"].as_str().unwrap();
        let _ = general.run(&["list"]).ok().says(name);
        then(&general, agent, name);
    }
}

/// The service could not look at a process above the caller, and says so.
#[track_caller]
fn is_a_call_of_nobody(output: Output, command: &str) {
    let text = output.refused().stderr.to_lowercase();
    for part in [
        "process",
        "too many open files",
        command,
        "agents-army doctor service",
    ] {
        assert!(text.contains(part), "no `{part}` in {text}");
    }
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn a_call_of_nobody_changes_nothing() {
    let world = World::new();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let question = worker.ask("Which way?");
    let (outside, _) = by_hand(&world, &blog.dir);
    let _ = world.unknown_soldier(&blog.dir);
    let known = (world.soldiers(), world.pending());
    let messages = worker.messages().len();

    let service = world.service.opens_one_more_file();
    let list = ["list"];
    let answer = ["answer", &question, "1"];
    for output in [world.user(&list), outside.run(&list)] {
        is_a_call_of_nobody(output, "agents-army list");
    }
    for output in [world.user(&answer), outside.run(&answer)] {
        is_a_call_of_nobody(output, &format!("agents-army answer {question}"));
    }
    // This one looks at the host itself.
    let doctor = world.user(&["doctor", "service"]);
    assert!(doctor.stdout.contains("ok"), "{doctor}");

    world.service.opens_each_file(service);
    assert_eq!((world.soldiers(), world.pending()), known);
    assert_eq!(worker.messages().len(), messages);
    let _ = world.user(&answer).ok();
    let _ = worker.wait_for_message("the first way");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
#[ignore = "A caller is a soldier or the user: needs `agents-army script` and `agents-army run`"]
fn a_call_of_nobody_starts_no_script() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.send_script("push-it", &["push"]);
    let (outside, _) = by_hand(&world, &blog.dir);
    let _ = world.unknown_soldier(&blog.dir);
    let known = world.pending();

    let service = world.service.opens_one_more_file();
    let run = ["run", "--yes"];
    is_a_call_of_nobody(outside.run(&run), "agents-army run --yes");
    is_a_call_of_nobody(world.user(&run), "agents-army run --yes");
    world.service.opens_each_file(service);
    assert_eq!(world.pending(), known);
    assert!(world.command_starts("push").is_empty());

    let terminal = world.in_terminal(&["agents-army", "run", "--yes"]);
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(world.command_starts("push").len(), 1);
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
#[ignore = "A caller is a soldier or the user: needs the dashboard"]
fn an_open_dashboard_stays_the_one_of_the_user() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let question = captain.ask("Which way?");
    let inbox = dashboard::open_item(&world, &question, "Which way?");
    let service = world.service.opens_one_more_file();
    is_a_call_of_nobody(world.user(&["list"]), "agents-army list");
    never_within(Duration::from_secs(1), "the end of the dashboard", || {
        inbox.end()
    });
    world.service.opens_each_file(service);
    inbox.shows("Which way?");
    dashboard::answer(&inbox, "1");
    let _ = captain.wait_for_message("the first way");
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
#[ignore = "A caller is a soldier or the user: needs `agents-army service restart`"]
fn a_restart_looks_at_its_caller_itself() {
    let world = World::new();
    let blog = world.project("blog");
    let (outside, _) = by_hand(&world, &blog.dir);
    let _ = world.unknown_soldier(&blog.dir);
    let service = Some(world.service.opens_one_more_file());
    is_a_call_of_nobody(world.user(&["list"]), "agents-army list");
    let restart = ["service", "restart"];
    let _ = outside.run(&restart).refused();
    assert_eq!(world.service.pid(), service);
    let _ = world.user(&restart).ok();
    assert_ne!(world.service.pid(), service);
    let _ = world.user(&["list"]).ok();
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn no_agent_answers() {
    let world = World::new();
    world.install_cage(&[]);
    let shop = world.project("shop");
    let blog = world.project("blog");
    world.configure(&format!(
        "[projects.\"{}\"]\nagent = \"caged\"\n",
        blog.dir.display()
    ));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let question = worker.ask("Which way?");
    let waits = || assert_eq!(world.pending()[0]["box"], "inbox");
    let (outside, _) = by_hand(&world, &shop.dir);
    let caged = world.open("worker-blog", "worker", &blog.dir);
    assert_eq!(world.cage_starts().len(), 1);
    for agent in [&outside, &caged] {
        let _ = agent.run(&["answer", &question, "1"]).refused();
        waits();
    }
    let answer = ["agents-army", "answer", &question, "1"];
    let _ = worker
        .run_program(&[&WITHOUT_THE_SOCKET[..], &answer].concat())
        .refused();
    waits();
    let _ = world.user(&["answer", &question, "1"]).ok();
    let _ = worker.wait_for_message("the first way");
}

/// A command that gets no socket of the soldier.
const WITHOUT_THE_SOCKET: [&str; 3] = ["env", "-u", "AGENTS_ARMY_SOCKET"];

/// A soldier starts a command that leaves the agent first, so nothing shows who
/// started it. The result is its exit code.
#[track_caller]
fn hidden(world: &World, worker: &Agent, words: &[&str]) -> String {
    let end = world.path("~/end");
    let _ = fs::remove_file(&end);
    let text = format!(
        "( while read -r _ _ _ parent _ < /proc/$BASHPID/stat && \
         [ \"$parent\" = $$ ]; do :; done; \"$@\"; echo $? > {0}.new; \
         mv {0}.new {0} ) < /dev/null > /dev/null 2>&1 &",
        end.display()
    );
    let start = [
        &WITHOUT_THE_SOCKET[..],
        &["bash", "-c", &text, "bash"],
        words,
    ]
    .concat();
    let _ = worker.run_program(&start).ok();
    wait_for("end of the hidden command", || {
        fs::read_to_string(&end).ok()
    })
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
#[ignore = "A caller is a soldier or the user: needs `agents-army script` and `agents-army run`"]
fn caller_is_soldier_or_user() {
    let world = World::new();
    world.install_command_that_ends("push", 0);
    world.install_cage(&[]);
    let shop = world.project("shop");
    let blog = world.project("blog");
    world.configure(&format!(
        "[projects.\"{}\"]\nagent = \"caged\"\n",
        blog.dir.display()
    ));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.send_script("push-it", &["push"]);
    let question = worker.ask("Which way?");
    let waits = || {
        let items = world.pending();
        // A refused command with no terminal can add an item of its own.
        for kind in ["script", "decision"] {
            let count = items.iter().filter(|item| item["kind"] == kind).count();
            assert_eq!(count, 1, "{items:?}");
        }
        assert!(world.command_starts("push").is_empty());
    };

    let (outside, _) = by_hand(&world, &shop.dir);
    let _ = outside.run(&["run", "--yes"]).refused();
    let _ = outside.run(&["answer", &question, "1"]).refused();
    waits();
    let caged = world.open("worker-blog", "worker", &blog.dir);
    assert_eq!(world.cage_starts().len(), 1);
    let _ = caged.run(&["answer", &question, "1"]).refused();
    let _ = caged.run(&["run", "--yes"]).refused();
    waits();

    // Without its socket, a process inside the agent is still the soldier.
    let answer = ["agents-army", "answer", &question, "1"];
    let _ = worker
        .run_program(&[&WITHOUT_THE_SOCKET[..], &answer].concat())
        .refused();
    waits();

    // This process leaves the agent first, so nothing shows who started it. It
    // gives no sign of the user, which an answer needs.
    assert_eq!(hidden(&world, &worker, &answer), "1\n");
    waits();
    // Each other command of it still counts as one of the user.
    assert_eq!(
        hidden(&world, &worker, &["agents-army", "run", "--yes"]),
        "0\n"
    );
    assert_eq!(world.command_starts("push").len(), 1);
}

// VERIFIES chain:open-questions-follow-the-soldier
#[test]
#[ignore = "Open questions stay with a moved soldier: needs `agents-army move`"]
fn open_questions_follow_the_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    let blog = world.project("blog");
    let first = world.open("captain-shop", "captain", &shop.dir);
    let second = world.open("captain-blog", "captain", &blog.dir);
    let worker = world.open_under(&first, "worker-shop", "worker", &shop.dir);
    let questions = [worker.ask("Which way?"), worker.ask("Which color?")];
    let _ = world.user(&["move", "worker-shop", "captain-blog"]).ok();
    assert_eq!(superior(&world, "worker-shop"), "captain-blog");
    let items = world.pending();
    for question in &questions {
        let item = items.iter().find(|item| item["id"] == **question);
        assert_eq!(item.unwrap()["soldier"], "worker-shop");
    }

    let _ = world.user(&["answer", &questions[0], "1"]).ok();
    let _ = world.user(&["answer", &questions[1], "2"]).ok();
    let _ = worker.wait_for_message("the first way");
    let _ = worker.wait_for_message("the second way");
    for captain in [&first, &second] {
        for message in captain.messages() {
            assert!(!message.contains("the first way"), "{message}");
            assert!(!message.contains("the second way"), "{message}");
        }
    }
}
