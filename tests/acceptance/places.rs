//! The rules of `_docs/specs/SPEC-places.md`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::dashboard;
use crate::handoff::{ready, refresh};
use crate::support::{
    Agent, BRIEF, BROWSER, Output, Project, Pty, WIDE, World, never_within, wait_for,
};

/// The time in which a window that must not come has to stay away.
const A_MOMENT: Duration = Duration::from_millis(500);

const ROOST: &str = "[places]\ndesktop = \"roost\"\n";

/// The user opens a session in a tab with more words than its rank and name.
#[track_caller]
fn open_with(world: &World, rank: &str, name: &str, dir: &Path, more: &[&str]) -> Agent {
    let words = ["open", rank, "--name", name, "--new"];
    let _ = world.user_in(dir, &[&words[..], more].concat()).ok();
    world.wait_for_session(name, "state", "idle");
    world.agent(name)
}

/// A session opens a worker under itself with more words.
#[track_caller]
fn worker_of(world: &World, superior: &Agent, name: &str, dir: &Path, more: &[&str]) -> Agent {
    let dir = dir.to_string_lossy();
    let words = [
        "open", "worker", &dir, "--name", name, "--new", "--brief", "-",
    ];
    let _ = superior
        .run_with_stdin(&[&words[..], more].concat(), BRIEF)
        .ok();
    world.wait_for_session(name, "state", "idle");
    world.agent(name)
}

/// The desktop that holds the window of a session.
#[track_caller]
fn desktop_of(world: &World, session: &str) -> Option<String> {
    let tab = world.terminal.tab_of(session);
    world.desktop.desktop_of(&tab.desktop_window)
}

#[track_caller]
fn window_of(world: &World, session: &str) -> String {
    world.terminal.tab_of(session).window
}

fn has_a_tab(world: &World, session: &str) -> bool {
    let mut tabs = world.terminal.tabs().into_iter();
    tabs.any(|tab| tab.session.as_deref() == Some(session))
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

// VERIFIES places:one-window-per-project
#[test]
fn one_window_per_project() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let blog = world.project("blog");
    let (login, cart) = (shop.worktree("login"), shop.worktree("cart"));
    let captain = open_with(&world, "captain", "captain-shop", &shop.dir, &[]);
    let _ = worker_of(&world, &captain, "worker-login", &login, &[]);
    let _ = open_with(&world, "worker", "worker-cart", &cart, &[]);
    let window = window_of(&world, "captain-shop");
    assert_eq!(window_of(&world, "worker-login"), window);
    assert_eq!(window_of(&world, "worker-cart"), window);
    let _ = open_with(&world, "captain", "captain-blog", &blog.dir, &[]);
    assert_ne!(window_of(&world, "captain-blog"), window);
    assert_eq!(world.terminal.windows().len(), 2);

    // Each desktop has a window of its own.
    let here = desktop_of(&world, "captain-shop").unwrap();
    let words = ["--desktop", "3"];
    let next = open_with(&world, "captain", "captain-next", &shop.dir, &words);
    let other = window_of(&world, "captain-next");
    assert_ne!(other, window);
    assert_eq!(desktop_of(&world, "captain-next").as_deref(), Some("3"));
    let _ = open_with(&world, "worker", "worker-three", &login, &words);
    assert_eq!(window_of(&world, "worker-three"), other);

    // Two windows of the project are on one desktop.
    let id = world.terminal.tab_of("captain-next").desktop_window;
    world.desktop.move_window(&id, Some(&here));
    let words = ["--desktop", here.as_str()];
    let _ = worker_of(&world, &next, "worker-of-next", &cart, &words);
    assert_eq!(window_of(&world, "worker-of-next"), other);
    let _ = worker_of(&world, &captain, "worker-of-shop", &cart, &words);
    assert_eq!(window_of(&world, "worker-of-shop"), window);
    let _ = open_with(&world, "worker", "worker-of-the-user", &cart, &words);
    assert_eq!(window_of(&world, "worker-of-the-user"), window);
    assert_eq!(world.terminal.windows().len(), 3);
}

