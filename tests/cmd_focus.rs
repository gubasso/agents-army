//! The command `focus` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use support::{BROWSER, WIDE, World};

const ROOST: &str = "[places]\ndesktop = \"roost\"\n";

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn the_tab_of_a_soldier_comes_to_the_front_wherever_it_started() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    // The user starts one agent by hand, and one soldier in a terminal.
    let by_hand = world.in_lark(&shop.dir, &["claude"]);
    world.agent_on(by_hand.main()).wait_until_idle();
    let unknown = world.unknown_soldier(&shop.dir);
    let words = ["agents-army", "open", "worker", "--new", "--name=here"];
    let here = world.in_lark(&shop.dir, &words);
    world.agent_on(here.main()).wait_until_idle();

    for (name, tab) in [(unknown.as_str(), &by_hand), ("here", &here)] {
        world.desktop.focus_the_browser();
        let place = captain.run(&["focus", name]).ok();
        let _ = place.says(&tab.session).says(&tab.id);
        assert_eq!(world.desktop.focus(), BROWSER);
        let _ = world.user(&["focus", name]).ok();
        let front = world.terminal.front().unwrap();
        assert_eq!(front.id, tab.id, "for {name}");
        assert_eq!(world.desktop.focus(), tab.desktop_window);
    }
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn the_desktop_shows_the_window_of_the_tab() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let shown = || {
        let mut actions = world.actions_of("roost");
        actions.retain(|(action, _)| action == "focus");
        actions
    };
    let place = captain.run(&["focus", "captain-shop"]).ok();
    let window = world.terminal.tab_of("captain-shop").desktop_window;
    let desktop = world.desktop.desktop_of(&window).unwrap();
    let _ = place.says(&format!("on the desktop `{desktop}`"));
    assert_eq!(shown().len(), 0);
    // A window on every desktop is on no single one.
    world.desktop.move_window(&window, None);
    let place = captain.run(&["focus", "captain-shop"]).ok();
    let _ = place.never_says("desktop");
    let _ = world.user(&["focus", "captain-shop"]).ok();
    let actions = shown();
    assert_eq!(actions.len(), 1);
    let window = world.terminal.tab_of("captain-shop").desktop_window;
    assert_eq!(actions[0].1["window"], window);
}

