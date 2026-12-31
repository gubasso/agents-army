//! The command `service run` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::{BufRead as _, BufReader, ErrorKind, Read as _, Write as _};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rustix::fs::Mode;
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketType};
use rustix::process::Signal;
use support::{UserCommand, World, ignored_signals, never_within, signal, wait_for, wait_up_to};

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
    assert_eq!(world.soldier_names(), ["one"]);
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
    let sockets = ["soldiers/one/sock", "user.sock"].map(|socket| {
        let socket = world.runtime_dir().join(socket);
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        listener
    });
    // Each try to lock first closes the state to others, so the second time tells a
    // second try.
    let state = world.state_dir();
    let open_it = || fs::set_permissions(&state, fs::Permissions::from_mode(0o750)).unwrap();
    let is_closed = || (state.metadata().unwrap().mode() & 0o777 == 0o700).then_some(());
    open_it();
    let service = world.command(&["service", "run"]).start();
    wait_for("try to lock", is_closed);
    open_it();
    wait_for("another try to lock", is_closed);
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
fn a_service_starts_in_time_although_somebody_holds_the_sockets_of_soldiers() {
    let world = World::new();
    let shop = world.project("shop");
    let names = ["one", "two", "three", "four", "five", "six"];
    for name in names {
        let _ = world.open(name, "worker", &shop.dir);
    }
    world.service.stop();
    let _held = names.map(|name| {
        let socket = format!("soldiers/{name}/sock");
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

    fs::remove_dir_all(world.state_dir()).unwrap();
    fs::write(world.state_dir(), "a file").unwrap();
    start("agents-army");
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn a_limit_of_time_ends_only_a_connection() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    // No socket takes this text at once.
    let text = format!("{}the end", "x".repeat(900 * 1024));
    let words = ["message", "one", "-"];
    let _ = world.command(&words).stdin(&text).run().ok().says("m2");
    let socket = world.runtime_dir().join("user.sock");
    let start = Instant::now();
    let connect = |request: &[u8]| {
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream.write_all(request).unwrap();
        let limit = Some(Duration::from_secs(45));
        stream.set_read_timeout(limit).unwrap();
        stream
    };
    let mut half = connect(b"{");
    let mut silent = connect(b"{\"show_message\": {\"id\": \"m2\"}}\n\"go\"\n");
    // The reader of this command takes nothing for a time above the limit.
    let command = "agents-army message show m2 | { sleep 32; cat; } > ~/slow; \
                   echo ${PIPESTATUS[0]} > ~/code";
    let slow = agent.start_program(&["bash", "-c", command]);
    assert!(!slow.ended());

    let mut rest = Vec::new();
    let end = half.read_to_end(&mut rest);
    let is_closed = |kind| kind == ErrorKind::ConnectionReset;
    assert!(end.map_or_else(|error| is_closed(error.kind()), |_| true));
    assert_eq!(rest, [] as [u8; 0]);
    let time = start.elapsed();
    assert!((29..40).contains(&time.as_secs()), "{time:?}");
    std::thread::sleep(Duration::from_secs(35).saturating_sub(start.elapsed()));
    // The caller took nothing, so the service closed the connection.
    let _ = silent.read_to_end(&mut rest);
    let end = rest.iter().position(|byte| *byte == b'\n').unwrap();
    let answer = &rest[end + 1..];
    assert!(
        !answer.is_empty() && !answer.ends_with(b"\n"),
        "{}",
        String::from_utf8_lossy(&rest)
    );
    let _ = slow.wait().ok();
    assert_eq!(world.read("~/code").trim(), "0");
    assert!(world.read("~/slow").trim_end().ends_with("the end"));
    let _ = world.user(&["list"]).ok();
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn a_soldier_with_too_many_connections_stops_only_itself() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "worker", &shop.dir);
    let two = world.open("two", "worker", &shop.dir);
    let socket = one.env("AGENTS_ARMY_SOCKET").unwrap();
    let held: Vec<UnixStream> = (0..32)
        .map(|_| UnixStream::connect(socket).unwrap())
        .collect();
    let refusal = one.run(&["whoami"]).refused();
    let _ = refusal.error_says("32 open connections");
    let _ = one.run_with_stdin(&["event", "tool"], "{}").ok();
    let _ = two.run(&["whoami"]).ok();
    assert_eq!(world.pending(), [] as [serde_json::Value; 0]);
    drop(held);
    wait_for("place for a connection", || {
        (one.run(&["whoami"]).code == 0).then_some(())
    });
    // The error of the event reaches the service without a request.
    // This finds an error that never arrives, or only after 40 seconds.
    let limit = Duration::from_secs(40);
    let title = wait_up_to(limit, "item of the event", || {
        world
            .pending()
            .first()
            .map(|item| item["title"].to_string())
    });
    assert!(title.contains("agents-army event tool"), "{title}");
    assert!(title.contains("32 open connections"), "{title}");
    never_within(Duration::from_millis(200), "second item", || {
        (world.pending().len() != 1).then_some(())
    });
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn a_large_request_changes_nothing() {
    let world = World::new();
    let shop = world.project("shop");
    let agent = world.open("one", "worker", &shop.dir);
    let ask = |count: usize| {
        let options: Vec<String> = (0..count).map(|one| format!("--option={one}")).collect();
        let options: Vec<&str> = options.iter().map(String::as_str).collect();
        agent.run(&[&["ask", "Which?", "--context=Any."][..], &options].concat())
    };
    let _ = ask(253).never_says("arguments");
    let before = world.pending();
    let _ = ask(254).ends_with(2).error_says("257 arguments");
    assert_eq!(world.pending(), before);

    let large = "x".repeat(16 * 1024 * 1024);
    let output = agent.run_with_stdin(&["event", "tool"], &large).ok();
    let _ = output.error_says("16 MiB").error_says("bytes");
    assert_eq!(world.soldier("one")["state"], "idle");
    // A caller that sends it on its own way gets the same answer.
    let mut stream = UnixStream::connect(world.runtime_dir().join("user.sock")).unwrap();
    let _ = stream.write_all(format!("{large}xx\n").as_bytes());
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    assert!(answer.contains("16 MiB"), "{answer}");
}

// VERIFIES scripts:script-environment-is-stated
#[test]
fn no_ignored_signal_reaches_a_program_of_the_service() {
    let world = World::without_service();
    world.service_ignores_signals();
    world.start_service();
    let look = "cat /proc/self/status > ~/\"seen-$1\"; exec claude \"$@\"";
    world.install_shell_program("tool", look);
    world.enable_agent("claude", &["tool"], "claude");
    let shop = world.project("shop");
    let _ = world.open("one", "worker", &shop.dir);
    let _ = world.user(&["message", "one", "Go on."]).ok();
    let status = wait_for("program that gives the message", || {
        let text = fs::read_to_string(world.path("~/seen-queue")).ok()?;
        text.contains("SigIgn").then_some(text)
    });
    assert_eq!(ignored_signals(&status), 0, "{status}");
    // The service itself ends only by the signals that stop it.
    let service = world.service.pid().unwrap();
    support::signal(service, rustix::process::Signal::HUP);
    let _ = world.user(&["list"]).ok();
    assert_eq!(world.service.pid(), Some(service));
}

// VERIFIES service:damaged-file-stops-only-itself
#[test]
fn no_damaged_file_stops_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let wren = world.open("wren", "worker", &shop.dir);
    let first = robin.ask("Which way?");
    let second = robin.ask("Which color?");
    world.service.stop();

    let state = world.state_dir();
    let soldiers = fs::read_dir(state.join("soldiers")).unwrap();
    let mut records = soldiers.map(|one| one.unwrap().path().join("soldier.json"));
    let is_of_wren = |file: &PathBuf| fs::read_to_string(file).unwrap().contains("\"wren\"");
    let of_wren = records.find(is_of_wren).unwrap();
    let question = state.join("questions/1.json");
    let texts = [
        state.join("journal/changes.json"),
        state.join("item-versions/last-number"),
    ];
    let of_an_id =
        ["questions", "messages", "waits"].map(|one| state.join(one).join("last-number"));
    let _ = fs::create_dir(state.join("waits"));
    for file in &of_an_id {
        fs::write(file, "[{").unwrap();
    }
    for file in texts.iter().chain([&question]) {
        fs::write(file, "[{").unwrap();
    }
    // Nobody can read a folder as a file.
    let folders = [
        of_wren,
        state.join("log/service.log"),
        state.join("agents.json"),
        state.join("conversations.json"),
    ];
    for file in &folders {
        let _ = fs::remove_file(file);
        fs::create_dir(file).unwrap();
    }

    world.start_service();
    let has = |name: &str| world.soldier_names().iter().any(|one| one == name);
    assert!(has("robin") && !has("wren"));
    let shown = world.user(&["doctor", "service"]).ends_with(1);
    for file in texts.iter().chain([&question]).chain(&folders) {
        let _ = shown.clone().says(&file.display().to_string());
    }
    let _ = world.user(&["answer", &first, "1"]).ends_with(1);
    // Each last number is lost, and the damaged question can name a higher one.
    let _ = world.user(&["answer", &second, "1"]).ends_with(1);
    assert_eq!(fs::read_to_string(&question).unwrap(), "[{");
    fs::rename(&question, world.path("~/question.json")).unwrap();
    let _ = world.user(&["answer", &second, "1"]).ok();
    let _ = world.open("lark", "worker", &shop.dir);
    let third = robin.ask("Which size?");
    assert!(first != third && second != third, "{third}");
    world.service.stop();
    world.start_service();
    assert!(has("robin") && has("lark") && !has("wren"));
    for file in &texts {
        assert_eq!(fs::read_to_string(file).unwrap(), "[{");
    }
    for file in &of_an_id {
        // The look for each letter runs beside the start.
        let aside = file.with_extension("damaged-1");
        let text = support::wait_for("a free name", || fs::read_to_string(&aside).ok());
        assert_eq!(text, "[{");
    }
    assert!(folders.iter().all(|file| file.is_dir()));
    drop(wren);
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn an_agent_starts_no_service() {
    const RUN: [&str; 3] = ["agents-army", "service", "run"];
    let refused = |output: support::Output| {
        let _ = output.refused().error_says("only the user can do this");
    };
    // An agent of the user, before the first start of the service.
    let world = World::before_setup();
    let shop = world.project("shop");
    let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
    refused(by_hand.run_program(&RUN));
    assert!(!world.state_dir().exists());
    assert!(!world.runtime_dir().exists());

    let world = World::new();
    let shop = world.project("shop");
    let soldier = world.open("one", "worker", &shop.dir);
    world.service.stop();
    fs::remove_dir_all(world.state_dir()).unwrap();
    let user = world.runtime_dir().join("user.sock");
    let _ = fs::remove_file(&user);
    refused(soldier.run_program(&RUN));
    refused(soldier.run_program(&[&["env", "-u", "AGENTS_ARMY_SOCKET"][..], &RUN].concat()));
    assert!(!user.exists() && !world.state_dir().exists());
}

// VERIFIES service:failure-loses-nothing
// VERIFIES program:wait-says-what-it-waits-for
#[test]
fn each_command_waits_for_the_service() {
    let world = World::new();
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let socket = world.runtime_dir().join("soldiers/robin/sock");
    let socket = socket.display().to_string();
    let whoami = || {
        let command = world.command(&["whoami"]);
        command.env("AGENTS_ARMY_SOCKET", &socket)
    };
    world.service.stop();
    let mut waiting = [whoami(), world.command(&["list"])].map(UserCommand::start);
    never_within(Duration::from_secs(2), "the end of a command", || {
        waiting.iter_mut().any(|one| !one.runs()).then_some(())
    });
    world.start_service();
    for one in waiting {
        let shown = one.wait().ok().says("robin");
        let _ = shown.error_says("waits up to 9 seconds");
    }
    // A service that runs without this socket is no reason to wait. The command then
    // goes the way of a call outside each soldier.
    let start = Instant::now();
    let other = world.command(&["whoami"]);
    let other = other.env("AGENTS_ARMY_SOCKET", &socket.replace("robin", "wren"));
    let _ = other
        .run()
        .ends_with(1)
        .error_says("the user is no soldier");
    assert!(start.elapsed() < Duration::from_secs(5));

    world.service.stop();
    let start = Instant::now();
    let both = [
        (whoami(), "the user has to run `agents-army doctor service`"),
        (world.command(&["list"]), "agents-army service restart"),
    ];
    let both = both.map(|(command, next)| (command.start(), next));
    for (command, next) in both {
        let output = command.wait().ends_with(1).error_says("does not run");
        assert!(output.stderr.to_lowercase().contains(next), "{output}");
        let time = start.elapsed().as_secs();
        // This limit finds two waits, with 18 seconds, and leaves some room. The tests in
        // `tests/acceptance/service.rs` hold the promise of ten seconds more closely.
        assert!((9..18).contains(&time), "{time}: {output}");
    }
    drop(robin);
}

/// The exchange of one request, up to its release. The result is the request.
fn take_a_request(stream: &mut BufReader<UnixStream>) -> String {
    let mut request = String::new();
    stream.read_line(&mut request).unwrap();
    let confirms = b"{\"Ok\":\"confirms\"}\n";
    stream.get_mut().write_all(confirms).unwrap();
    let mut release = String::new();
    stream.read_line(&mut release).unwrap();
    assert_eq!(release, "\"go\"\n");
    request
}

/// A socket that hands each request to the real one, and gives only this many bytes of each
/// answer. The result is the number of requests until now.
fn cuts_each_answer(world: &World, real: PathBuf, size: usize) -> (PathBuf, Arc<AtomicUsize>) {
    let place = world.path("~/lossy.sock");
    let _ = fs::remove_file(&place);
    let listener = UnixListener::bind(&place).unwrap();
    let count = Arc::<AtomicUsize>::default();
    let own = Arc::clone(&count);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let request = take_a_request(&mut stream);
            own.fetch_add(1, Ordering::SeqCst);
            let mut service = BufReader::new(UnixStream::connect(&real).unwrap());
            let exchange = format!("{request}\"go\"\n");
            service.get_mut().write_all(exchange.as_bytes()).unwrap();
            let mut lines = String::new();
            service.read_to_string(&mut lines).unwrap();
            let (_, answer) = lines.split_once('\n').unwrap();
            stream
                .get_mut()
                .write_all(&answer.as_bytes()[..size])
                .unwrap();
        }
    });
    (place, count)
}