// VERIFIES places:caller-gives-the-place
#[test]
fn caller_gives_the_place() {
    let world = World::new();
    let shop = world.project("shop");
    let name = |words: &[&str], name: &str| -> Vec<String> {
        let words = [words, &["--name", name, "--new"]].concat();
        words.iter().map(|word| (*word).to_owned()).collect()
    };
    let start = |words: &[String]| {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        type_in(&world, &shop.dir, &words)
    };
    let runs_here = |terminal: &Pty, session: &str| {
        let agent = world.agent_on(terminal);
        assert_eq!(agent.session(), Some(session));
        world.wait_for_session(session, "state", "idle");
        assert!(terminal.end().is_none());
        assert!(!has_a_tab(&world, session), "a tab of {session}");
        agent
    };

    let terminal = start(&name(&["open", "worker"], "worker-here"));
    let here = runs_here(&terminal, "worker-here");
    assert!(world.terminal.windows().is_empty());
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = worker_of(&world, &captain, "worker-tab", &shop.dir, &[]);
    let _ = world.terminal.tab_of("worker-tab");

    // The options choose the other place.
    let command = start(&name(&["open", "worker", "--tab"], "worker-chosen"));
    assert_eq!(command.wait_for_the_end(), 0);
    let _ = world.terminal.tab_of("worker-chosen");

    // A resume follows the same rule.
    here.end();
    terminal.wait_for_the_end();
    world.wait_for_session("worker-here", "state", "ended");
    let terminal = type_in(&world, &shop.dir, &["resume", "worker-here"]);
    let here = runs_here(&terminal, "worker-here");
    here.end();
    terminal.wait_for_the_end();
    world.wait_for_session("worker-here", "state", "ended");
    let command = type_in(&world, &shop.dir, &["resume", "worker-here", "--tab"]);
    assert_eq!(command.wait_for_the_end(), 0);
    let _ = world.terminal.tab_of("worker-here");
    world.agent("worker-here").end();
    world.wait_for_session("worker-here", "state", "ended");
    let _ = world.user(&["resume", "worker-here"]).ok();
    let _ = world.terminal.tab_of("worker-here");

    // A helper follows the same rule.
    let _ = world.open("general", "general", &shop.dir);
    let window = window_of(&world, "general");
    for rank in ["aide", "colonel"] {
        let session = format!("{rank}-here");
        let words = name(&["open", rank, "--scope", "here"], &session);
        let _ = runs_here(&start(&words), &session);
        let session = format!("{rank}-tab");
        let words = name(&["open", rank, "--scope", "tab", "--tab"], &session);
        assert_eq!(start(&words).wait_for_the_end(), 0);
        assert_eq!(window_of(&world, &session), window);
    }
    desktop_waits_for_a_tab();
}

/// The terminal of the user stays where it is, so `--desktop` counts only when
/// the session starts in a tab.
#[track_caller]
fn desktop_waits_for_a_tab() {
    let world = World::new();
    let shop = world.project("shop");
    let ends = |terminal: &Pty, session: &str| {
        let agent = world.agent_on(terminal);
        assert_eq!(agent.session(), Some(session));
        world.wait_for_session(session, "state", "idle");
        assert!(!has_a_tab(&world, session), "a tab of {session}");
        agent.end();
        terminal.wait_for_the_end();
        world.wait_for_session(session, "state", "ended");
    };
    let open = |session: &str, more: &[&str]| {
        let words = ["open", "worker", "--new", "--name", session];
        type_in(&world, &shop.dir, &[&words[..], more].concat())
    };
    // With no desktop profile, the terminal still takes the session.
    ends(&open("worker-plain", &["--desktop", "3"]), "worker-plain");

    world.configure(ROOST);
    ends(&open("worker-far", &["--desktop", "3"]), "worker-far");
    let words = ["resume", "worker-plain", "--desktop", "4"];
    ends(&type_in(&world, &shop.dir, &words), "worker-plain");
    for (session, desktop) in [("worker-far", "3"), ("worker-plain", "4")] {
        let _ = world.user(&["resume", session]).ok();
        world.wait_for_session(session, "state", "idle");
        assert_eq!(desktop_of(&world, session).as_deref(), Some(desktop));
    }
    let command = open("worker-tab", &["--tab", "--desktop", "5"]);
    assert_eq!(command.wait_for_the_end(), 0, "{}", command.screen());
    assert_eq!(desktop_of(&world, "worker-tab").as_deref(), Some("5"));
}

