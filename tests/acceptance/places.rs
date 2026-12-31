//! The rules of `docs/specs/SPEC-places.md`.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::dashboard;
use crate::handoff::{ready, refresh};
use crate::support::{
    Agent, AgentProfile, BRIEF, BROWSER, Output, Project, Pty, WIDE, World, is_running,
    never_within, wait_for, wait_up_to,
};
use crate::{service, soldiers};

/// The time in which a session that must not come has to stay away.
const A_MOMENT: Duration = Duration::from_millis(500);

const ROOST: &str = "[places]\ndesktop = \"roost\"\n";

/// The user opens a soldier in a tab with more words than its rank and name.
#[track_caller]
fn open_with(world: &World, rank: &str, name: &str, dir: &Path, more: &[&str]) -> Agent {
    let words = ["open", rank, "--name", name, "--new"];
    let _ = world.user_in(dir, &[&words[..], more].concat()).ok();
    world.wait_for_soldier(name, "state", "idle");
    world.agent(name)
}

/// A soldier opens a worker under itself with more words.
#[track_caller]
fn worker_of(world: &World, superior: &Agent, name: &str, dir: &Path, more: &[&str]) -> Agent {
    let dir = dir.to_string_lossy();
    let words = [
        "open", "worker", &dir, "--name", name, "--new", "--brief", "-",
    ];
    let _ = superior
        .run_with_stdin(&[&words[..], more].concat(), BRIEF)
        .ok();
    world.wait_for_soldier(name, "state", "idle");
    world.agent(name)
}

/// The desktop that holds the session of a soldier.
#[track_caller]
fn desktop_of(world: &World, soldier: &str) -> Option<String> {
    let tab = world.terminal.tab_of(soldier);
    world.desktop.desktop_of(&tab.desktop_window)
}

#[track_caller]
fn session_of(world: &World, soldier: &str) -> String {
    world.terminal.tab_of(soldier).session
}

fn has_a_tab(world: &World, soldier: &str) -> bool {
    let mut tabs = world.terminal.tabs().into_iter();
    tabs.any(|tab| tab.soldier.as_deref() == Some(soldier))
}

/// The user types a command of the program in a terminal, in this folder.
#[track_caller]
fn type_in(world: &World, dir: &Path, words: &[&str]) -> Pty {
    world.in_terminal_with(&[&["agents-army"], words].concat(), dir, WIDE, &[])
}

/// Whether a text names each of the nine desktops.
fn names_the_desktops(output: &Output) -> bool {
    let words: Vec<&str> = output
        .stderr
        .split(|letter: char| !letter.is_alphanumeric())
        .collect();
    (1..=9).all(|number| words.contains(&number.to_string().as_str()))
}

// VERIFIES places:one-session-per-project
#[test]
fn one_session_per_project() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let blog = world.project("blog");
    let (login, cart) = (shop.worktree("login"), shop.worktree("cart"));
    let captain = open_with(&world, "captain", "captain-shop", &shop.dir, &[]);
    let _ = worker_of(&world, &captain, "worker-login", &login, &[]);
    let _ = open_with(&world, "worker", "worker-cart", &cart, &[]);
    let session = session_of(&world, "captain-shop");
    assert_eq!(session_of(&world, "worker-login"), session);
    assert_eq!(session_of(&world, "worker-cart"), session);
    let blogger = open_with(&world, "captain", "captain-blog", &blog.dir, &[]);
    assert_ne!(session_of(&world, "captain-blog"), session);
    assert_eq!(world.terminal.sessions().len(), 2);

    // Each desktop has a session of its own.
    let here = desktop_of(&world, "captain-shop").unwrap();
    let words = ["--desktop", "3"];
    let next = open_with(&world, "captain", "captain-next", &shop.dir, &words);
    let other = session_of(&world, "captain-next");
    assert_ne!(other, session);
    assert_eq!(desktop_of(&world, "captain-next").as_deref(), Some("3"));
    let _ = open_with(&world, "worker", "worker-three", &login, &words);
    assert_eq!(session_of(&world, "worker-three"), other);

    // Two sessions of the project are on one desktop.
    let id = world.terminal.tab_of("captain-next").desktop_window;
    world.desktop.move_window(&id, Some(&here));
    let words = ["--desktop", here.as_str()];
    let _ = worker_of(&world, &next, "worker-of-next", &cart, &words);
    assert_eq!(session_of(&world, "worker-of-next"), other);
    let _ = worker_of(&world, &captain, "worker-of-shop", &cart, &words);
    assert_eq!(session_of(&world, "worker-of-shop"), session);
    let _ = open_with(&world, "worker", "worker-of-the-user", &cart, &words);
    assert_eq!(session_of(&world, "worker-of-the-user"), session);
    // The superior stands in the session of another project.
    let _ = worker_of(&world, &blogger, "worker-of-blog", &cart, &words);
    assert_eq!(session_of(&world, "worker-of-blog"), session);
    assert_eq!(world.terminal.sessions().len(), 3);
    drop(world);
    a_desktop_that_cannot_tell_gets_a_new_session();
}

/// The program finds no session on a desktop then, and says why.
#[track_caller]
fn a_desktop_that_cannot_tell_gets_a_new_session() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let words = ["--desktop", "3"];
    let _ = open_with(&world, "captain", "captain-shop", &shop.dir, &words);
    let session = session_of(&world, "captain-shop");
    let text = "[ \"$1\" != desktops ] || { echo 'no window manager answers' >&2; exit 1; }\n\
                exec roost \"$1\"\n";
    world.install_shell_program("roost-now", text);
    let lines = ["desktops", "place", "focus"]
        .map(|action| format!("{action} = [\"roost-now\", \"{action}\"]\n"));
    let path = "~/.config/agents-army/desktops/roost.toml";
    world.write(path, &format!("[actions]\n{}", lines.concat()));

    let open = ["open", "worker", "--new", "--name", "worker-three"];
    let output = world.user_in(&shop.dir, &[&open[..], &words].concat()).ok();
    let _ = output.error_says("no window manager answers");
    let new = session_of(&world, "worker-three");
    assert_ne!(new, session);
    assert_eq!(world.terminal.sessions().len(), 2);
    assert_eq!(desktop_of(&world, "worker-three").as_deref(), Some("3"));

    // A soldier with no desktop uses a session of its project as always.
    let _ = open_with(&world, "worker", "worker-plain", &shop.dir, &[]);
    assert!([session, new].contains(&session_of(&world, "worker-plain")));
    assert_eq!(world.terminal.sessions().len(), 2);
}