// VERIFIES service:request-runs-to-its-end
#[test]
fn a_command_that_loses_its_answer_asks_nothing_again() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("robin", "worker", &shop.dir);
    let real = world.runtime_dir().join("soldiers/robin/sock");
    let run = |words: &[&str], size| {
        let (socket, count) = cuts_each_answer(&world, real.clone(), size);
        let command = world.command(words);
        let command = command.env("AGENTS_ARMY_SOCKET", &socket.display().to_string());
        let output = command
            .run()
            .ends_with(1)
            .error_says("cannot know the result")
            .error_says("While the service runs, the request runs to its end.");
        assert_eq!(output.stdout, "", "{output}");
        assert_eq!(count.load(Ordering::SeqCst), 1, "{output}");
    };
    // A part of an answer is no answer.
    for size in [0, 5] {
        run(&["whoami"], size);
    }
    let _ = world.open("wren", "worker", &shop.dir);
    run(&["message", "wren", "info: a word"], 0);
    let list = world.command(&["message", "list"]);
    let list = list.env("AGENTS_ARMY_SOCKET", &real.display().to_string());
    let sent = list.run().ok();
    assert_eq!(sent.stdout.matches("a word").count(), 1, "{sent}");
}

/// Its event was taken, and neither the event nor the report of its failure gets an answer.
// VERIFIES service:missing-service-is-named
#[test]
fn an_agent_that_is_no_soldier_leaves_no_line() {
    let world = World::new();
    let own = world.runtime_dir().join("user.sock");
    let real = world.path("~/real.sock");
    fs::rename(&own, &real).unwrap();
    let (place, count) = cuts_each_answer(&world, real, 0);
    symlink(place, &own).unwrap();
    let event = world.command(&["event", "tool"]).stdin("{}");
    let _ = event.run().ok().error_says("cannot know the result");
    assert_eq!(count.load(Ordering::SeqCst), 2);
    let log = world.read("~/.local/state/agents-army/log/service.log");
    assert!(!log.contains("failed-with-no-service"), "{log}");
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_failure_of_a_service_that_hangs_is_written_in_time() {
    let world = World::new();
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    let pid = world.service.pid().unwrap();
    signal(pid, Signal::STOP);
    let start = Instant::now();
    let output = robin.run_with_stdin(&["event", "tool"], "{}").ok();
    let time = start.elapsed();
    signal(pid, Signal::CONT);
    let _ = output.error_says("hangs");
    // This limit finds two waits, with 18 seconds, and leaves some room. The tests in
    // `tests/acceptance/service.rs` hold the promise of ten seconds more closely.
    assert!(time < Duration::from_secs(17), "{time:?}");
    // This finds a failure that never becomes an item, or only after 40 seconds.
    let title = wait_up_to(Duration::from_secs(40), "item of the event", || {
        world
            .pending()
            .first()
            .map(|item| item["title"].to_string())
    });
    assert!(title.contains("agents-army event tool"), "{title}");
}

/// The service closes each connection of an event, and takes the report of its failure.
// VERIFIES soldiers:list-shows-the-real-state
#[test]
fn an_event_that_no_service_took_makes_the_state_unknown() {
    let world = World::new();
    let shop = world.project("shop");
    let robin = world.open("robin", "worker", &shop.dir);
    robin.start_turn("Go on.");
    let own = world.runtime_dir().join("soldiers/robin/sock");
    let real = world.path("~/real.sock");
    fs::rename(&own, &real).unwrap();
    let listener = UnixListener::bind(&own).unwrap();
    let hand_over = |command: UnixStream, real: &Path| {
        let mut command = BufReader::new(command);
        let mut request = String::new();
        command.read_line(&mut request).unwrap();
        if request.is_empty() || request.starts_with("{\"event\"") {
            return;
        }
        let mut service = BufReader::new(UnixStream::connect(real).unwrap());
        service.get_mut().write_all(request.as_bytes()).unwrap();
        let mut line = String::new();
        service.read_line(&mut line).unwrap();
        command.get_mut().write_all(line.as_bytes()).unwrap();
        line.clear();
        command.read_line(&mut line).unwrap();
        service.get_mut().write_all(line.as_bytes()).unwrap();
        line.clear();
        service.read_line(&mut line).unwrap();
        // The command can be gone.
        let _ = command.get_mut().write_all(line.as_bytes());
    };
    std::thread::spawn(move || {
        for command in listener.incoming() {
            // A command can wait for its answer for a long time.
            let real = real.clone();
            std::thread::spawn(move || hand_over(command.unwrap(), &real));
        }
    });
    assert_eq!(world.soldier("robin")["state"], "working");
    let output = robin.run_with_stdin(&["event", "tool"], "{}").ok();
    let _ = output.error_says("before it took the request");
    // This finds a state that never changes, or only after 40 seconds.
    wait_up_to(Duration::from_secs(40), "unknown state", || {
        (world.soldier("robin")["state"] == "unknown").then_some(())
    });
    assert_eq!(world.pending().len(), 1);
}

/// The last try of the command has no time left, and it hides no earlier cause.
// VERIFIES service:missing-service-is-named
#[test]
fn a_service_that_closes_each_connection_does_not_hang() {
    let world = World::without_service();
    fs::create_dir_all(world.runtime_dir()).unwrap();
    let listener = UnixListener::bind(world.runtime_dir().join("user.sock")).unwrap();
    std::thread::spawn(move || {
        for command in listener.incoming() {
            // The command can be gone.
            let _ = BufReader::new(command.unwrap()).read_line(&mut String::new());
        }
    });
    let output = world.user(&["list"]).ends_with(1);
    let output = output
        .error_says("the service closed the connection before it took the request")
        .error_says("Nothing changed. Run the command again.");
    assert!(!output.stderr.contains("hangs"), "{output}");
}

/// Only the first try has the whole time for a confirmation.
// VERIFIES service:missing-service-is-named
#[test]
fn a_service_that_comes_late_does_not_hang() {
    let world = World::without_service();
    fs::create_dir_all(world.runtime_dir()).unwrap();
    // Before it listens, the socket refuses each caller.
    let place = world.runtime_dir().join("user.sock");
    let socket = net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    net::bind(&socket, &SocketAddrUnix::new(&place).unwrap()).unwrap();
    let mut command = world.command(&["list"]).start();
    never_within(Duration::from_secs(2), "end of the command", || {
        (!command.runs()).then_some(())
    });
    net::listen(&socket, 8).unwrap();
    let output = command.wait().ends_with(1);
    let output = output
        .error_says("the service came late")
        .error_says("Nothing changed. Run the command again.");
    assert!(!output.stderr.contains("hangs"), "{output}");
}

/// The service comes late and hangs, and it goes on before the report of the failure.
// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_command_that_no_service_took_reports_its_failure() {
    let world = World::new();
    let place = world.runtime_dir().join("user.sock");
    let real = world.path("~/real.sock");
    fs::rename(&place, &real).unwrap();
    // Before it listens, the socket refuses each caller.
    let socket = net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    net::bind(&socket, &SocketAddrUnix::new(&place).unwrap()).unwrap();
    let mut command = world.command(&["list"]).with_no_terminal().start();
    never_within(Duration::from_secs(1), "end of the command", || {
        (!command.runs()).then_some(())
    });
    net::listen(&socket, 8).unwrap();
    std::thread::spawn(move || {
        let listener = UnixListener::from(socket);
        // Nobody confirms the first request, and its connection stays open.
        let first = listener.accept().unwrap();
        for stream in listener.incoming() {
            let mut command = BufReader::new(stream.unwrap());
            let mut service = BufReader::new(UnixStream::connect(&real).unwrap());
            // The request, its confirmation, its release, and its answer.
            for _ in 0..2 {
                let mut line = String::new();
                command.read_line(&mut line).unwrap();
                service.get_mut().write_all(line.as_bytes()).unwrap();
                line.clear();
                service.read_line(&mut line).unwrap();
                command.get_mut().write_all(line.as_bytes()).unwrap();
            }
        }
        drop(first);
    });
    let _ = command.wait().ends_with(1).error_says("came late");
    let item = world.wait_for_item("stuck", None);
    let title = item["title"].as_str().unwrap();
    assert!(title.contains("agents-army list"), "{title}");
}