// VERIFIES places:tabs-follow-the-ranks
#[test]
fn tabs_follow_the_ranks() {
    let world = World::new();
    let shop = world.project("shop");
    // The sessions of a window, without a tab that belongs to the user.
    let sessions = |beside: &str| -> Vec<String> {
        let window = window_of(&world, beside);
        let mut tabs = world.terminal.tabs();
        tabs.retain(|tab| tab.window == window);
        tabs.into_iter().filter_map(|tab| tab.session).collect()
    };
    let general = world.open("general", "general", &shop.dir);
    let _ = world.open_under(&general, "colonel-move", "colonel", &shop.dir);
    let _ = world.open_under(&general, "aide-news", "aide", &shop.dir);
    assert_eq!(
        sessions("general"),
        ["general", "aide-news", "colonel-move"]
    );

    let _ = world.open("worker-one", "worker", &shop.dir);
    let _ = world.open("lieutenant-shop", "lieutenant", &shop.dir);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.open("worker-two", "worker", &shop.dir);
    let _ = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let _ = world.open_under(&captain, "aide-captain-shop-two", "aide", &shop.dir);
    let order = sessions("captain-shop");
    let mut sorted = order.clone();
    // The rule gives no order for two sessions of one rank and superior.
    sorted[1..3].sort();
    sorted[4..].sort();
    assert_eq!(
        sorted,
        [
            "captain-shop",
            "aide-captain-shop-one",
            "aide-captain-shop-two",
            "lieutenant-shop",
            "worker-one",
            "worker-two"
        ]
    );

    // A restart and a refresh keep the place.
    for session in [&order[4], &order[3]] {
        let _ = world.user(&["restart", session]).ok();
        world.wait_for_session(session, "state", "idle");
        assert_eq!(sessions("captain-shop"), order, "after {session}");
    }
    captain.start_turn("Go on in a fresh context.");
    let _ = ready(&captain, "refresh");
    let _ = refresh(&world, "captain-shop", &captain);
    assert_eq!(sessions("captain-shop"), order);
}

// VERIFIES places:helper-stays-with-its-superior
#[test]
fn helper_stays_with_its_superior() {
    let world = World::new();
    world.configure(&format!(
        "{ROOST}default = \"4\"\n\n[places.ranks]\naide = \"5\"\ncolonel = \"5\"\n"
    ));
    let shop = world.project("shop");
    let captain = open_with(
        &world,
        "captain",
        "captain-shop",
        &shop.dir,
        &["--desktop", "2"],
    );
    let general = world.open("general", "general", &shop.dir);
    let windows = world.terminal.windows();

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
        let window = window_of(&world, superior);
        assert_eq!(window_of(&world, helper), window, "for {helper}");
    }
    assert_eq!(world.terminal.windows(), windows);
    assert_eq!(desktop_of(&world, "captain-shop").as_deref(), Some("2"));

    // So neither of them takes a desktop.
    let before = world.session_names();
    for rank in ["aide", "colonel"] {
        let words = ["open", rank, "--scope", "far", "--desktop", "5"];
        let _ = world.user(&words).ends_with(2);
    }
    assert_eq!(world.session_names(), before);
    helper_without_a_window_beside_it();
}

/// Its superior is the user, or runs in a terminal of the user. So the helper
/// opens as each other session does.
#[track_caller]
fn helper_without_a_window_beside_it() {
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
    world.wait_for_session("captain-shop", "state", "idle");
    let _ = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    assert_eq!(
        desktop_of(&world, "aide-captain-shop-one").as_deref(),
        Some("5")
    );
}