/// The words of an opening of a new soldier with this name.
fn named(words: &[&str], name: &str) -> Vec<String> {
    let words = [words, &["--name", name, "--new"]].concat();
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[track_caller]
fn starts(world: &World, dir: &Path, words: &[String]) -> Pty {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    type_in(world, dir, &words)
}

/// The soldier runs in the terminal of the caller, and it has no tab.
#[track_caller]
fn runs_here(world: &World, terminal: &Pty, soldier: &str) -> Agent {
    let agent = world.agent_on(terminal);
    assert_eq!(agent.soldier(), Some(soldier));
    world.wait_for_soldier(soldier, "state", "idle");
    assert!(terminal.end().is_none());
    assert!(!has_a_tab(world, soldier), "a tab of {soldier}");
    agent
}

/// The world has no general yet.
#[track_caller]
fn helpers_follow_their_caller(world: &World, dir: &Path) {
    // A helper follows the same rule.
    let _ = world.open("general", "general", dir);
    let session = session_of(world, "general");
    for rank in ["aide", "colonel"] {
        let soldier = format!("{rank}-here");
        let words = named(&["open", rank, "--scope", "here"], &soldier);
        let _ = runs_here(world, &starts(world, dir, &words), &soldier);
        let soldier = format!("{rank}-tab");
        let words = named(&["open", rank, "--scope", "tab", "--tab"], &soldier);
        assert_eq!(starts(world, dir, &words).wait_for_the_end(), 0);
        assert_eq!(session_of(world, &soldier), session);
    }
}

// VERIFIES places:caller-gives-the-place
#[test]
fn caller_gives_the_place_of_an_opening() {
    let world = World::new();
    let (shop, ..) = openings_follow_their_caller(&world);
    helpers_follow_their_caller(&world, &shop.dir);
}

#[track_caller]
fn openings_follow_their_caller(world: &World) -> (Project, Pty, Agent) {
    let shop = world.project("shop");
    let terminal = starts(world, &shop.dir, &named(&["open", "worker"], "worker-here"));
    let here = runs_here(world, &terminal, "worker-here");
    assert!(world.terminal.sessions().is_empty());
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = worker_of(world, &captain, "worker-tab", &shop.dir, &[]);
    let _ = world.terminal.tab_of("worker-tab");

    // The options choose the other place.
    let command = starts(
        world,
        &shop.dir,
        &named(&["open", "worker", "--tab"], "worker-chosen"),
    );
    assert_eq!(command.wait_for_the_end(), 0);
    let _ = world.terminal.tab_of("worker-chosen");
    (shop, terminal, here)
}

// VERIFIES places:caller-gives-the-place
#[test]
#[ignore = "The caller gives the place: needs `agents-army resume`"]
fn caller_gives_the_place() {
    let world = World::new();
    let (shop, terminal, here) = openings_follow_their_caller(&world);
    // A resume follows the same rule.
    here.end();
    terminal.wait_for_the_end();
    world.wait_for_soldier("worker-here", "state", "ended");
    let terminal = type_in(&world, &shop.dir, &["resume", "worker-here"]);
    let here = runs_here(&world, &terminal, "worker-here");
    here.end();
    terminal.wait_for_the_end();
    world.wait_for_soldier("worker-here", "state", "ended");
    let command = type_in(&world, &shop.dir, &["resume", "worker-here", "--tab"]);
    assert_eq!(command.wait_for_the_end(), 0);
    let _ = world.terminal.tab_of("worker-here");
    world.agent("worker-here").end();
    world.wait_for_soldier("worker-here", "state", "ended");
    let _ = world.user(&["resume", "worker-here"]).ok();
    let _ = world.terminal.tab_of("worker-here");

    helpers_follow_their_caller(&world, &shop.dir);
    desktop_waits_for_a_tab();
}

/// The terminal of the user stays where it is, so `--desktop` counts only when
/// the soldier starts in a tab.
#[track_caller]
fn desktop_waits_for_a_tab() {
    let world = World::new();
    let shop = world.project("shop");
    let ends = |terminal: &Pty, soldier: &str| {
        let agent = world.agent_on(terminal);
        assert_eq!(agent.soldier(), Some(soldier));
        world.wait_for_soldier(soldier, "state", "idle");
        assert!(!has_a_tab(&world, soldier), "a tab of {soldier}");
        agent.end();
        terminal.wait_for_the_end();
        world.wait_for_soldier(soldier, "state", "ended");
    };
    let open = |soldier: &str, more: &[&str]| {
        let words = ["open", "worker", "--new", "--name", soldier];
        type_in(&world, &shop.dir, &[&words[..], more].concat())
    };
    // With no desktop profile, the terminal still takes the soldier.
    ends(&open("worker-plain", &["--desktop", "3"]), "worker-plain");

    world.configure(ROOST);
    ends(&open("worker-far", &["--desktop", "3"]), "worker-far");
    let words = ["resume", "worker-plain", "--desktop", "4"];
    ends(&type_in(&world, &shop.dir, &words), "worker-plain");
    for (soldier, desktop) in [("worker-far", "3"), ("worker-plain", "4")] {
        let _ = world.user(&["resume", soldier]).ok();
        world.wait_for_soldier(soldier, "state", "idle");
        assert_eq!(desktop_of(&world, soldier).as_deref(), Some(desktop));
    }
    let command = open("worker-tab", &["--tab", "--desktop", "5"]);
    assert_eq!(command.wait_for_the_end(), 0, "{}", command.screen());
    assert_eq!(desktop_of(&world, "worker-tab").as_deref(), Some("5"));
}

/// The soldiers of a session, without a tab that belongs to the user.
#[track_caller]
fn soldiers_beside(world: &World, soldier: &str) -> Vec<String> {
    let session = session_of(world, soldier);
    let mut tabs = world.terminal.tabs();
    tabs.retain(|tab| tab.session == session);
    tabs.into_iter().filter_map(|tab| tab.soldier).collect()
}

// VERIFIES places:tabs-follow-the-ranks
#[test]
fn new_tabs_follow_the_ranks() {
    let world = World::new();
    let _ = openings_follow_the_ranks(&world);
}

#[track_caller]
fn openings_follow_the_ranks(world: &World) -> [&'static str; 7] {
    let shop = world.project("shop");
    let general = world.open("general", "general", &shop.dir);
    let _ = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let _ = world.open_under(&general, "aide-news", "aide", &shop.dir);
    assert_eq!(
        soldiers_beside(world, "general"),
        ["general", "colonel-move", "aide-news"]
    );

    let _ = world.open("worker-one", "worker", &shop.dir);
    let _ = world.open("lieutenant-shop", "lieutenant", &shop.dir);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // A tab with no soldier keeps its place, and does not count.
    let of_the_user = world.in_a_tab_after("lieutenant-shop", &["sh"]).id;
    let _ = world.open("worker-two", "worker", &shop.dir);
    let _ = world.open("lieutenant-two", "lieutenant", &shop.dir);
    let _ = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let _ = world.open_under(&captain, "aide-captain-shop-two", "aide", &shop.dir);
    let order = [
        "aide-captain-shop-one",
        "aide-captain-shop-two",
        "captain-shop",
        "lieutenant-shop",
        "lieutenant-two",
        "worker-one",
        "worker-two",
    ];
    assert_eq!(soldiers_beside(world, "captain-shop"), order);
    let session = session_of(world, "captain-shop");
    let mut tabs = world.terminal.tabs();
    tabs.retain(|tab| tab.session == session);
    assert_eq!(tabs[0].soldier, None);
    assert_eq!(tabs[5].id, of_the_user);
    order
}

// VERIFIES places:tabs-follow-the-ranks
#[test]
#[ignore = "The tabs stand in the order of the ranks: needs `agents-army restart`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, `agents-army handoff`, and `agents-army refresh`"]
fn tabs_follow_the_ranks() {
    let world = World::new();
    let mut order = openings_follow_the_ranks(&world);
    // A resumed soldier goes after the tabs of its rank.
    for (soldier, resumed) in [
        ("worker-one", [5, 6]),
        ("lieutenant-shop", [3, 4]),
        ("captain-shop", [2, 2]),
    ] {
        world.terminal.tab_of(soldier).close();
        world.wait_for_soldier(soldier, "state", "ended");
        let _ = world.user(&["resume", soldier]).ok();
        world.wait_for_soldier(soldier, "state", "idle");
        order[resumed[0]..=resumed[1]].rotate_left(1);
        let beside = "worker-two";
        assert_eq!(
            soldiers_beside(&world, beside),
            order,
            "after the resume of {soldier}"
        );
    }
    let captain = world.agent("captain-shop");

    // A restart and a refresh keep the place.
    for soldier in [order[5], order[3]] {
        let _ = world.user(&["restart", soldier]).ok();
        world.wait_for_soldier(soldier, "state", "idle");
        assert_eq!(
            soldiers_beside(&world, "captain-shop"),
            order,
            "after {soldier}"
        );
    }
    captain.start_turn("Go on in a fresh context.");
    let _ = ready(&captain, "refresh");
    let _ = refresh(&world, "captain-shop", &captain);
    assert_eq!(soldiers_beside(&world, "captain-shop"), order);
    drop(world);
    a_tab_of_the_user_gives_the_place();
}

/// The project has another session, and the agent is in one of the user.
#[track_caller]
fn a_tab_of_the_user_gives_the_place() {
    let world = World::new();
    let shop = world.project("shop");
    // Its home is the home of each helper too.
    let general = world.open("general", "general", &shop.dir);
    let _ = world.open_under(&general, "captain-shop", "captain", &shop.dir);
    let login = shop.worktree("login");
    let first = world.in_lark(&login, &["sh"]);
    let last = world.in_a_tab_behind(&first, &["sh"]);
    let ids = || -> Vec<String> {
        let mut tabs = world.terminal.tabs();
        tabs.retain(|tab| tab.session == first.session);
        tabs.into_iter().map(|tab| tab.id).collect()
    };
    // The user starts the agent from a shell, which goes on after it.
    let by_hand = |dir: &Path| {
        let line = format!("cd '{}' && claude; exec sh", dir.display());
        let tab = world.in_a_tab_behind(&first, &["sh", "-c", &line]);
        let agent = world.agent_on(tab.main());
        agent.wait_until_idle();
        agent.start_turn("The word is heron.");
        agent.end_turn();
        (world.unknown_soldier(dir), tab)
    };
    let adopt = |unknown: &str, words: &[&str]| {
        let under = ["--superior", "captain-shop"];
        let _ = world
            .user(&[&["adopt", unknown], words, &under].concat())
            .ok();
    };

    let (unknown, old) = by_hand(&login);
    adopt(&unknown, &["worker", "--name", "worker-one"]);
    old.main().wait_for_the_end();
    let new = world.terminal.tab_of("worker-one").id;
    assert_ne!(new, old.id);
    assert_eq!(ids(), [&first.id, &new, &last.id].map(String::clone));
    // The turn about its new place can still run.
    let words = ["promote", "worker-one", "worker", "--name", "worker-two"];
    wait_for("promotion", || (world.user(&words).code == 0).then_some(()));
    let new = world.terminal.tab_of("worker-two").id;
    assert_eq!(ids(), [&first.id, &new, &last.id].map(String::clone));

    // The user opened an editor beside the agent, so this part stays.
    let (unknown, old) = by_hand(&login);
    let editor = world.unsaved_text_in(&old, "buy red ink");
    adopt(&unknown, &["worker", "--name", "worker-three"]);
    old.main().wait_for_the_end();
    assert_eq!(editor.end(), None);
    let third = world.terminal.tab_of("worker-three").id;
    let tabs = [&first.id, &third, &old.id, &new, &last.id].map(String::clone);
    assert_eq!(ids(), tabs);

    // A helper goes to its superior.
    let (unknown, old) = by_hand(&world.path("~/.local/share/agents-army/home"));
    adopt(&unknown, &["aide", "--scope", "News"]);
    old.main().wait_for_the_end();
    let aide = "aide-captain-shop-news";
    assert_eq!(session_of(&world, aide), session_of(&world, "captain-shop"));
    assert_eq!(ids(), tabs);
}

// VERIFIES places:helper-stays-with-its-superior
#[test]
fn an_opened_helper_stands_beside_its_superior() {
    let world = World::new();
    let _ = helpers_open_beside_their_superior(&world);
    // The end of another world stops each agent, so this part comes last.
    helper_without_a_session_beside_it();
}

#[track_caller]
fn helpers_open_beside_their_superior(world: &World) -> Project {
    world.configure(&format!(
        "{ROOST}default = \"4\"\n\n[places.ranks]\naide = \"5\"\ncolonel = \"5\"\n"
    ));
    let shop = world.project("shop");
    let captain = open_with(
        world,
        "captain",
        "captain-shop",
        &shop.dir,
        &["--desktop", "2"],
    );
    let general = world.open("general", "general", &shop.dir);
    let sessions = world.terminal.sessions();

    let _ = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let _ = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let _ = world.open_under(&general, "aide-news", "aide", &shop.dir);
    let _ = world.open("aide-of-the-user", "aide", &shop.dir);
    for (helper, superior) in [
        ("aide-captain-shop-one", "captain-shop"),
        ("colonel-move", "general"),
        ("aide-news", "general"),
        ("aide-of-the-user", "general"),
    ] {
        let session = session_of(world, superior);
        assert_eq!(session_of(world, helper), session, "for {helper}");
    }
    assert_eq!(world.terminal.sessions(), sessions);
    assert_eq!(desktop_of(world, "captain-shop").as_deref(), Some("2"));

    // So neither of them takes a desktop.
    let before = world.soldier_names();
    for rank in ["aide", "colonel"] {
        let words = ["open", rank, "--scope", "far", "--desktop", "5"];
        let _ = world.user(&words).ends_with(2);
    }
    assert_eq!(world.soldier_names(), before);
    shop
}

// VERIFIES places:helper-stays-with-its-superior
#[test]
#[ignore = "A helper opens beside its superior: needs `agents-army resume`, `agents-army adopt`, and `agents-army promote`"]
fn helper_stays_with_its_superior() {
    let world = World::new();
    let shop = helpers_open_beside_their_superior(&world);
    // A resume, a place in the chain, and a new rank follow the same rule.
    let beside = |helper: &str, superior: &str| {
        world.wait_for_soldier(helper, "state", "idle");
        let session = session_of(&world, superior);
        assert_eq!(session_of(&world, helper), session, "for {helper}");
    };
    for (helper, superior) in [
        ("aide-captain-shop-one", "captain-shop"),
        ("colonel-move", "general"),
    ] {
        world.agent(helper).end();
        world.wait_for_soldier(helper, "state", "ended");
        let _ = world.user(&["resume", helper]).ok();
        beside(helper, superior);
    }
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    by_hand.wait_until_idle();
    by_hand.start_turn("The word is heron.");
    by_hand.end_turn();
    let unknown = world.unknown_soldier(&shop.dir);
    let words = ["adopt", &unknown, "aide", "--scope", "two"];
    let words = [&words[..], &["--superior", "captain-shop"]].concat();
    let _ = world.user(&words).ok();
    beside("aide-captain-shop-two", "captain-shop");

    let blog = world.project("blog");
    let worker = world.open("worker-blog", "worker", &blog.dir);
    worker.start_turn("The word is robin.");
    worker.end_turn();
    world.wait_for_soldier("worker-blog", "state", "idle");
    let words = ["promote", "worker-blog", "aide", "--scope", "three"];
    let more = ["--superior", "captain-shop", "--name", "aide-three"];
    let _ = world.user(&[&words[..], &more].concat()).ok();
    beside("aide-three", "captain-shop");
    // The end of another world stops each agent, so this part comes last.
    helper_without_a_session_beside_it();
}

/// Its superior is the user, or runs in a terminal of the user. So the helper
/// opens as each other soldier does.
#[track_caller]
fn helper_without_a_session_beside_it() {
    let world = World::new();
    world.configure(&format!(
        "{ROOST}default = \"4\"\n\n[places.ranks]\naide = \"5\"\n"
    ));
    let shop = world.project("shop");
    let words = ["--scope", "alone", "--superior", "user"];
    let _ = open_with(&world, "aide", "aide-alone", &shop.dir, &words);
    assert_eq!(desktop_of(&world, "aide-alone").as_deref(), Some("5"));

    let words = ["open", "captain", "--name", "captain-shop", "--new"];
    let terminal = type_in(&world, &shop.dir, &words);
    let captain = world.agent_on(&terminal);
    world.wait_for_soldier("captain-shop", "state", "idle");
    let _ = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    assert_eq!(
        desktop_of(&world, "aide-captain-shop-one").as_deref(),
        Some("5")
    );
}

/// The panes of the first tab, and the titles of the soldiers after it.
#[track_caller]
fn first_tab(world: &World, project: &Project, soldier: &str) -> Vec<Pty> {
    let session = session_of(world, soldier);
    let mut tabs = world.terminal.tabs();
    tabs.retain(|tab| tab.session == session);
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].soldier, None);
    assert_eq!(tabs[0].dir, project.dir);
    assert_eq!(tabs[1].soldier.as_deref(), Some(soldier));
    tabs.swap_remove(0).panes
}