/// The service takes the connection, and not the whole request.
// VERIFIES service:missing-service-is-named
#[test]
fn a_large_request_names_the_process_of_a_service_that_hangs() {
    let world = World::new();
    let shop = world.project("shop");
    let _ = world.open("robin", "worker", &shop.dir);
    world.without_systemd();
    let pid = world.service.pid().unwrap();
    signal(pid, Signal::STOP);
    let text = format!("info: {}", "a".repeat(1_000_000));
    let command = world.command(&["message", "robin", "-"]).stdin(&text);
    let output = command.run();
    signal(pid, Signal::CONT);
    let output = output.ends_with(1).error_says(&format!("`kill {pid}`"));
    assert!(output.longest_wait() < 10, "{output}");
}

/// How much memory the service holds, in MiB.
fn memory_of_the_service(world: &World) -> usize {
    let status =
        fs::read_to_string(format!("/proc/{}/status", world.service.pid().unwrap())).unwrap();
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"));
    let size = line.unwrap().trim().trim_end_matches(" kB");
    size.parse::<usize>().unwrap() / 1024
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn large_requests_wait_outside_the_memory() {
    let world = World::new();
    let socket = world.runtime_dir().join("user.sock");
    let before = memory_of_the_service(&world);
    // No request is whole yet.
    let part = vec![b'x'; 15 * 1024 * 1024];
    let streams: Vec<UnixStream> = (0..8)
        .map(|_| {
            let mut stream = UnixStream::connect(&socket).unwrap();
            stream.write_all(&part).unwrap();
            stream
        })
        .collect();
    let _ = world.user(&["list"]).ok();
    let held = memory_of_the_service(&world).saturating_sub(before);
    drop(streams);
    assert!(held < 40, "{held} MiB");
}
