//! The command `service run` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::Write as _;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::fs::Mode;
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketType};
use support::{UserCommand, World, wait_for, wait_up_to};

/// Each file and folder that another user of the host can open.
fn open_to_others(top: &Path) -> Vec<PathBuf> {
    let mut open = Vec::new();
    let mut left = vec![top.to_owned()];
    while let Some(path) = left.pop() {
        let data = fs::symlink_metadata(&path).unwrap();
        if data.is_dir() {
            left.extend(fs::read_dir(&path).unwrap().map(|one| one.unwrap().path()));
        }
        if data.mode() & 0o077 != 0 {
            open.push(path);
        }
    }
    open
}

// VERIFIES service:state-is-private
#[test]
fn no_other_user_reads_the_state_or_the_socket() {
    // The host lets others read a new file, so the program has to close it.
    rustix::process::umask(Mode::from_raw_mode(0o022));
    let world = World::without_service();
    // An older folder that is open gets closed too.
    for folder in [world.state_dir(), world.runtime_dir()] {
        fs::create_dir_all(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    }
    world.start_service();
    let _ = world.user(&["config", "list"]).ok();
    assert!(world.state_dir().join("log/service.log").is_file());
    assert!(world.runtime_dir().join("user.sock").exists());
    for folder in [world.state_dir(), world.runtime_dir()] {
        assert_eq!(open_to_others(&folder), Vec::<PathBuf>::new());
    }
}

// VERIFIES service:state-is-private
#[test]
fn the_user_can_keep_the_state_at_another_place() {
    let world = World::without_service();
    let place = world.path("~/disk/state");
    fs::create_dir_all(&place).unwrap();
    fs::set_permissions(&place, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(world.state_dir().parent().unwrap()).unwrap();
    symlink(&place, world.state_dir()).unwrap();
    world.start_service();
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    assert_eq!(world.session_names(), ["one"]);
    assert!(world.state_dir().is_symlink());
    assert!(place.join("log/service.log").is_file());
    assert_eq!(open_to_others(&place), Vec::<PathBuf>::new());
}

// VERIFIES program:files-follow-the-xdg-folders
#[test]
fn the_files_stand_where_the_variables_say() {
    let world = World::without_service();
    let other = world.path("~/other");
    world.write("~/other/conf/agents-army/config.toml", "[run]\njobs = 7\n");
    world.configure("[run]\njobs = 3\n");
    let there = |words: &[&str]| -> UserCommand {
        let folders = [
            ("XDG_CONFIG_HOME", "conf"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_RUNTIME_DIR", "run"),
        ];
        folders
            .iter()
            .fold(world.command(words), |command, (name, folder)| {
                command.env(name, &other.join(folder).display().to_string())
            })
    };
    let service = there(&["service", "run"]).start();
    let socket = other.join("run/agents-army/user.sock");
    wait_for("socket", || UnixStream::connect(&socket).ok());
    let home = other.join("data/agents-army/home");
    let _ = there(&["config", "list"])
        .run()
        .ok()
        .says("run.jobs=7")
        .says(&format!("general.home=\"{}\"", home.display()));
    assert!(other.join("state/agents-army/log/service.log").is_file());
    assert!(!world.state_dir().exists());
    assert!(!world.runtime_dir().exists());
    service.kill();
}

// VERIFIES program:files-follow-the-xdg-folders
#[test]
fn without_the_variables_the_files_stand_at_the_places_of_the_standard() {
    let world = World::without_service();
    world.configure("[run]\njobs = 7\n");
    let plain = |words: &[&str]| -> UserCommand {
        ["XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_DATA_HOME"]
            .iter()
            .fold(world.command(words), |command, name| {
                command.without_env(name)
            })
    };
    let service = plain(&["service", "run"]).start();
    let socket = world.runtime_dir().join("user.sock");
    wait_for("socket", || UnixStream::connect(&socket).ok());
    let _ = plain(&["config", "list"]).run().ok().says("run.jobs=7");
    assert!(world.state_dir().join("log/service.log").is_file());
    service.kill();
}

#[test]
fn a_second_service_ends_and_the_first_one_goes_on() {
    let world = World::new();
    let second = world.user(&["service", "run"]).ends_with(1);
    let _ = second.error_says("another service");
    let _ = world.user(&["config", "list"]).ok();
}

/// A child of a killed service holds the lock and the sockets until its own program
/// starts.
#[test]
fn a_service_starts_while_a_child_of_the_killed_one_ends() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    world.service.stop();
    let lock = fs::File::open(world.state_dir().join("lock")).unwrap();
    lock.lock().unwrap();
    let sockets = ["sessions/one/sock", "user.sock"].map(|socket| {
        let socket = world.runtime_dir().join(socket);
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        listener
    });
    // Each try to lock makes this folder, so the second time tells a second try.
    let journal = world.state_dir().join("journal");
    fs::remove_dir_all(&journal).unwrap();
    let service = world.command(&["service", "run"]).start();
    wait_for("try to lock", || journal.is_dir().then_some(()));
    fs::remove_dir_all(&journal).unwrap();
    wait_for("another try to lock", || journal.is_dir().then_some(()));
    lock.unlock().unwrap();
    for socket in sockets {
        // A try to listen first looks for a listener.
        wait_for("try to listen", || socket.accept().ok());
    }
    let socket = world.runtime_dir().join("user.sock");
    wait_for("socket", || UnixStream::connect(&socket).ok());
    let _ = world.user(&["config", "list"]).ok();
    let _ = one.run(&["whoami"]).ok();
    service.kill();
}

/// Somebody who listens at a socket and takes no caller. The queue is full.
fn deaf_listener(socket: &Path) -> (OwnedFd, UnixStream) {
    let _ = fs::remove_file(socket);
    let listener = net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    net::bind(&listener, &SocketAddrUnix::new(socket).unwrap()).unwrap();
    net::listen(&listener, 0).unwrap();
    let first = UnixStream::connect(socket).unwrap();
    (listener, first)
}

// VERIFIES service:failure-loses-nothing
#[test]
fn a_service_starts_in_time_although_somebody_holds_the_sockets_of_sessions() {
    let world = World::new();
    let shop = world.project("shop");
    let names = ["one", "two", "three", "four", "five", "six"];
    for name in names {
        let _ = world.open(name, "worker", &shop.dir);
    }
    world.service.stop();
    let _held = names.map(|name| {
        let socket = format!("sessions/{name}/sock");
        deaf_listener(&world.runtime_dir().join(socket))
    });
    let service = world.command(&["service", "run"]).start();
    let socket = world.runtime_dir().join("user.sock");
    let in_time = Duration::from_secs(5);
    wait_up_to(in_time, "socket", || UnixStream::connect(&socket).ok());
    let _ = world.user(&["config", "list"]).ok();
    service.kill();
}

#[test]
fn nobody_waits_for_a_listener_that_takes_no_caller() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    world.service.stop();
    let _held = deaf_listener(&world.runtime_dir().join("user.sock"));
    // An agent whose socket is gone asks on the one of the user.
    let _ = one
        .run(&["whoami"])
        .ends_with(1)
        .error_says("it takes no caller");
    let second = world.user(&["service", "run"]).ends_with(1);
    let _ = second.error_says("Stop the other service first.");
}

#[test]
fn a_service_starts_after_a_crash_and_stops_on_a_signal() {
    let world = World::without_service();
    let socket = world.runtime_dir().join("user.sock");
    fs::create_dir_all(world.runtime_dir()).unwrap();
    // The socket stays after its listener is gone.
    drop(UnixListener::bind(&socket).unwrap());
    world.start_service();
    let _ = world.user(&["config", "list"]).ok();
    world.service.stop();
    assert!(!socket.exists());
}

#[test]
fn a_caller_that_sends_no_request_stops_no_other_one() {
    let world = World::new();
    let socket = world.runtime_dir().join("user.sock");
    let mut silent = UnixStream::connect(&socket).unwrap();
    silent.write_all(b"{").unwrap();
    let mut wrong = UnixStream::connect(&socket).unwrap();
    wrong.write_all(b"what?\n").unwrap();
    let _ = world.user(&["config", "list"]).ok();
}

// VERIFIES program:error-names-the-next-step
#[test]
fn each_cause_that_stops_the_start_has_a_next_step() {
    let world = World::without_service();
    let start = |cause: &str| {
        let end = world.user(&["service", "run"]).ends_with(1);
        let _ = end.error_says(cause).error_says("next: ");
    };
    fs::create_dir_all(world.runtime_dir()).unwrap();
    let socket = world.runtime_dir().join("user.sock");
    let other = UnixListener::bind(&socket).unwrap();
    start("user.sock");
    drop(other);
    fs::remove_file(&socket).unwrap();
    fs::create_dir(&socket).unwrap();
    start("user.sock");

    let journal = world.state_dir().join("journal/changes.json");
    fs::write(&journal, "[{").unwrap();
    start("changes.json");
    fs::remove_file(&journal).unwrap();
    let log = world.state_dir().join("log/service.log");
    fs::remove_file(&log).unwrap();
    fs::create_dir(&log).unwrap();
    start("service.log");
    fs::remove_dir_all(world.state_dir()).unwrap();
    fs::write(world.state_dir(), "a file").unwrap();
    start("agents-army");
}