/// The user types in the shell of a tab, which stands in the main checkout.
#[track_caller]
fn is_a_shell_in(shell: &Pty, dir: &Path) {
    shell.keys("echo \"it is $((40 + 2)) in $PWD\"\r");
    shell.shows(&format!("it is 42 in {}", dir.display()));
}

// VERIFIES places:first-tab-is-the-users
#[test]
fn first_tab_is_the_users() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let _ = world.open("worker-login", "worker", &login);
    let panes = first_tab(&world, &shop, "worker-login");
    assert_eq!(panes.len(), 2);
    assert!(panes[0].argv.join(" ").contains("quill"));
    let editor = world.empty_editor();
    is_a_shell_in(&panes[1], &shop.dir);
    // Only a new session gets such a tab.
    let _ = world.open("captain-shop", "captain", &shop.dir);
    assert_eq!(world.terminal.tabs().len(), 3);
    // The user ends the editor, and a shell takes its place.
    editor.close();
    is_a_shell_in(&panes[0], &shop.dir);

    // The terminal of the user names an editor, and the login shell does not.
    let world = World::new();
    world.login_shell_names_no_editor();
    let shop = world.project("shop");
    let output = world.user_in(&shop.dir, &["open", "captain"]).ok();
    assert!(!output.stderr.trim().is_empty(), "no warning in {output}");
    let panes = first_tab(&world, &shop, "captain-shop");
    assert_eq!(panes.len(), 2);
    for pane in &panes {
        is_a_shell_in(pane, &shop.dir);
    }

    let world = World::new();
    world.install_command("monitor");
    world.configure("[places]\nfirst_tab = [\"monitor --all\", \"shell\"]\n");
    let blog = world.project("blog");
    let _ = world.open("captain-blog", "captain", &blog.dir);
    let panes = first_tab(&world, &blog, "captain-blog");
    assert_eq!(panes.len(), 2);
    let monitor = world.running_command("monitor");
    assert_eq!(monitor.argv()[1..], ["--all"]);
    assert_eq!(monitor.dir(), blog.dir);
    is_a_shell_in(&panes[1], &blog.dir);

    let world = World::new();
    world.configure("[places]\nfirst_tab = []\n");
    let wiki = world.project("wiki");
    let _ = world.open("captain-wiki", "captain", &wiki.dir);
    assert_eq!(
        world.terminal.titles_beside("captain-wiki"),
        ["captain-wiki"]
    );
}

