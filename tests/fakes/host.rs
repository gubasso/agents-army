//! The user, the supervisor of the service, and the restart of the host.

use std::fs;
use std::os::unix::net::UnixListener;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use crate::support::{CommandRun, World, never_within, wait_for};

const UNIT: &str = "~/.config/systemd/user/agents-army.service";

fn systemctl(world: &World, words: &str) -> (i32, String) {
    let argv: Vec<&str> = ["systemctl", "--user"]
        .into_iter()
        .chain(words.split_whitespace())
        .collect();
    let terminal = world.in_terminal(&argv);
    (terminal.wait_for_the_end(), terminal.screen())
}

#[test]
fn a_test_sees_no_process_of_the_host() {
    let world = World::before_setup();
    world.install_shell_program("agents-army", "echo $PPID; echo \"$1\" >&2; exit 2\n");
    let output = world.user(&["--what"]).ends_with(2).error_says("--what");
    // The caller is the test itself, the first program of its namespace.
    assert_eq!(output.stdout.trim(), std::process::id().to_string());
    assert!(
        std::process::id() < 10,
        "run the tests with `cargo nextest run`"
    );
}

#[test]
fn a_login_shell_gets_only_the_programs_of_the_test() {
    let world = World::before_setup();
    let shell = world.env()["SHELL"].clone();
    // The files of the host can print text before the command, so each value
    // has a mark and a line of its own.
    let print = r#"printf '\n%s\n' "the path: $PATH" "the editor: $EDITOR""#;
    let terminal = world.in_terminal(&[&shell, "-lc", print]);
    assert_eq!(terminal.wait_for_the_end(), 0, "{}", terminal.screen());
    let lines = terminal.lines();
    let value = |mark: &str| lines.iter().find_map(|line| line.strip_prefix(mark));
    let path = world.env()["PATH"].as_str();
    assert_eq!(value("the path: "), Some(path), "{}", terminal.screen());
    assert_eq!(value("the editor: "), Some("quill"));
}

#[test]
fn the_supervisor_starts_a_killed_service_again() {
    let world = World::without_service();
    world.install_command("serve");
    let unit = format!("[Service]\nExecStart={}/serve run\n", world.env()["PATH"]);
    world.write(UNIT, &unit);

    assert_eq!(systemctl(&world, "is-active agents-army.service").0, 3);
    assert_eq!(systemctl(&world, "start agents-army.service").0, 0);
    let first = world.running_command("serve");
    assert_eq!(first.argv()[1..], ["run"]);
    world.service.crash();
    let second = wait_for("second start", || {
        world
            .command_starts("serve")
            .into_iter()
            .nth(1)
            .filter(CommandRun::runs)
    });
    assert_ne!(first.pid(), second.pid());

    let (_, shown) = systemctl(&world, "show -p ActiveState,MainPID agents-army");
    assert!(shown.contains("ActiveState=active"), "{shown}");
    assert_eq!(systemctl(&world, "disable --now agents-army").0, 0);
    assert!(!second.runs());
    assert!(!world.service.is_active() && !world.service.is_enabled());
}

#[test]
fn the_end_of_the_service_ends_what_it_started() {
    let world = World::without_service();
    for name in ["serve", "left", "scoped", "child", "apart"] {
        world.install_command(name);
    }
    // Each one loses its parent, as a terminal in the background does.
    world.install_shell_program(
        "start-all",
        "(left &)\n(systemd-run --user --scope -- scoped &)\n\
         systemd-run --user --scope -- sh -c 'child &'\n\
         systemd-run --user --unit=apart apart\nexec serve\n",
    );
    let unit = format!("[Service]\nExecStart={}/start-all\n", world.env()["PATH"]);
    world.write(UNIT, &unit);
    let newest = |name: &str, count: usize| {
        wait_for(name, || {
            let starts = world.command_starts(name);
            starts.into_iter().nth(count).filter(CommandRun::runs)
        })
    };
    assert_eq!(systemctl(&world, "start agents-army").0, 0);
    let _ = (newest("serve", 0), newest("child", 0));
    let (left, scoped, apart) = (newest("left", 0), newest("scoped", 0), newest("apart", 0));
    world.service.crash();
    assert!(!left.runs(), "it outlived a crash");
    assert!(scoped.runs() && apart.runs());
    // A scope also keeps what its first program left.
    assert!(world.command_starts("child")[0].runs());

    let _ = newest("serve", 1);
    let (left, second) = (newest("left", 1), newest("scoped", 1));
    // The name of a unit that still runs is taken.
    assert_eq!(world.command_starts("apart").len(), 1);
    assert_eq!(systemctl(&world, "stop agents-army").0, 0);
    assert!(!left.runs(), "it outlived a stop");
    assert!(scoped.runs() && second.runs() && apart.runs());
}

#[test]
fn a_crash_ends_with_the_last_copy_of_the_socket() {
    let world = World::without_service();
    world.install_command("serve");
    let unit = format!("[Service]\nExecStart={}/serve run\n", world.env()["PATH"]);
    world.write(UNIT, &unit);
    assert_eq!(systemctl(&world, "start agents-army.service").0, 0);
    let first = world.running_command("serve");
    // The copy that a child of the service holds until its own program runs.
    fs::create_dir_all(world.runtime_dir()).unwrap();
    let copy = UnixListener::bind(world.runtime_dir().join("user.sock")).unwrap();

    thread::scope(|scope| {
        let crash = scope.spawn(|| world.service.crash());
        wait_for("end of the first process", || (!first.runs()).then_some(()));
        never_within(Duration::from_millis(300), "end of the crash", || {
            crash.is_finished().then_some(())
        });
        assert_eq!(world.command_starts("serve").len(), 1);
        drop(copy);
        crash.join().unwrap();
    });
    wait_for("second start", || {
        world.command_starts("serve").into_iter().nth(1)
    });
}