/// The panes of the first tab, and the titles of the sessions after it.
#[track_caller]
fn first_tab(world: &World, project: &Project, session: &str) -> Vec<Pty> {
    let window = window_of(world, session);
    let mut tabs = world.terminal.tabs();
    tabs.retain(|tab| tab.window == window);
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].session, None);
    assert_eq!(tabs[0].dir, project.dir);
    assert_eq!(tabs[1].session.as_deref(), Some(session));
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
    let _ = world.empty_editor();
    is_a_shell_in(&panes[1], &shop.dir);
    // Only a new window gets such a tab.
    let _ = world.open("captain-shop", "captain", &shop.dir);
    assert_eq!(world.terminal.tabs().len(), 3);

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

// VERIFIES places:desktop-by-the-first-match
#[test]
fn desktop_by_the_first_match() {
    let places = |world: &World| {
        let projects = world.path("~/Projects").display().to_string();
        format!(
            "[places.sessions]\ncaptain-blog = \"2\"\n\n[places.ranks]\ncaptain = \"3\"\n\n\
             [places.projects]\n\"{projects}/*\" = \"6\"\n\"{projects}/shop\" = \"5\"\n"
        )
    };
    let world = World::new();
    world.configure(&format!("{ROOST}default = \"9\"\n\n{}", places(&world)));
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
        let _ = open_with(&world, rank, name, dir, words);
        let place = desktop_of(&world, name);
        assert_eq!(place.as_deref(), Some(desktop), "for {name}");
    }
    // The option also wins over the name, and a resume takes it too.
    world.agent("captain-blog").end();
    world.wait_for_session("captain-blog", "state", "ended");
    let words = ["resume", "captain-blog", "--desktop", "8"];
    let _ = world.user(&words).ok();
    let place = desktop_of(&world, "captain-blog");
    assert_eq!(place.as_deref(), Some("8"));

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

    // Without a desktop profile, the configuration places nothing.
    let world = World::new();
    world.configure(&places(&world));
    let shop = world.project("shop");
    let _ = world.open("captain-shop", "captain", &shop.dir);
    let _ = world.terminal.tab_of("captain-shop");
    let ended = world.open("worker-back", "worker", &shop.dir);
    ended.end();
    world.wait_for_session("worker-back", "state", "ended");
    let before = world.sessions();
    let tabs = world.terminal.tabs().len();
    for words in [
        &["open", "worker", "--new", "--name", "worker-far"][..],
        &["resume", "worker-back"],
    ] {
        let words = [words, &["--desktop", "3"]].concat();
        let output = world.user_in(&shop.dir, &words).refused();
        assert_eq!(world.sessions(), before, "after {output}");
        assert_eq!(world.terminal.tabs().len(), tabs, "after {output}");
        assert_eq!(world.agents().len(), 1, "after {output}");
    }
    assert!(world.actions_of("roost").is_empty());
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
fn unknown_desktop_opens_nothing() {
    let world = World::new();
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

    assert_eq!(world.session_names(), ["captain-shop"]);
    assert_eq!(world.terminal.tabs().len(), tabs);
    assert_eq!(world.agents().len(), 1);

    // The desktop of an ended session goes away.
    let words = ["--desktop", "7"];
    let far = open_with(&world, "captain", "captain-far", &shop.dir, &words);
    assert_eq!(desktop_of(&world, "captain-far").as_deref(), Some("7"));
    far.end();
    world.wait_for_session("captain-far", "state", "ended");
    let tabs = world.terminal.tabs().len();
    without_the_desktop(&world, "7");
    let output = world.user(&["resume", "captain-far"]).refused();
    for number in ["1", "2", "3", "4", "5", "6", "8", "9"] {
        let mut words = output
            .stderr
            .split(|letter: char| !letter.is_alphanumeric());
        assert!(words.any(|word| word == number), "no {number} in {output}");
    }
    assert_eq!(world.session("captain-far")["state"], "ended");
    assert_eq!(world.terminal.tabs().len(), tabs);
    assert_eq!(world.agents().len(), 1);
}