/// Of several paths, the winner of the configuration gives the desktop.
#[track_caller]
fn one_project_path_gives_the_desktop() {
    let world = World::new();
    let shop = world.project("shop");
    let paths = [
        ("~/Projects/shop", "~/Projects/*s*h*o*p*"),
        ("~/Projects/sh*p", "~/Projects/sho*"),
    ];
    for (number, (winner, other)) in paths.into_iter().enumerate() {
        world.configure(&format!(
            "{ROOST}\n[places.projects]\n\"{other}\" = \"6\"\n\"{winner}\" = \"5\"\n"
        ));
        let name = format!("worker-{number}");
        let _ = world.open(&name, "worker", &shop.dir);
        let place = desktop_of(&world, &name);
        assert_eq!(place.as_deref(), Some("5"), "with `{winner}`");
    }
}

/// The tables of the soldiers, the ranks, and the projects.
fn places_of(world: &World) -> String {
    let projects = world.path("~/Projects").display().to_string();
    format!(
        "[places.soldiers]\ncaptain-blog = \"2\"\n\n[places.ranks]\ncaptain = \"3\"\n\n\
         [places.projects]\n\"{projects}/*\" = \"6\"\n\"{projects}/shop\" = \"5\"\n"
    )
}

#[track_caller]
fn a_helper_and_no_match() {
    // For an aide and a colonel, the table of the soldiers does not count.
    let names = "aide-tea = \"4\"\ncolonel-tea = \"4\"\n";
    let world = World::new();
    world.configure(&format!(
        "{ROOST}default = \"9\"\n\n[places.soldiers]\n{names}"
    ));
    let home = world.path("~/");
    let _ = open_with(&world, "general", "general", &home, &[]);
    let scope = ["--scope", "The tea."];
    let words = [&scope[..], &["--superior", "user"]].concat();
    let _ = open_with(&world, "aide", "aide-tea", &home, &words);
    let _ = open_with(&world, "colonel", "colonel-tea", &home, &scope);
    for name in ["aide-tea", "colonel-tea"] {
        let place = desktop_of(&world, name);
        assert_eq!(place.as_deref(), Some("9"), "for {name}");
    }

    // Without a match, the desktop decides.
    let world = World::new();
    world.configure(ROOST);
    let tea = world.project("tea");
    let _ = world.open("captain-tea", "captain", &tea.dir);
    let _ = world.terminal.tab_of("captain-tea");
    let moved = |world: &World| {
        let actions = world.actions_of("roost");
        actions.iter().any(|(words, _)| words.contains("place"))
    };
    assert!(!moved(&world));
}

// VERIFIES places:desktop-by-the-first-match
#[test]
fn an_opening_takes_the_first_match() {
    let world = World::new();
    openings_take_the_first_match(&world);
    a_helper_and_no_match();
    one_project_path_gives_the_desktop();
}

#[track_caller]
fn openings_take_the_first_match(world: &World) {
    world.configure(&format!("{ROOST}default = \"9\"\n\n{}", places_of(world)));
    let shop = world.project("shop");
    let blog = world.project("blog");
    let far = world.project_at("~/elsewhere/tea");
    let option = ["--desktop", "7"];
    let cases: [(&str, &str, &Path, &[&str], &str); 6] = [
        ("captain", "captain-shop", &shop.dir, &[], "3"),
        ("captain", "captain-blog", &blog.dir, &[], "2"),
        ("captain", "captain-far", &far.dir, &option, "7"),
        ("worker", "worker-shop", &shop.dir, &[], "5"),
        ("worker", "worker-blog", &blog.dir, &[], "6"),
        ("worker", "worker-far", &far.dir, &[], "9"),
    ];
    for (rank, name, dir, words, desktop) in cases {
        let _ = open_with(world, rank, name, dir, words);
        let place = desktop_of(world, name);
        assert_eq!(place.as_deref(), Some(desktop), "for {name}");
    }
}

// VERIFIES places:desktop-by-the-first-match
#[test]
#[ignore = "The desktop comes from the first match: needs `agents-army resume`"]
fn desktop_by_the_first_match() {
    let world = World::new();
    openings_take_the_first_match(&world);
    // The option also wins over the name, and a resume takes it too.
    world.agent("captain-blog").end();
    world.wait_for_soldier("captain-blog", "state", "ended");
    let words = ["resume", "captain-blog", "--desktop", "8"];
    let _ = world.user(&words).ok();
    let place = desktop_of(&world, "captain-blog");
    assert_eq!(place.as_deref(), Some("8"));

    a_helper_and_no_match();

    // Without a desktop profile, the configuration places nothing.
    let world = World::new();
    world.configure(&places_of(&world));
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.terminal.tab_of("captain-shop");
    let ended = world.open("worker-back", "worker", &shop.dir);
    ended.end();
    world.wait_for_soldier("worker-back", "state", "ended");
    let before = world.soldiers();
    let tabs = world.terminal.tabs().len();
    for words in [
        &["open", "worker", "--new", "--name", "worker-far"][..],
        &["resume", "worker-back"],
    ] {
        let words = [words, &["--desktop", "3"]].concat();
        let output = world.user_in(&shop.dir, &words).refused();
        assert_eq!(world.soldiers(), before, "after {output}");
        assert_eq!(world.terminal.tabs().len(), tabs, "after {output}");
        assert_eq!(world.agents().len(), 1, "after {output}");
    }
    assert!(world.actions_of("roost").is_empty());
    drop(world);
    one_project_path_gives_the_desktop();
}

/// From now on, the list of the desktops lacks one of them.
#[track_caller]
fn without_the_desktop(world: &World, name: &str) {
    let text = format!(
        "all=$(roost \"$1\") || exit\n[ \"$1\" = desktops ] || {{ echo \"$all\"; exit; }}\n\
         echo \"${{all%%\\\"{name}\\\",*}}${{all#*\\\"{name}\\\",}}\"\n"
    );
    world.install_shell_program("roost-now", &text);
    let lines = ["desktops", "place", "focus"]
        .map(|action| format!("{action} = [\"roost-now\", \"{action}\"]\n"));
    let path = "~/.config/agents-army/desktops/roost.toml";
    world.write(path, &format!("[actions]\n{}", lines.concat()));
}

// VERIFIES places:unknown-desktop-opens-nothing
#[test]
fn an_opening_on_an_unknown_desktop_opens_nothing() {
    let world = World::new();
    let _ = openings_on_an_unknown_desktop(&world);
    desktop_with_no_names_stops_nothing();
}

#[track_caller]
fn openings_on_an_unknown_desktop(world: &World) -> Project {
    world.configure(&format!("{ROOST}\n[places.ranks]\nworker = \"11\"\n"));
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let tabs = world.terminal.tabs().len();

    let words = ["open", "worker", "--name", "worker-shop", "--new"];
    let of_the_user = world.user_in(&shop.dir, &words).ends_with(78);
    let words = [&words[..], &["--brief", "-"]].concat();
    let of_the_captain = captain.run_with_stdin(&words, BRIEF).ends_with(78);
    for output in [of_the_user, of_the_captain] {
        assert!(names_the_desktops(&output), "{output}");
        let _ = output.error_says("places.ranks.worker");
    }
    let words = ["open", "captain", "--name", "late", "--new"];
    let words = [&words[..], &["--desktop", "12"]].concat();
    let output = world.user_in(&shop.dir, &words).refused();
    assert!(names_the_desktops(&output), "{output}");

    assert_eq!(world.soldier_names(), ["captain-shop"]);
    assert_eq!(world.terminal.tabs().len(), tabs);
    assert_eq!(world.agents().len(), 1);
    shop
}

// VERIFIES places:unknown-desktop-opens-nothing
#[test]
#[ignore = "An unknown desktop opens nothing: needs `agents-army restart`, `agents-army resume`, `agents-army adopt`, `agents-army promote`, `agents-army refresh`, and `agents-army handoff`"]
fn unknown_desktop_opens_nothing() {
    let world = World::new();
    let shop = openings_on_an_unknown_desktop(&world);
    // The desktop of an ended soldier goes away.
    let words = ["--desktop", "7"];
    let far = open_with(&world, "captain", "captain-far", &shop.dir, &words);
    assert_eq!(desktop_of(&world, "captain-far").as_deref(), Some("7"));
    far.end();
    world.wait_for_soldier("captain-far", "state", "ended");
    let tabs = world.terminal.tabs().len();
    without_the_desktop(&world, "7");
    let output = world.user(&["resume", "captain-far"]).refused();
    for number in ["1", "2", "3", "4", "5", "6", "8", "9"] {
        let mut words = output
            .stderr
            .split(|letter: char| !letter.is_alphanumeric());
        assert!(words.any(|word| word == number), "no {number} in {output}");
    }
    assert_eq!(world.soldier("captain-far")["state"], "ended");
    assert_eq!(world.terminal.tabs().len(), tabs);
    assert_eq!(world.agents().len(), 1);
    desktop_with_no_names_stops_nothing();
    a_change_to_an_unknown_desktop_ends_nothing();
}