// VERIFIES chain:caller-is-soldier-or-user
#[test]
fn no_agent_on_the_socket_of_the_user_moves_the_focus() {
    let world = World::new();
    world.configure(ROOST);
    let shop = world.project("shop");
    let lost = world.open("lost", "worker", &shop.dir);
    // The soldier leaves the records, and its agent runs on.
    std::fs::remove_dir_all(world.state_dir().join("soldiers")).unwrap();
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    let session = world.terminal.tab_of("captain-shop").session;
    let words = ["env", "-u", "AGENTS_ARMY_SOCKET", "agents-army"];
    let words = [&words[..], &["focus", "captain-shop"]].concat();
    for (who, agent) in [
        ("lost", &lost),
        ("soldier", &captain),
        ("by hand", &by_hand),
    ] {
        world.desktop.focus_the_browser();
        let _ = agent.run_program(&words).ok().says(&session);
        assert_eq!(world.desktop.focus(), BROWSER, "for {who}");
    }
    // The user in a terminal is no agent.
    let terminal = world.in_terminal(&["agents-army", "focus", "captain-shop"]);
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_ne!(world.desktop.focus(), BROWSER);
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn only_an_agent_shows_the_tab_of_its_soldier() {
    let world = World::new();
    let shop = world.project("shop");
    // Another program holds the variable of the soldier, in an earlier tab.
    let socket = world.runtime_dir().join("soldiers/here/sock");
    let socket = format!("AGENTS_ARMY_SOCKET={}", socket.display());
    let _other = world.in_lark(&shop.dir, &["env", &socket, "sleep", "600"]);
    let words = ["agents-army", "open", "worker", "--name=here"];
    let here = world.in_lark(&shop.dir, &words);
    world.agent_on(here.main()).wait_until_idle();
    let _ = world.user(&["focus", "here"]).ok();
    assert_eq!(world.terminal.front().unwrap().id, here.id);
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn a_soldier_whose_agent_lost_its_variable_has_its_tab() {
    let world = World::new();
    world.install_shell_program("bare", "env -u AGENTS_ARMY_SOCKET claude \"$@\"\n");
    world.enable_agent("claude", &["bare"], "claude");
    let shop = world.project("shop");
    let words = ["agents-army", "open", "worker", "--name=here"];
    let here = world.in_lark(&shop.dir, &words);
    let agent = world.agent_on(here.main());
    assert_eq!(agent.env("AGENTS_ARMY_SOCKET"), None);
    let _ = world.user(&["focus", "here"]).ok();
    assert_eq!(world.terminal.front().unwrap().id, here.id);
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn a_process_of_an_ended_soldier_is_no_place_of_it() {
    let world = World::new();
    let shop = world.project("shop");
    let words = ["agents-army", "open", "worker", "--name=here"];
    let here = world.in_lark(&shop.dir, &words);
    let agent = world.agent_on(here.main());
    agent.wait_until_idle();
    let _ = world.user(&["focus", "here"]).ok();
    let _ = agent.run(&["event", "ended"]).ok();
    world.wait_for_soldier("here", "state", "ended");
    assert!(agent.runs());
    let _ = world.user(&["focus", "here"]).refused();
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn a_soldier_with_no_tab_has_no_place() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("worker-shop", "worker", &shop.dir);
    let words = ["agents-army", "open", "worker", "--new", "--name=outside"];
    let terminal = world.in_terminal_with(&words, &shop.dir, WIDE, &[]);
    world.agent_on(&terminal).wait_until_idle();
    let _ = world
        .user(&["focus", "outside"])
        .refused()
        .error_says("outside");
    assert!(terminal.end().is_none());

    // A typing error leads to the soldier with the nearest name.
    let _ = world
        .user(&["focus", "worker-shpo"])
        .refused()
        .error_says("worker-shop");
    let _ = world.user(&["focus"]).ends_with(2);

    // The user closed the tab.
    world.terminal.tab_of("worker-shop").close();
    let _ = world.user(&["focus", "worker-shop"]).refused();
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn only_a_mistake_in_a_profile_in_use_stops_the_way_to_a_tab() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let focus = || {
        world.desktop.focus_the_browser();
        world.user(&["focus", "one"])
    };
    // The default takes the place of each key that nobody can read.
    world.write("~/.config/agents-army/rules/own.toml", "[broken\n");
    for (text, named) in [
        ("[places]\nterminal = 5\n", "places.terminal"),
        ("[places]\ndesktop = 7\n", "places.desktop"),
        ("[run]\njobs = 0\n", "run.jobs"),
        ("[places\n", "config.toml:1"),
    ] {
        world.configure(text);
        let shown = focus().ok().error_says("config.toml");
        let _ = shown.error_says(named);
        let front = world.terminal.front().unwrap();
        assert_eq!(front.soldier.as_deref(), Some("one"), "{text}");
    }

    let desktop = "~/.config/agents-army/desktops/roost.toml";
    let right = world.read(desktop);
    world.write(desktop, "[actions]\nfocus = 7\n");
    world.configure("");
    let _ = focus().ok();
    world.configure(ROOST);
    let _ = focus().ends_with(78).error_says("roost.toml:2");
    world.write(desktop, &right);
    // The tab stands in a terminal that is there, and the key counts all the same.
    for key in ["terminal", "desktop"] {
        world.configure(&format!("[places]\n{key} = \"nest\"\n"));
        let _ = focus().ends_with(78).error_says("nest");
    }
    world.configure(ROOST);
    // The profile of the tab counts, and no other one takes its place.
    let terminal = "~/.config/agents-army/terminals/lark.toml";
    world.write(terminal, "[actions]\nfocus = 7\n");
    let _ = focus().ends_with(78).error_says("lark.toml:2");
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_failure_hides_no_mistake_of_the_configuration() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    world.terminal.tab_of("one").close();
    world.configure("[places]\nterminal = 5\n");
    for name in ["one", "nobody"] {
        let shown = world.user(&["focus", name]).refused();
        let shown = shown.error_says("warning: ").error_says("config.toml");
        let _ = shown.error_says("places.terminal").error_says("error: ");
    }
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_terminal_shows_only_what_its_profile_can_do() {
    let world = World::new();
    let shop = world.project("shop");
    world.write_terminal_profile(&["list", "open"]);
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let tab = world.terminal.tab_of("captain-shop");
    // The user reads where the tab is.
    let _ = world
        .user(&["focus", "captain-shop"])
        .refused()
        .error_says(&tab.id);
    // The program knows the tab that it opened also where no list shows it.
    world.write_terminal_profile(&["open", "focus"]);
    let _ = captain.run(&["focus", "captain-shop"]).ok().says(&tab.id);
    let _ = world.user(&["focus", "captain-shop"]).ok();
    let front = world.terminal.front().unwrap();
    assert_eq!(front.id, tab.id);
}

// VERIFIES places:focus-command-moves-only-for-the-user
#[test]
fn a_failed_focus_says_what_it_possibly_did() {
    let world = World::new();
    world.script_the_actions();
    world.configure(ROOST);
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let focus = || world.user(&["focus", "one"]).refused();
    for action in ["lark-focus", "roost-focus"] {
        world.before_the_action(action, "echo no way >&2\nexit 3\n");
        let shown = focus().error_says("no way");
        let _ = shown
            .error_says("The tab is possibly in front.")
            .never_says("Nothing came");
        world.mend_the_action(action);
    }
    // This action never ran.
    let file = "~/.config/agents-army/terminals/lark.toml";
    let actions = "[actions]\nlist = [\"lark\", \"list\"]\nfocus = [\"no-such-program\"]\n";
    world.write(file, actions);
    let _ = focus().error_says("Nothing came to the front.");
}