#[test]
fn each_run_of_systemctl_leaves_its_words() {
    let world = World::without_service();
    assert!(world.systemctl_calls().is_empty());
    assert_eq!(systemctl(&world, "daemon-reload").0, 0);
    assert_eq!(systemctl(&world, "enable agents-army.service").0, 0);
    assert_ne!(systemctl(&world, "sing").0, 0);
    assert_eq!(
        world.systemctl_calls(),
        [
            &["--user", "daemon-reload"][..],
            &["--user", "enable", "agents-army.service"],
            &["--user", "sing"],
        ]
    );
}

#[test]
fn systemctl_knows_no_service_before_the_setup() {
    let world = World::before_setup();
    let (code, text) = systemctl(&world, "start agents-army.service");
    assert_eq!(code, 5);
    assert!(text.contains("not found"), "{text}");
}

#[test]
fn a_restart_of_the_host_ends_everything_and_changes_the_start() {
    let mut world = World::before_setup();
    let boot_id = |world: &World| {
        let terminal = world.in_terminal(&["cat", "/proc/sys/kernel/random/boot_id"]);
        terminal.shows("-");
        terminal.lines()[0].clone()
    };
    // Whether a file of the user is older than the last start of the host.
    let is_older = |world: &World, file: &str| {
        let terminal = world.in_terminal(&["cat", "/proc/stat"]);
        assert_eq!(terminal.wait_for_the_end(), 0);
        let text = terminal.raw();
        let start = text.lines().find_map(|line| line.strip_prefix("btime "));
        let start = start.unwrap().trim().parse().unwrap();
        let changed = fs::metadata(world.path(file)).unwrap().modified().unwrap();
        changed < UNIX_EPOCH + Duration::from_secs(start)
    };
    let before = boot_id(&world);
    let tab = world.in_lark(&world.path("~/"), &["claude"]);
    let agent = world.agent_on(tab.main());
    fs::create_dir_all(world.runtime_dir()).unwrap();
    world.write("~/.local/state/agents-army/kept", "yes");
    assert!(!is_older(&world, "~/.local/state/agents-army/kept"));

    world.restart_the_host();
    world.write("~/late", "yes");
    assert!(is_older(&world, "~/.local/state/agents-army/kept"));
    assert!(!is_older(&world, "~/late"));
    assert!(!agent.runs() && world.agents().is_empty());
    assert!(world.terminal.sessions().is_empty());
    assert!(!world.runtime_dir().exists());
    assert_eq!(world.read("~/.local/state/agents-army/kept"), "yes");
    let second = boot_id(&world);
    assert_ne!(before, second);

    world.restart_the_host();
    assert_ne!(second, boot_id(&world));
    assert!(is_older(&world, "~/late"));
    let tab = world.in_lark(&world.path("~/"), &["claude"]);
    assert!(world.agent_on(tab.main()).runs());
}

#[test]
fn each_shell_completes_a_word() {
    let world = World::before_setup();
    let shells: [(&[&str], &str); 3] = [
        (&["bash", "--norc"], "complete -W 'worker-login' focus"),
        (
            &["zsh", "-f"],
            "autoload -U compinit; compinit -D; _focus() { compadd worker-login }; compdef _focus focus",
        ),
        (
            &["fish", "--no-config"],
            "complete -c focus -f -a worker-login",
        ),
    ];
    for (argv, completion) in shells {
        world.install_host_tool(argv[0]);
        let terminal = world.in_terminal(argv);
        terminal.keys(&format!("{completion}; echo rea''dy\r"));
        terminal.shows("ready");
        terminal.keys("focus worker-l\t");
        terminal.shows("focus worker-login");
    }
}

#[test]
fn the_service_and_a_tab_get_the_variables_of_the_desktop() {
    let world = World::without_service();
    world.install_command("serve");
    let unit = format!("[Service]\nExecStart={}/serve run\n", world.env()["PATH"]);
    world.write(UNIT, &unit);
    assert_eq!(systemctl(&world, "start agents-army.service").0, 0);
    let service = world.running_command("serve");
    world.install_command("look");
    let _tab = world.in_lark(&world.path("~/"), &["look"]);
    let tab = world.running_command("look");
    for name in [
        "SSH_AUTH_SOCK",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        let value = Some(world.env()[name].as_str());
        assert_eq!(service.env(name), value, "{name}");
        assert_eq!(tab.env(name), value, "{name}");
    }
}

#[test]
fn a_snapshot_tells_each_change_of_the_home_folder() {
    let world = World::before_setup();
    let home = std::path::PathBuf::from(&world.env()["HOME"]);
    assert_eq!(world.path("~"), home);
    assert_eq!(world.path("~/a/b"), home.join("a/b"));
    assert_eq!(world.path("/tmp/~"), std::path::Path::new("/tmp/~"));

    let before = world.snapshot("~");
    assert!(!before.is_empty());
    assert_eq!(world.snapshot("~"), before);
    assert_eq!(world.snapshot_if_any("~/new"), None);
    std::fs::create_dir(world.path("~/new")).unwrap();
    assert_eq!(
        world.snapshot_if_any("~/new").map(|files| files.len()),
        Some(0)
    );
    let with_a_folder = world.snapshot("~");
    assert_ne!(with_a_folder, before);
    world.write("~/new/file", "text");
    assert_ne!(world.snapshot("~"), with_a_folder);
}

#[test]
#[should_panic(expected = "home/new")]
fn a_snapshot_of_no_folder_fails_with_its_path() {
    let _ = World::before_setup().snapshot("~/new");
}