/// The program looks at the desktop before it ends the old process.
#[track_caller]
fn a_change_to_an_unknown_desktop_ends_nothing() {
    let world = World::new();
    let ranks = "[places.ranks]\ncaptain = \"11\"\naide = \"7\"\n";
    world.configure(&format!("{ROOST}\n{ranks}"));
    let shop = world.project("shop");
    let blog = world.project("blog");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("The word is heron.");
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let by_hand = world.in_lark(&blog.dir, &["claude"]);
    let by_hand = world.agent_on(by_hand.main());
    by_hand.wait_until_idle();
    by_hand.start_turn("The word is robin.");
    by_hand.end_turn();
    let unknown = world.unknown_soldier(&blog.dir);
    let before = (world.soldier("worker-shop"), world.terminal.tabs().len());
    for words in [
        ["promote", "worker-shop", "captain"],
        ["adopt", &unknown, "captain"],
    ] {
        let output = world.user(&words).ends_with(78);
        assert!(names_the_desktops(&output), "{output}");
        let _ = output.error_says("places.ranks.captain");
        assert!(worker.runs() && by_hand.runs());
        assert_eq!(world.agents().len(), 2);
        let after = (world.soldier("worker-shop"), world.terminal.tabs().len());
        assert_eq!(after, before);
    }

    // The desktop of a soldier goes away while it runs.
    let words = ["--scope", "The tea.", "--superior", "user"];
    let home = world.path("~/");
    let aide = open_with(&world, "aide", "aide-tea", &home, &words);
    assert_eq!(desktop_of(&world, "aide-tea").as_deref(), Some("7"));
    aide.start_turn("Go on in a fresh context.");
    let _ = ready(&aide, "refresh");
    let _ = aide.run(&["refresh"]).ok();
    without_the_desktop(&world, "7");
    aide.end_turn();
    let _ = world.wait_for_item("stuck", Some("aide-tea"));
    assert!(aide.runs());
    assert_eq!(world.soldier("aide-tea")["generation"], 1);
    let _ = world.user(&["restart", "aide-tea"]).ends_with(78);
    assert!(aide.runs());
    assert_eq!(world.agent("aide-tea").pid(), aide.pid());
}

/// The profile has no action that gives the names, so nobody can compare them.
#[track_caller]
fn desktop_with_no_names_stops_nothing() {
    let world = World::new();
    world.configure(&format!("{ROOST}\n[places.ranks]\nworker = \"7\"\n"));
    let lines = ["place", "focus"].map(|action| format!("{action} = [\"roost\", \"{action}\"]\n"));
    let path = "~/.config/agents-army/desktops/roost.toml";
    world.write(path, &format!("[actions]\n{}", lines.concat()));
    let shop = world.project("shop");
    let output = world.user_in(&shop.dir, &["open", "worker"]).ok();
    assert!(!output.stderr.trim().is_empty(), "no warning in {output}");
    assert_eq!(desktop_of(&world, "worker-shop").as_deref(), Some("7"));
}

/// The user makes the call with no terminal, where no profile fits.
fn no_terminal_opens_nothing(world: &World, dir: &Path) {
    for words in [&["open", "captain"][..], &["open", "general"]] {
        let _ = world
            .user_in(dir, words)
            .ends_with(1)
            .error_says("places.terminal")
            .error_says("--here");
        assert!(world.soldier_names().is_empty(), "{words:?}");
        assert!(world.agents().is_empty(), "{words:?}");
        assert!(world.terminal.sessions().is_empty(), "{words:?}");
    }
}

/// No terminal runs, and the call has none, as an entry of the desktop menu.
#[track_caller]
fn the_first_opening_starts_the_terminal() {
    let world = World::new();
    world.each_session_is_a_program();
    let shop = world.project("shop");
    let words = ["open", "captain"];
    let _ = world.user_in(&shop.dir, &words).ok();
    assert_eq!(world.terminal.sessions().len(), 1);
    let tabs = world.terminal.tabs();
    let soldiers: Vec<_> = tabs.iter().map(|tab| tab.soldier.as_deref()).collect();
    assert_eq!(soldiers, [None, Some("captain-shop")]);
    world.wait_for_soldier("captain-shop", "state", "idle");
}

/// The user opens a helper of `captain-shop`.
#[track_caller]
fn a_helper_runs_in_the_terminal_too(world: &World, dir: &Path) {
    let words = [
        "open",
        "aide",
        "--superior",
        "captain-shop",
        "--scope",
        "one",
    ];
    let third = type_in(world, dir, &words);
    let aide = world.agent_on(&third);
    assert_eq!(aide.soldier(), Some("aide-captain-shop-one"));
    assert!(world.terminal.sessions().is_empty());
}

// VERIFIES places:any-terminal-works
#[test]
fn an_opening_works_in_any_terminal() {
    the_first_opening_starts_the_terminal();

    let world = World::new();
    let (shop, _terminal, _) = a_host_with_no_window_system_opens_here(&world);
    a_helper_runs_in_the_terminal_too(&world, &shop.dir);
}

#[track_caller]
fn a_host_with_no_window_system_opens_here(world: &World) -> (Project, Pty, Agent) {
    // No profile of a terminal fits a host with no window system.
    fs::remove_file(world.path("~/.config/agents-army/terminals/lark.toml")).unwrap();
    let shop = world.project("shop");
    no_terminal_opens_nothing(world, &shop.dir);
    let terminal = type_in(world, &shop.dir, &["open", "captain"]);
    let captain = world.agent_on(&terminal);
    world.wait_for_soldier("captain-shop", "state", "idle");
    (shop, terminal, captain)
}

// VERIFIES places:any-terminal-works
#[test]
#[ignore = "A soldier opens in any terminal: needs `agents-army task start` and the dashboard"]
fn any_terminal_works() {
    the_first_opening_starts_the_terminal();

    let world = World::new();
    let (shop, _terminal, captain) = a_host_with_no_window_system_opens_here(&world);
    let words = [
        "task",
        "add",
        "add-login",
        "--summary",
        "A login.",
        "--order",
        "Build the login.",
        "--done-when",
        "It opens.",
    ];
    let _ = captain.run(&words).ok();

    let command = "agents-army resume worker-add-login";
    let _ = captain
        .run(&["task", "start", "add-login"])
        .ok()
        .says(command);
    assert_eq!(world.soldier("worker-add-login")["state"], "starting");
    let item = world.wait_for_item("stuck", Some("worker-add-login"));
    assert_eq!(item["title"], format!("terminal: {command}"));
    assert_eq!(item["box"], "inbox");
    let inbox = dashboard::open(&world, &[item["id"].as_str().unwrap()]);
    inbox.shows(command);
    dashboard::leave(&inbox);
    assert_eq!(world.agents().len(), 1);

    let words: Vec<&str> = command.split(' ').collect();
    let other = world.in_terminal(&words);
    let worker = world.agent_on(&other);
    world.wait_for_soldier("worker-add-login", "state", "idle");
    assert!(worker.first_message().contains("Build the login."));
    wait_for("list where nothing waits", || {
        world.pending().is_empty().then_some(())
    });

    a_helper_runs_in_the_terminal_too(&world, &shop.dir);
}

// VERIFIES places:any-terminal-works
#[test]
fn a_host_with_no_systemd_opens_only_here() {
    let world = World::before_setup();
    world.without_systemd();
    let mut service = world.command(&["service", "run"]).start();
    let shop = world.project("shop");

    let output = world.user_in(&shop.dir, &["open", "captain"]).ends_with(1);
    let output = output.error_says("systemd").error_says("--here");
    let profile = output.stderr.contains("lark") || output.stderr.contains("places.terminal");
    assert!(!profile, "{output}");
    assert!(world.agents().is_empty());
    assert!(world.terminal.sessions().is_empty());
    assert!(world.soldier_names().is_empty());

    let terminal = type_in(&world, &shop.dir, &["open", "captain", "--here"]);
    let captain = world.agent_on(&terminal);
    assert_eq!(captain.soldier(), Some("captain-shop"));
    world.wait_for_soldier("captain-shop", "state", "idle");
    assert!(world.terminal.sessions().is_empty());
    assert!(service.runs());
}