/// The user makes the call with no terminal, where no profile fits.
fn no_terminal_opens_nothing(world: &World, dir: &Path) {
    for words in [&["open", "captain"][..], &["open", "general"]] {
        let _ = world
            .user_in(dir, words)
            .ends_with(1)
            .error_says("places.terminal")
            .error_says("--here");
        assert!(world.session_names().is_empty(), "{words:?}");
        assert!(world.agents().is_empty(), "{words:?}");
        assert!(world.terminal.windows().is_empty(), "{words:?}");
    }
}

// VERIFIES places:any-terminal-works
#[test]
fn any_terminal_works() {
    let world = World::new();
    // No profile of a terminal fits a host with no window system.
    fs::remove_file(world.path("~/.config/agents-army/terminals/lark.toml")).unwrap();
    let shop = world.project("shop");
    no_terminal_opens_nothing(&world, &shop.dir);
    let terminal = type_in(&world, &shop.dir, &["open", "captain"]);
    let captain = world.agent_on(&terminal);
    world.wait_for_session("captain-shop", "state", "idle");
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
    assert_eq!(world.session("worker-add-login")["state"], "starting");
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
    world.wait_for_session("worker-add-login", "state", "idle");
    assert!(worker.first_message().contains("Build the login."));
    wait_for("list where nothing waits", || {
        world.pending().is_empty().then_some(())
    });

    // A helper of the user runs in the terminal too.
    let words = [
        "open",
        "aide",
        "--superior",
        "captain-shop",
        "--scope",
        "one",
    ];
    let third = type_in(&world, &shop.dir, &words);
    let aide = world.agent_on(&third);
    assert_eq!(aide.session(), Some("aide-captain-shop-one"));
    assert!(world.terminal.windows().is_empty());
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn profile_adds_a_terminal() {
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
                &["list", "open", "focus", "close", "screen", "type"][..],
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
        assert_eq!(front.session.as_deref(), Some("worker-shop"));

        let log = world.read(&log);
        for action in ["open", "focus"] {
            let line = format!("{terminal} {action}");
            assert!(log.lines().any(|known| known == line), "{log}");
        }
        let line = format!("{desktop} place");
        assert!(log.lines().any(|known| known == line), "{log}");
    }
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn focus_command_moves_only_for_the_user() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let aide = world.open_under(&captain, "aide-captain-shop-one", "aide", &shop.dir);
    let words = ["--desktop", "3"];
    let _ = worker_of(&world, &captain, "worker-login", &shop.dir, &words);
    let tab = world.terminal.tab_of("worker-login");
    world.desktop.focus_the_browser();

    let output = aide.run(&["focus", "worker-login"]).ok();
    for part in [&tab.window, &tab.id] {
        assert!(output.stdout.contains(part.as_str()), "{output}");
    }
    never_within(A_MOMENT, "another focus", || {
        let focus = world.desktop.focus();
        (focus != BROWSER).then_some(focus)
    });

    for session in ["worker-login", "captain-shop", "aide-captain-shop-one"] {
        let _ = world.user(&["focus", session]).ok();
        let front = world.terminal.front().unwrap();
        assert_eq!(front.session.as_deref(), Some(session));
    }
    let _ = world.user(&["focus", "worker-nobody"]).refused();

    // A session leaves the tab of the user in front, too.
    let _ = captain.run(&["focus", "worker-login"]).ok();
    let front = world.terminal.front().unwrap();
    assert_eq!(front.session.as_deref(), Some("aide-captain-shop-one"));
}

// VERIFIES places:tab-carries-the-name
#[test]
fn tab_carries_the_name() {
    let world = World::new();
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

    // Another name is on the tab too.
    let words = [
        "promote",
        "worker-login",
        "lieutenant",
        "--name",
        "lieutenant-login",
    ];
    let _ = world.user(&words).ok();
    world.wait_for_session("lieutenant-login", "state", "idle");
    let titles = world.terminal.titles_beside("lieutenant-login");
    assert_eq!(titles[1..], ["lieutenant-login"]);
}
