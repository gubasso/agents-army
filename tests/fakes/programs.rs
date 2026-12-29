//! The commands of a script, the editor, and the sandbox.

use crate::support::{World, family, is_running, wait_for};

#[test]
fn a_command_waits_for_the_test() {
    let world = World::before_setup();
    world.install_command("push");
    let terminal = world.in_terminal(&["push", "origin", "*.md"]);
    let push = world.running_command("push");
    assert_eq!(push.argv()[1..], ["origin", "*.md"]);

    push.print("half done\n");
    terminal.shows("half done");
    assert_eq!(terminal.end(), None);
    push.end(4);
    assert_eq!(terminal.wait_for_the_end(), 4);

    world.install_command_that_ends("gh", 0);
    assert_eq!(world.in_terminal(&["gh", "auth"]).wait_for_the_end(), 0);
    assert_eq!(world.command_starts("gh").len(), 1);
}

#[test]
fn an_order_comes_after_the_welcome() {
    let world = World::before_setup();
    world.install_command("push");
    for round in 0..20 {
        let terminal = world.in_terminal(&["push"]);
        // The test looks without a pause, so the order comes at once.
        let push = loop {
            if let Some(push) = world.command_starts("push").into_iter().nth(round) {
                break push;
            }
            assert_eq!(terminal.end(), None, "{}", terminal.screen());
        };
        push.print("half done\n");
        push.end(0);
    }
}

#[test]
fn a_command_reads_its_stdin_to_the_last_byte() {
    let world = World::before_setup();
    world.install_command("store");
    world.install_shell_program("give", "printf abc | store\n");
    let _terminal = world.in_terminal(&["give"]);
    assert_eq!(world.running_command("store").read_stdin(), "abc");
}

#[test]
fn a_hidden_answer_never_shows() {
    let world = World::before_setup();
    world.install_sudo();
    world.install_command("restart-shop");
    let terminal = world.in_terminal(&["sudo", "restart-shop", "--now"]);
    terminal.shows("password for me:");
    terminal.keys("hunter2\n");
    let command = world.running_command("restart-shop");
    assert_eq!(command.argv()[1..], ["--now"]);

    let answer = command.ask("Name: ", false);
    terminal.shows("Name:");
    terminal.keys("x\n");
    assert_eq!(answer.wait(), "x");
    terminal.shows("Name: x");
    assert!(!terminal.raw().contains("hunter2"));
}

#[test]
fn an_editor_stays_open_until_the_user_closes_it() {
    let world = World::before_setup();
    world.write("~/d12.md", "# d12: Which one?\n");
    let terminal = world.in_terminal(&["quill", "d12.md"]);
    terminal.shows("# d12: Which one?");
    let editor = world.editor();
    assert_eq!(editor.file(), world.path("~/d12.md"));

    editor.save("another text");
    assert_eq!(world.read("~/d12.md"), "another text");
    editor.draw("src/cart.rs");
    terminal.shows("src/cart.rs");
    editor.close();
    assert_eq!(terminal.wait_for_the_end(), 0);
}

#[test]
fn an_editor_with_a_file_is_not_the_empty_one() {
    let world = World::before_setup();
    world.write("~/d12.md", "# d12: Which one?\n");
    let with_a_file = world.in_terminal(&["quill", "d12.md"]);
    with_a_file.shows("# d12: Which one?");
    let empty = world.in_terminal(&["quill"]);
    world.empty_editor().draw("no file");
    empty.shows("no file");

    // The empty editor is the newest one, and it is still open.
    assert_eq!(world.editor().file(), world.path("~/d12.md"));
    world.empty_editor().close();
    assert_eq!(empty.wait_for_the_end(), 0);
    world.editor().close();
    assert_eq!(with_a_file.wait_for_the_end(), 0);
}

#[test]
fn a_cage_closes_all_but_the_folders_that_it_opens() {
    let world = World::before_setup();
    world.install_cage(&["--no-network"]);
    world.write("~/.ssh/id_ed25519", "a key");
    world.write("~/.local/state/agents-army/items/d1", "an item");
    world.write("~/.local/state/agents-army/scratch/worker/a", "own");
    let configuration: toml::Table = world
        .read("~/.config/agents-army/config.toml")
        .parse()
        .unwrap();
    let agents = configuration["agents"]["list"].as_array().unwrap();
    assert_eq!(agents[0]["id"].as_str(), Some("claude"));
    assert_eq!(agents[1]["id"].as_str(), Some("caged"));
    let scratch = world.state_dir().join("scratch/worker");
    let words: Vec<String> = agents[1]["command"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap())
        .map(|word| {
            word.replace("{scratch}", &scratch.display().to_string())
                .replace("{socket_dir}", &world.runtime_dir().display().to_string())
        })
        .collect();
    let argv: Vec<&str> = words.iter().map(String::as_str).collect();

    // It refuses a folder that does not exist.
    let refused = world.in_terminal(&argv);
    assert_ne!(refused.wait_for_the_end(), 0);
    refused.shows("run/agents-army");

    std::fs::create_dir_all(world.runtime_dir()).unwrap();
    let terminal = world.in_terminal(&argv);
    let agent = world.agent_on(&terminal);
    let _ = agent.run_program(&["cat", ".ssh/id_ed25519"]).refused();
    let _ = agent
        .run_program(&["cat", ".local/state/agents-army/items/d1"])
        .refused();
    let own = agent.run_program(&["cat", ".local/state/agents-army/scratch/worker/a"]);
    assert_eq!(own.ok().stdout, "own");
    let _ = agent
        .run_program(&["touch", ".local/state/agents-army/scratch/worker/b"])
        .ok();
    assert!(scratch.join("b").exists());
    // Only the loopback device exists there.
    let network = agent.run_program(&["cat", "/proc/net/dev"]).ok();
    assert_eq!(network.stdout.lines().count(), 3, "{network}");
    wait_for("two starts of the cage", || {
        (world.cage_starts().len() == 2).then_some(())
    });
}

/// The close can come while the program loads.
#[test]
fn a_program_ends_with_its_terminal_also_during_its_start() {
    let world = World::new();
    for argv in [&["quill"][..], &["bash", "--login"]] {
        for _ in 0..20 {
            let terminal = world.in_terminal(argv);
            terminal.close();
            terminal.wait_for_the_end();
            assert!(!is_running(terminal.pid));
        }
    }
}

/// After a close, the next terminal can get the same place.
#[test]
fn a_late_program_never_takes_the_next_terminal() {
    let world = World::before_setup();
    for _ in 0..20 {
        let closed = world.in_terminal(&["quill"]);
        closed.close();
        let next = world.in_terminal(&["bash", "-c", "read -r word; echo got-$word"]);
        next.keys("swan\n");
        next.shows("got-swan");
        assert_eq!(next.wait_for_the_end(), 0);
        closed.wait_for_the_end();
    }
}

#[test]
fn a_program_runs_when_its_terminal_is_there() {
    let world = World::before_setup();
    for word in ["7001", "7002", "7003"] {
        let terminal = world.in_terminal(&["sleep", word]);
        let own = family(terminal.pid);
        assert_eq!(own.len(), 1, "{own:?}");
        assert_eq!(own[0].argv, ["sleep", word]);
    }
    // The wait ends too for a program that ends at once, or that is not there.
    assert_eq!(world.in_terminal(&["true"]).wait_for_the_end(), 0);
    let missing = world.in_terminal(&["no-such-program"]);
    assert_ne!(missing.wait_for_the_end(), 0);
}