/// The lines of an action that gives no answer until the test mends it. They write
/// the process of each such command to `~/slow`.
pub fn slow(action: &str) -> String {
    format!("echo $$ >> ~/slow\nwhile [ -e ~/on-{action} ]; do sleep 0.05; done\n")
}

/// The program ended each command that gave no answer.
#[track_caller]
pub fn slow_commands_ended(world: &World) {
    let slow = world.read("~/slow");
    assert!(!slow.is_empty());
    for pid in slow.lines() {
        let pid = pid.parse().unwrap();
        wait_up_to(Duration::from_secs(15), "end of the slow command", || {
            (!is_running(pid)).then_some(())
        });
    }
}

/// The action got this number of seconds, and not much more.
#[track_caller]
pub fn ended_after(start: Instant, limit: u64) {
    let seconds = start.elapsed().as_secs();
    let right = limit - 1..limit + 9;
    assert!(right.contains(&seconds), "{seconds} seconds, not {limit}");
}

/// The command stops at the terminal that gives no answer in 10 seconds.
#[track_caller]
fn stops_at_the_slow_terminal(world: &World, dir: &Path, words: &[&str]) -> Output {
    world.before_the_action("lark-list", &slow("lark-list"));
    let start = Instant::now();
    let output = world.user_in(dir, words).ends_with(1);
    ended_after(start, 10);
    let output = output.error_says("lark").error_says("10 s");
    let error = output.stderr.to_lowercase();
    assert!(!error.contains("no terminal"), "{output}");
    slow_commands_ended(world);
    world.mend_the_action("lark-list");
    output
}

// VERIFIES places:any-terminal-works
#[test]
fn a_slow_terminal() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // This profile stands before the one that answers.
    world.install_shell_program("finch", &slow("finch-list"));
    world.write("~/on-finch-list", "");
    let actions = ["list", "open", "focus", "close", "screen"];
    let lines = actions.map(|action| format!("{action} = [\"finch\", \"{action}\"]\n"));
    let file = "~/.config/agents-army/terminals/finch.toml";
    world.write(file, &format!("[actions]\n{}", lines.concat()));

    let dir = shop.dir.display().to_string();
    let words = ["open", "worker", &dir, "--new", "--brief", "-"];
    let start = Instant::now();
    let output = captain.run_with_stdin(&words, BRIEF).ends_with(1);
    ended_after(start, 10);
    let output = output
        .error_says("finch")
        .error_says("10 s")
        .error_says("places.terminal");
    let error = output.stderr.to_lowercase();
    assert!(!error.contains("no terminal"), "{output}");
    slow_commands_ended(&world);
    assert_eq!(world.soldier_names(), ["captain-shop"]);
    assert_eq!(world.agents().len(), 1);
    let tabs = world.terminal.tabs();
    let soldiers = tabs.iter().filter(|tab| tab.soldier.is_some());
    assert_eq!(soldiers.count(), 1);
    assert_eq!(world.terminal.sessions().len(), 1);
}

// VERIFIES places:any-terminal-works
#[test]
fn a_slow_terminal_opens_nothing() {
    let world = World::new();
    world.script_the_actions();
    world.configure("[places]\nterminal = \"lark\"\n");
    let shop = world.project("shop");
    let words = ["open", "captain"];
    let output = stops_at_the_slow_terminal(&world, &shop.dir, &words);
    let mut steps = output.stderr.lines();
    let first = steps.find(|line| line.starts_with("next:"));
    assert!(first.is_some_and(|step| step.contains("again")), "{output}");
    assert!(world.terminal.sessions().is_empty());
    assert!(world.soldier_names().is_empty());
    assert!(world.agents().is_empty());

    // The terminal answers now, so the same command works.
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("captain-shop", "state", "idle");
}

// VERIFIES places:any-terminal-works
#[test]
#[ignore = "A soldier opens in any terminal: needs the report of a start and `agents-army restart`"]
fn a_slow_terminal_closes_no_tab() {
    let world = World::new();
    world.script_the_actions();
    // The hook at the start gives the rules, so the opening waits for its report.
    let robin = AgentProfile::new("robin").with_rules_from_its_hook();
    world.install_agent(&robin.without_its_settings());
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let words = ["open", "worker", "--new", "--name", "worker-robin"];
    let words = [&words[..], &["--agent", "robin"]].concat();
    let mut open = world.command(&words).dir(&shop.dir).start();
    let worker = world.agent("worker-robin");
    let tab = world.terminal.tab_of("worker-robin");
    // This command asks for the tabs too, and the opening goes on during this time.
    world.before_the_action("lark-list", &slow("lark-list"));
    let restart = world.command(&["restart", "captain-shop"]).start();
    wait_for("look at the tabs", || {
        world.path("~/slow").exists().then_some(())
    });
    // Both commands look in this time, and none of these looks gets an answer.
    never_within(Duration::from_secs(2), "the end of the opening", || {
        (!open.runs()).then_some(())
    });
    slow_commands_ended(&world);
    world.mend_the_action("lark-list");
    assert!(open.runs());
    let input = json!({ "hook": "on_start", "session_id": worker.conversation() });
    let _ = worker
        .run_with_stdin(&["event", "started"], &input.to_string())
        .ok();
    let _ = open.wait().ok();
    assert!(worker.runs());
    assert_eq!(world.terminal.tab_of("worker-robin").id, tab.id);
    let _ = restart.wait();
}

// VERIFIES places:any-terminal-works
#[test]
#[ignore = "A soldier opens in any terminal: needs `agents-army restart`"]
fn a_slow_terminal_refuses_a_restart() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let conversation = worker.conversation();
    let tab = world.terminal.tab_of("worker-shop").id;
    let words = ["restart", "worker-shop"];
    let _ = stops_at_the_slow_terminal(&world, &shop.dir, &words);
    // The old process runs on, in its tab.
    assert!(worker.runs());
    assert_eq!(world.agents().len(), 1);
    assert_eq!(world.terminal.tab_of("worker-shop").id, tab);
    assert_eq!(world.soldier("worker-shop")["state"], "idle");

    let _ = world.user(&words).ok();
    wait_for("end of the old process", || (!worker.runs()).then_some(()));
    world.wait_for_soldier("worker-shop", "state", "idle");
    assert_eq!(world.agent("worker-shop").conversation(), conversation);
}

// VERIFIES places:any-terminal-works
#[test]
#[ignore = "A soldier opens in any terminal: needs `agents-army adopt` and `agents-army promote`"]
fn a_slow_terminal_refuses_an_adoption_and_a_promotion() {
    let world = World::new();
    world.script_the_actions();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("Look at the door.");
    worker.end_turn();
    world.wait_for_soldier("worker-shop", "state", "idle");
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let unknown = world.unknown_soldier(&blog.dir);
    world.wait_for_soldier(&unknown, "state", "idle");
    let known = world.soldier_names();
    for (words, old, name) in [
        (
            &[
                "promote",
                "worker-shop",
                "captain",
                "--name",
                "captain-shop",
            ][..],
            &worker,
            "captain-shop",
        ),
        (&["adopt", &unknown, "worker"], &by_hand, "worker-blog"),
    ] {
        let _ = stops_at_the_slow_terminal(&world, &shop.dir, words);
        assert!(old.runs());
        let names = world.soldier_names();
        assert!(!names.iter().any(|listed| listed == name), "{names:?}");
        assert_eq!(names.len(), known.len());

        let _ = world.user(words).ok();
        assert!(!old.runs());
        world.wait_for_soldier(name, "state", "idle");
        assert_eq!(world.agent(name).conversation(), old.conversation());
    }
}

// VERIFIES places:any-terminal-works
#[test]
#[ignore = "A soldier opens in any terminal: needs `agents-army restart`, `agents-army refresh`, `agents-army handoff`, and the dashboard"]
fn a_refresh_waits_for_a_slow_terminal() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let worker = world.open("worker-shop", "worker", &shop.dir);
    worker.start_turn("Go on in a fresh context.");
    let _ = ready(&worker, "refresh");
    let _ = worker.run(&["refresh"]).ok();
    world.before_the_action("lark-list", &slow("lark-list"));
    worker.end_turn();
    let item = wait_up_to(Duration::from_secs(40), "stuck item", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["kind"] == "stuck" && item["soldier"] == "worker-shop")
    });
    assert!(worker.runs());
    assert_eq!(world.soldier("worker-shop")["generation"], 1);
    slow_commands_ended(&world);
    world.mend_the_action("lark-list");

    // The steps that end the agent by hand come only after this one.
    let restart = "agents-army restart worker-shop";
    let inbox = dashboard::open(&world, &[item["id"].as_str().unwrap()]);
    let _ = inbox.wait_until("the first step", |screen| screen.contains(restart));
    let screen = inbox.screen();
    let by_hand = screen.find("agents-army resume");
    assert!(
        by_hand.is_none_or(|place| screen.find(restart) < Some(place)),
        "{screen}"
    );
    dashboard::leave(&inbox);
    let _ = world.user(&["restart", "worker-shop"]).ok();
    wait_for("next generation", || {
        (world.soldier("worker-shop")["generation"] == 2).then_some(())
    });
    assert!(!worker.runs());
}

// VERIFIES places:any-terminal-works
// VERIFIES service:file-is-read-as-the-caller
#[test]
fn an_event_waits_for_a_slow_terminal() {
    let world = World::new();
    world.script_the_actions();
    let [shop, blog] = ["shop", "blog"].map(|name| world.project(name));
    let worker = world.open("worker-shop", "worker", &shop.dir);
    let by_hand = soldiers::by_hand(&world, &blog.dir);
    let there = by_hand.conversation();
    let name = world.unknown_soldier(&blog.dir);
    world.before_the_action("lark-list", &slow("lark-list"));
    let start = Instant::now();
    let output = service::event(&worker, "started", &there);
    ended_after(start, 10);
    slow_commands_ended(&world);
    world.mend_the_action("lark-list");
    assert_eq!(output.stderr.lines().count(), 1, "{output}");
    // The program does not know whether the agent has a tab.
    let output = output.error_says(&name).error_says("Projects/blog");
    let output = output.error_says(&by_hand.pid().to_string());
    let line = output.stderr.replace(&name, "").to_lowercase();
    for wrong in ["agents-army focus", " tab", "closed"] {
        assert!(!line.contains(wrong), "{output}");
    }
    assert_eq!(output.stdout.trim(), "", "{output}");
}

// VERIFIES places:profile-adds-a-terminal
#[test]
#[ignore = "A file adds a terminal or a desktop: needs `agents-army task start`, `agents-army resume`, `agents-army restart`, `agents-army adopt`, `agents-army promote`, `agents-army handoff`, `agents-army refresh`, and `agents-army doctor places`"]
fn profile_adds_a_terminal() {
    a_profile_of_the_user_opens_each_tab();
    a_late_tab_of_a_task_starts_no_agent();
    a_late_tab_of_a_known_soldier_starts_no_agent();
    a_session_with_no_place_is_named();
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_profile_of_the_user_gives_the_tabs() {
    a_profile_of_the_user_opens_each_tab();
}

/// The configuration names a terminal and a desktop that the user added or
/// replaced.
#[track_caller]
fn a_profile_of_the_user_opens_each_tab() {
    // `lark` comes first in the alphabet, so only the configuration picks `robin`.
    // The second pair replaces the two profiles that the program ships.
    for (terminal, desktop) in [("robin", "swift"), ("kitty", "dwm")] {
        let world = World::new();
        let mut log = String::new();
        for (kind, name, behind, actions) in [
            (
                "terminals",
                terminal,
                "lark",
                &["list", "open", "focus", "close", "screen"][..],
            ),
            (
                "desktops",
                desktop,
                "roost",
                &["desktops", "place", "focus"],
            ),
        ] {
            log = world.path("~/actions.log").display().to_string();
            let program = format!("{name}-remote");
            let text = format!("echo \"{name} $1\" >> '{log}'\nexec {behind} \"$1\"\n");
            world.install_shell_program(&program, &text);
            let lines: Vec<String> = actions
                .iter()
                .map(|action| format!("{action} = [\"{program}\", \"{action}\"]"))
                .collect();
            let path = format!("~/.config/agents-army/{kind}/{name}.toml");
            world.write(&path, &format!("[actions]\n{}\n", lines.join("\n")));
        }
        world.configure(&format!(
            "[places]\nterminal = \"{terminal}\"\ndesktop = \"{desktop}\"\ndefault = \"4\"\n"
        ));
        let shop = world.project("shop");
        let captain = world.open("captain-shop", "captain", &shop.dir);
        let _ = worker_of(&world, &captain, "worker-shop", &shop.dir, &[]);
        let _ = world.terminal.tab_of("worker-shop");
        assert_eq!(desktop_of(&world, "worker-shop").as_deref(), Some("4"));
        let _ = world.user(&["focus", "worker-shop"]).ok();
        let front = world.terminal.front().unwrap();
        assert_eq!(front.soldier.as_deref(), Some("worker-shop"));

        let log = world.read(&log);
        for action in ["open", "focus"] {
            let line = format!("{terminal} {action}");
            assert!(log.lines().any(|known| known == line), "{log}");
        }
        let line = format!("{desktop} place");
        assert!(log.lines().any(|known| known == line), "{log}");
    }
}

/// The terminal shows each new tab too late, after a resume, a restart, an
/// adoption, a promotion, and a refresh.
#[track_caller]
fn a_late_tab_of_a_known_soldier_starts_no_agent() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let names = ["to-resume", "to-restart", "to-promote", "to-refresh"];
    let [resumed, _, _, refreshed] =
        names.map(|name| worker_of(&world, &captain, name, &shop.dir, &[]));
    resumed.end();
    world.wait_for_soldier("to-resume", "state", "ended");
    let own = world.in_lark(&shop.dir, &["claude"]);
    let own = world.agent_on(own.main());
    let _ = own.wait_until_idle();
    own.start_turn("Hello.");
    own.end_turn();
    let own = world.unknown_soldier(&shop.dir);
    refreshed.start_turn("Go on in a fresh context.");
    let _ = ready(&refreshed, "refresh");
    let _ = refreshed.run(&["refresh"]).ok();

    let lines = format!("cat > ~/request-$$\n{}", slow("lark-open"));
    world.before_the_action("lark-open", &lines);
    let runs = [
        &["resume", "to-resume"][..],
        &["restart", "to-restart"],
        &["promote", "to-promote", "lieutenant"],
        &["adopt", &own, "worker", "--name", "to-adopt"],
    ]
    .map(|words| world.command(words).start());
    refreshed.end_turn();
    for run in runs {
        let output = run.wait().ends_with(1);
        let _ = output.error_says("late").error_says("agents-army");
    }
    let item = wait_up_to(Duration::from_secs(90), "item of the refresh", || {
        let mut items = world.pending().into_iter();
        items.find(|item| item["soldier"] == "to-refresh" && item["kind"] == "stuck")
    });
    assert_eq!(item["box"], "inbox", "{item}");
    slow_commands_ended(&world);
    world.mend_the_action("lark-open");

    // The tabs come now, and none of them starts an agent.
    let known = world.agents().len();
    let open = "for one in ~/request-*; do lark open < $one > /dev/null || exit 1; done";
    let terminal = world.in_terminal(&["bash", "-c", open]);
    assert_eq!(terminal.wait_for_the_end(), 0, "no late tab");
    never_within(A_MOMENT, "an agent in a late tab", || {
        (world.agents().len() != known).then_some(())
    });
    assert!(captain.runs());
    for name in names {
        let _ = world.user(&["resume", name]).ok();
        assert!(world.agent(name).runs());
    }
}

/// The desktop does not show the window of a session.
#[track_caller]
fn a_session_with_no_place_is_named() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    // Each check that names something to know or to repair.
    let about = || {
        let checks = world.user(&["doctor", "places", "--json"]).json();
        let mut checks = checks["checks"].as_array().unwrap().clone();
        checks.retain(|check| check["result"] != "ok");
        checks
    };
    let before = about();
    let session = world.terminal.tab_of("captain-shop").session;
    // A failure of the action gives a check too, which is another one.
    world.before_the_action("lark-list", "exit 3\n");
    let failure = about();
    let hides = r#"lark list | sed 's/"desktop_window": *"[^"]*"/"desktop_window":null/g'; exit"#;
    world.before_the_action("lark-list", &format!("{hides}\n"));
    let after = about();
    let names_it = |check: &serde_json::Value| {
        let text = check["text"].as_str().unwrap();
        text.contains("captain-shop") || text.contains(&session)
    };
    let mut new = after.iter().filter(|check| !before.contains(check));
    assert!(
        new.any(|check| names_it(check) && !failure.contains(check)),
        "{after:?}"
    );
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn an_action_ends_after_20_seconds() {
    let world = World::new();
    world.script_the_actions();
    world.configure(ROOST);
    let shop = world.project("shop");
    world.before_the_action("roost-place", &slow("roost-place"));
    let words = ["open", "captain", "--desktop", "3"];
    let start = Instant::now();
    let output = world.user_in(&shop.dir, &words).ok();
    ended_after(start, 20);
    let _ = output
        .error_says("warning")
        .error_says("place")
        .error_says("20 s");
    slow_commands_ended(&world);
    // The end of the command ends no session and no tab.
    world.wait_for_soldier("captain-shop", "state", "idle");
    assert!(world.agent("captain-shop").runs());
    let _ = world.terminal.tab_of("captain-shop");
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_failed_desktop_stops_no_opening() {
    for action in ["roost-desktops", "roost-place"] {
        // In one world, the second soldier can get a tab in the first session.
        let world = World::new();
        world.script_the_actions();
        world.configure(ROOST);
        let shop = world.project("shop");
        world.before_the_action(action, "echo 1 > ~/ran\nexit 3\n");
        let words = ["open", "captain", "--desktop", "3"];
        let output = world.user_in(&shop.dir, &words).ok();
        assert!(world.path("~/ran").exists(), "no {action}");
        let _ = output.error_says("warning");
        world.wait_for_soldier("captain-shop", "state", "idle");
        let _ = world.terminal.tab_of("captain-shop");
    }
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn a_failed_focus_possibly_worked() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let focus = ["focus", "captain-shop"];
    for lines in ["exit 3\n", "lark focus > /dev/null\nexit 3\n"] {
        world.before_the_action("lark-focus", lines);
        let output = world.user(&focus).ends_with(1);
        let _ = output.error_says("possibly").error_says("in front");
    }
    world.mend_the_action("lark-focus");
    let _ = world.user(&focus).ok();
}

/// The action `open` fails, and its tab opens when the test removes `~/late`. Then
/// the file `~/came` is there.
pub const LATE: &str = "input=$(</dev/stdin)\n\
    (while [ -e ~/late ]; do sleep 0.05; done\n\
    printf '%s' \"$input\" | lark open && echo 1 > ~/came\n\
    ) < /dev/null > /dev/null 2>&1 &\n\
    exit 3\n";

/// The tab that the terminal still had to open is there now.
#[track_caller]
pub fn the_late_tab_comes(world: &World) {
    world.mend_the_action("lark-open");
    fs::remove_file(world.path("~/late")).unwrap();
    wait_for("late tab", || world.path("~/came").exists().then_some(()));
}

/// The command stops at an `open` that gives no answer in 20 seconds. The terminal
/// opens the tab only after that.
#[track_caller]
fn the_tab_comes_too_late(world: &World, command: impl FnOnce() -> Output) {
    let known = world.soldier_names();
    let lines = format!("cat > ~/request\n{}", slow("lark-open"));
    world.before_the_action("lark-open", &lines);
    let start = Instant::now();
    let output = command().ends_with(1);
    ended_after(start, 20);
    let output = output.error_says("20 s").error_says("late");
    let words = output
        .stderr
        .split(|letter: char| !letter.is_alphanumeric());
    // The user can close a late tab that stays.
    for part in ["open", "close"] {
        assert!(
            words.clone().any(|word| word == part),
            "no `{part}` in {output}"
        );
    }
    slow_commands_ended(world);
    world.mend_the_action("lark-open");

    let open = "lark open < ~/request > /dev/null";
    let terminal = world.in_terminal(&["bash", "-c", open]);
    assert_eq!(terminal.wait_for_the_end(), 0, "no late tab");
    never_within(A_MOMENT, "an agent in the late tab", || {
        (world.agents().len() != known.len()).then_some(())
    });
    assert_eq!(world.soldier_names(), known);
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_tab_that_comes_too_late_starts_no_agent() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = ["open", "worker", "--new", "--name", "worker-shop"];
    the_tab_comes_too_late(&world, || world.user_in(&shop.dir, &words));
    wait_for("end of the late tab", || {
        (!has_a_tab(&world, "worker-shop")).then_some(())
    });
    assert!(captain.runs());

    // The name is free, and the next opening works.
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("worker-shop", "state", "idle");
}

// VERIFIES places:profile-adds-a-terminal
#[test]
#[ignore = "A file adds a terminal or a desktop: needs `agents-army task start`"]
fn a_tab_that_comes_too_late() {
    a_late_tab_of_a_task_starts_no_agent();
}

/// The start of a task gets no answer from the terminal in time.
#[track_caller]
fn a_late_tab_of_a_task_starts_no_agent() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let words = [
        "task",
        "add",
        "add-login",
        "--summary",
        "A login.",
        "--order",
        "Build the login.",
        "--done-when",
        "It opens.",
    ];
    let _ = captain.run(&words).ok();
    let start = ["task", "start", "add-login"];
    the_tab_comes_too_late(&world, || captain.run(&start));
    let list = captain.run(&["task", "list", "--json"]).ok().json();
    assert_eq!(list["tasks"][0]["status"], "todo", "{list}");

    let _ = captain.run(&start).ok();
    let worker = world.agent("worker-add-login");
    let _ = worker.wait_for_message("Build the login.");
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn an_agent_of_a_failed_opening_ends() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    world.write("~/hold", "");
    let lines = "lark open > /dev/null\nwhile [ -e ~/hold ]; do sleep 0.05; done\nexit 3\n";
    world.before_the_action("lark-open", lines);
    let words = ["open", "worker", "--new", "--name", "worker-shop"];
    let open = world.command(&words).dir(&shop.dir).start();
    let agent = world.agent("worker-shop");
    fs::remove_file(world.path("~/hold")).unwrap();
    let output = open.wait();
    assert_eq!(output.code, 1, "{output}");
    wait_for("end of the agent", || (!agent.runs()).then_some(()));
    wait_for("end of the soldier", || {
        (world.soldier_names() == ["captain-shop"]).then_some(())
    });
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_late_first_tab_stays() {
    let world = World::new();
    world.script_the_actions();
    let shop = world.project("shop");
    world.write("~/late", "");
    world.before_the_action("lark-open", LATE);
    let words = ["open", "captain"];
    let _ = world.user_in(&shop.dir, &words).refused();
    assert!(world.soldier_names().is_empty());
    the_late_tab_comes(&world);
    never_within(Duration::from_secs(1), "the end of the session", || {
        (world.terminal.sessions().len() != 1).then_some(())
    });
    assert!(world.agents().is_empty());
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn focus_command_moves_only_for_the_user() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let aide = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let words = ["--desktop", "7"];
    let _ = worker_of(&world, &captain, "worker-login", &shop.dir, &words);
    let tab = world.terminal.tab_of("worker-login");
    world.desktop.focus_the_browser();

    let output = aide.run(&["focus", "worker-login"]).ok();
    let words = output
        .stdout
        .split(|letter: char| !letter.is_alphanumeric());
    for part in [&tab.session, &tab.id, "7"] {
        let mut words = words.clone();
        assert!(words.any(|word| word == part), "no `{part}` in {output}");
    }
    never_within(A_MOMENT, "another focus", || {
        let focus = world.desktop.focus();
        (focus != BROWSER).then_some(focus)
    });

    for soldier in ["worker-login", "captain-shop", "aide-captain-shop-one"] {
        let _ = world.user(&["focus", soldier]).ok();
        let front = world.terminal.front().unwrap();
        assert_eq!(front.soldier.as_deref(), Some(soldier));
    }
    let _ = world.user(&["focus", "worker-nobody"]).refused();

    // A soldier leaves the tab of the user in front, too.
    let _ = captain.run(&["focus", "worker-login"]).ok();
    let front = world.terminal.front().unwrap();
    assert_eq!(front.soldier.as_deref(), Some("aide-captain-shop-one"));
}

// VERIFIES places:tab-carries-the-name
#[test]
fn the_title_of_the_agent_stays_off_the_tab() {
    let world = World::new();
    a_tab_keeps_the_name_of_its_soldier(&world);
}

#[track_caller]
fn a_tab_keeps_the_name_of_its_soldier(world: &World) {
    let shop = world.project("shop");
    let worker = world.open("worker-login", "worker", &shop.dir);
    let tab = world.terminal.tab_of("worker-login");
    assert_eq!(tab.title, "worker-login");
    worker.start_turn("Build the login.");
    worker.set_title("thinking about herons");
    tab.main().wait_until("title of the agent", |_| {
        tab.main().title() == "thinking about herons"
    });
    worker.end_turn();
    assert_eq!(world.terminal.tab_of("worker-login").title, "worker-login");
}

// VERIFIES places:tab-carries-the-name
#[test]
#[ignore = "The tab carries the name of the soldier: needs `agents-army promote`"]
fn tab_carries_the_name() {
    let world = World::new();
    a_tab_keeps_the_name_of_its_soldier(&world);
    // Another name is on the tab too.
    let words = [
        "promote",
        "worker-login",
        "lieutenant",
        "--name",
        "lieutenant-login",
    ];
    let _ = world.user(&words).ok();
    world.wait_for_soldier("lieutenant-login", "state", "idle");
    let titles = world.terminal.titles_beside("lieutenant-login");
    assert_eq!(titles[1..], ["lieutenant-login"]);
}
