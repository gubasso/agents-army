//! The actions of the shipped profiles, with no kitty and no window system.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::borrow::Borrow;
use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use rustix::fs::{AtFlags, CWD, FileType, Mode, Timespec, Timestamps, mknodat, utimensat};
use rustix::net::listen;
use serde_json::{Value, json};
use support::{Agent, AgentProfile, Output, UserCommand, World, wait_for};

/// The remote control of one kitty, which the test answers.
struct Remote {
    /// The name of the socket, which stands in each id.
    name: String,
    asked: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Remote {
    /// Listen on a socket, and answer `ls` with one window. Its one tab has a part for
    /// each of these processes, and the first part has the name of a soldier.
    fn start(socket: &Path, processes: &[u32], soldier: &str) -> Self {
        let parts = processes.iter().zip(1..).map(|(pid, id)| {
            let vars = if id == 1 {
                json!({ "agents_army_soldier": soldier })
            } else {
                json!({})
            };
            json!({ "id": id, "pid": pid, "is_active": id == 1, "user_vars": vars })
        });
        let tab = json!({ "id": 3, "title": "tab", "is_active": true,
            "windows": parts.collect::<Vec<_>>() });
        let windows = json!([{ "id": 7, "platform_window_id": 70, "tabs": [tab] }]);
        Self::with_list(socket, windows)
    }

    /// Listen on a socket, and answer `ls` with these windows.
    fn with_list(socket: &Path, windows: Value) -> Self {
        Self::with_answers(socket, move |command, _| {
            Answer::Now(if command == "ls" {
                json!({ "ok": true, "data": windows.to_string() })
            } else {
                json!({ "ok": true })
            })
        })
    }

    /// Listen on a socket, and answer each command and its input in this way.
    fn with_answers(
        socket: &Path,
        mut answer: impl FnMut(&str, &Value) -> Answer + Send + 'static,
    ) -> Self {
        let mut listener = Some(UnixListener::bind(socket).unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        thread::spawn(move || {
            while let Some(own) = &listener {
                let (mut caller, _) = own.accept().unwrap();
                let Some(question) = question_of(&mut caller) else {
                    continue;
                };
                let command = question["cmd"].as_str().unwrap().to_owned();
                let answer = answer(&command, &question["payload"]);
                log.lock()
                    .unwrap()
                    .push((command, question["payload"].clone()));
                let answer = match answer {
                    Answer::Now(answer) => answer,
                    Answer::Nothing => continue,
                    Answer::End => {
                        listener = None;
                        continue;
                    }
                };
                let answer = format!("\x1bP@kitty-cmd{answer}\x1b\\");
                caller.write_all(answer.as_bytes()).unwrap();
            }
        });
        let name = socket.file_name().unwrap().to_str().unwrap().to_owned();
        Self { name, asked }
    }

    fn session(&self) -> String {
        format!("{}:7", self.name)
    }

    fn tab(&self) -> String {
        format!("{}:3", self.name)
    }

    /// Each command except a look, with its input.
    fn orders(&self) -> Vec<(String, Value)> {
        let mut all = self.asked.lock().unwrap().clone();
        all.retain(|(command, _)| command != "ls");
        all
    }
}

/// What a kitty does with a command.
enum Answer {
    Now(Value),
    /// It hangs up, and still runs.
    Nothing,
    /// It ends before its answer.
    End,
}

/// The question of a caller, or `None` where it only connects.
fn question_of(caller: &mut UnixStream) -> Option<Value> {
    let mut asked = Vec::new();
    while !asked.ends_with(b"\x1b\\") {
        let mut byte = [0];
        caller.read_exact(&mut byte).ok()?;
        asked.push(byte[0]);
    }
    let text = asked.strip_prefix(b"\x1bP@kitty-cmd").unwrap();
    serde_json::from_slice(&text[..text.len() - 2]).ok()
}

/// A process that ends with the test.
struct Sleeper(Child);

impl Sleeper {
    fn start() -> Self {
        let mut sleep = Command::new("sleep");
        sleep.arg("600").env_clear();
        sleep.env("PATH", std::env::var_os("PATH").unwrap_or_default());
        Self(sleep.spawn().unwrap())
    }

    fn pid(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A world with a program `kitty`, and with a window system that only listens.
struct Desk<W = World> {
    world: W,
    screen: PathBuf,
    _waits: UnixListener,
}

impl Desk {
    fn new(kitty: &str) -> Self {
        Self::of(World::new(), kitty)
    }
}

impl<W: Borrow<World>> Desk<W> {
    fn of(world: W, kitty: &str) -> Self {
        world.borrow().install_shell_program("kitty", kitty);
        let screen = world.borrow().path("~/screen");
        let waits = UnixListener::bind(&screen).unwrap();
        Self {
            world,
            screen,
            _waits: waits,
        }
    }

    /// The folder with the sockets.
    fn sockets(&self) -> PathBuf {
        self.world
            .borrow()
            .runtime_dir()
            .parent()
            .unwrap()
            .join("kitty")
    }

    fn command(&self, action: &str) -> UserCommand {
        let command = self.world.borrow().command(&["adapter", "kitty", action]);
        command.env("WAYLAND_DISPLAY", self.screen.to_str().unwrap())
    }

    fn run(&self, action: &str, input: &Value) -> Output {
        let mut input = input.clone();
        input["schema_version"] = json!(1);
        self.command(action).stdin(&input.to_string()).run()
    }
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn an_action_with_no_terminal_and_no_desktop_tells_its_cause() {
    let world = World::new();
    let fails = |words: &[&str], why: &str| {
        let output = world.user(words).failed().error_says(why);
        assert_eq!(output.stdout, "", "{output}");
        assert_eq!(output.stderr.lines().count(), 1, "{output}");
    };
    fails(&["adapter", "dwm", "desktops"], "X display");
    fails(&["adapter", "kitty", "list"], "`kitty` is missing");
    world.install_shell_program("kitty", "touch ~/started\n");
    fails(&["adapter", "kitty", "list"], "no window system");
    assert!(!world.path("~/started").exists());
    for words in [
        &["adapter", "kitty", "focus"][..],
        &["adapter", "dwm", "place"],
    ] {
        let output = world.command(words).stdin("{\"schema_version\": 1}").run();
        let _ = output.failed().error_says("stdin holds no input");
    }
}

// VERIFIES places:any-terminal-works
#[test]
fn the_list_of_a_kitty_that_does_not_run_is_empty() {
    let desk = Desk::new("touch ~/started\n");
    let shown = desk.run("list", &json!({})).ok().json();
    assert_eq!(shown, json!({ "sessions": [] }));
    assert!(!desk.world.path("~/started").exists());
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn the_list_holds_the_sessions_of_each_kitty() {
    let desk = Desk::new("exit 1\n");
    let folder = desk.sockets();
    fs::create_dir(&folder).unwrap();
    let processes = [Sleeper::start(), Sleeper::start()];
    // The names stand in the other order than the ages.
    let old = Remote::start(&folder.join("two"), &[processes[0].pid()], "one");
    let new = Remote::start(&folder.join("one"), &[processes[1].pid()], "two");
    let hour = Timespec {
        tv_sec: 3600,
        tv_nsec: 0,
    };
    let times = Timestamps {
        last_access: hour,
        last_modification: hour,
    };
    utimensat(CWD, folder.join("two"), &times, AtFlags::empty()).unwrap();
    // A program that ended without a word leaves its socket behind.
    drop(UnixListener::bind(folder.join("left")).unwrap());
    fs::write(folder.join("no-socket"), "").unwrap();

    let shown = desk.run("list", &json!({})).ok().json();
    let tab = |remote: &Remote, process: &Sleeper, soldier: &str| {
        json!({
            "session": remote.session(),
            "desktop_window": "70",
            "tabs": [{
                "tab": remote.tab(),
                "title": "tab",
                "soldier": soldier,
                "processes": [{ "pid": process.pid(), "command": ["sleep", "600"] }],
            }],
        })
    };
    let expected = json!([
        tab(&old, &processes[0], "one"),
        tab(&new, &processes[1], "two")
    ]);
    assert_eq!(shown, json!({ "sessions": expected }));

    // This one listens, and says nothing.
    let _silent = UnixListener::bind(folder.join("silent")).unwrap();
    let shown = desk.run("list", &json!({})).ok().json();
    assert_eq!(shown, json!({ "sessions": expected, "complete": false }));
}

/// The service ends the action after ten seconds, and then it knows nothing of the others.
// VERIFIES places:any-terminal-works
#[test]
fn the_list_ends_in_time_beside_a_program_that_hangs() {
    let desk = Desk::new("exit 1\n");
    let folder = desk.sockets();
    fs::create_dir(&folder).unwrap();
    let process = Sleeper::start();
    let own = Remote::start(&folder.join("one"), &[process.pid()], "one");
    // This one gives a part of an answer again and again, and never its end.
    let slow = UnixListener::bind(folder.join("two")).unwrap();
    thread::spawn(move || {
        for caller in slow.incoming() {
            let mut caller = caller.unwrap();
            thread::spawn(move || {
                while caller.write_all(b" ").is_ok() {
                    thread::sleep(Duration::from_millis(50));
                }
            });
        }
    });
    let start = Instant::now();
    let shown = desk.run("list", &json!({})).ok().json();
    assert!(start.elapsed() < Duration::from_secs(8));
    assert_eq!(shown["complete"], false, "{shown}");
    assert_eq!(shown["sessions"][0]["session"], own.session(), "{shown}");
    assert_eq!(shown["sessions"].as_array().unwrap().len(), 1, "{shown}");
}

/// Nobody knows whether kitty can run there, so no other terminal takes its place.
// VERIFIES places:any-terminal-works
#[test]
fn a_window_system_that_hangs_opens_nothing_elsewhere() {
    let world = World::new();
    world.install_shell_program("kitty", "touch ~/started\n");
    let shop = world.project("shop");
    // Its queue is full, and it takes nobody from it.
    let screen = world.runtime_dir();
    let screen = screen.with_file_name(&world.env()["WAYLAND_DISPLAY"]);
    let waits = UnixListener::bind(&screen).unwrap();
    listen(&waits, 0).unwrap();
    let full = UnixStream::connect(&screen).unwrap();
    let open = world.command(&["open", "captain"]).dir(&shop.dir).start();
    let looks = || {
        let words = ["adapter", "kitty", "list"].map(str::to_owned);
        let mut all = support::processes().into_iter();
        all.find(|one| one.argv.ends_with(&words))
    };
    let _ = wait_for("the look at kitty", looks);
    let shown = open.wait().ends_with(1);
    let _ = shown
        .error_says("`kitty` gave no answer")
        .error_says("10 seconds");
    assert_eq!(world.terminal.tabs().len(), 0);
    assert_eq!(world.soldier_names(), [] as [&str; 0]);
    assert!(!world.path("~/started").exists());
    wait_for("the end of the look", || looks().is_none().then_some(()));

    // One that refuses at once says that kitty cannot run there.
    drop((full, waits));
    let _ = world.user_in(&shop.dir, &["open", "captain"]).ok();
    let _ = world.terminal.tab_of("captain-shop");
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_close_reaches_one_part_of_the_right_kitty() {
    let desk = Desk::new("exit 1\n");
    let folder = desk.sockets();
    fs::create_dir(&folder).unwrap();
    let processes = [Sleeper::start(), Sleeper::start()];
    let pids: Vec<u32> = processes.iter().map(Sleeper::pid).collect();
    let other = Remote::start(&folder.join("one"), &pids, "one");
    let own = Remote::start(&folder.join("two"), &pids, "two");
    let close = |pid: Option<u32>| {
        let input = json!({ "session": own.session(), "tab": own.tab(), "pid": pid });
        desk.run("close", &input)
    };
    let _ = close(Some(pids[1])).ok();
    let _ = close(None).ok();
    let expected = [
        ("close-window".to_owned(), json!({ "match": "id:2" })),
        ("close-tab".to_owned(), json!({ "match": "id:3" })),
    ];
    assert_eq!(own.orders(), expected);
    // A process that runs somewhere else closes nothing.
    let _ = close(Some(std::process::id())).failed();
    assert_eq!(own.orders().len(), 2);
    assert_eq!(other.orders(), []);
    // The id of a session leads to no file outside the folder.
    let outside = json!({ "session": "../one:7", "tab": "../one:3", "pid": null });
    let _ = desk.run("close", &outside).failed();
}

// VERIFIES places:any-terminal-works
#[test]
fn a_kitty_that_ends_with_its_last_tab_closed_it() {
    let desk = Desk::new("exit 1\n");
    let folder = desk.sockets();
    fs::create_dir(&folder).unwrap();
    let close = |name: &str, ends: bool| {
        let part = json!({ "id": 1, "pid": 1, "is_active": true });
        let tab = json!({ "id": 3, "title": "tab", "is_active": true, "windows": [part] });
        let windows = json!([{ "id": 7, "platform_window_id": 70, "tabs": [tab] }]);
        let remote = Remote::with_answers(&folder.join(name), move |command, _| match command {
            "ls" => Answer::Now(json!({ "ok": true, "data": windows.to_string() })),
            _ if ends => Answer::End,
            _ => Answer::Nothing,
        });
        let input = json!({ "session": remote.session(), "tab": remote.tab(), "pid": null });
        let output = desk.run("close", &input);
        assert_eq!(remote.orders().len(), 1);
        output
    };
    let _ = close("ends", true).ok();
    // This one still runs, so nobody knows whether the tab closed.
    let _ = close("runs", false).failed().error_says("kitty");
}

/// The tabs of one window, as kitty keeps them. The id of a tab is the one of its part.
struct Tabs {
    ids: Vec<u64>,
    active: usize,
}

impl Tabs {
    fn answer(&mut self, command: &str, input: &Value) -> Answer {
        let mut data = Value::Null;
        match command {
            "ls" => {
                let tabs = self.ids.iter().zip(0..).map(|(id, place)| {
                    let part = json!({ "id": id, "pid": 1, "is_active": true });
                    json!({ "id": id, "title": "tab", "is_active": place == self.active,
                        "windows": [part] })
                });
                let tabs: Vec<Value> = tabs.collect();
                let windows = json!([{ "id": 7, "platform_window_id": 70, "tabs": tabs }]);
                data = windows.to_string().into();
            }
            "action" => {
                let action = input["action"].as_str().unwrap();
                let number = action.strip_prefix("goto_tab ").unwrap();
                self.active = number.parse::<usize>().unwrap() - 1;
            }
            "launch" => {
                let place = match input["location"].as_str().unwrap() {
                    "before" => self.active,
                    "last" => self.ids.len(),
                    other => panic!("{other}"),
                };
                // In a window without the focus, kitty shows the new tab.
                self.ids.insert(place, NEW);
                self.active = place;
                data = NEW.into();
            }
            _ => {}
        }
        Answer::Now(json!({ "ok": true, "data": data }))
    }
}

/// The id of the tab that a kitty of the test opens.
const NEW: u64 = 9;

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_new_tab_leaves_the_active_one_in_front() {
    let desk = Desk::new("exit 1\n");
    let folder = desk.sockets();
    fs::create_dir(&folder).unwrap();
    let dir = desk.world.path("~").display().to_string();
    for (name, active, position, expected) in [
        ("before", 1, Some(0), [NEW, 1, 2]),
        ("at", 1, Some(1), [1, NEW, 2]),
        ("after", 0, Some(1), [1, NEW, 2]),
        ("last", 0, None, [1, 2, NEW]),
    ] {
        let tabs = Arc::new(Mutex::new(Tabs {
            ids: vec![1, 2],
            active,
        }));
        let own = tabs.clone();
        let remote = Remote::with_answers(&folder.join(name), move |command, input| {
            own.lock().unwrap().answer(command, input)
        });
        let input = json!({
            "session": remote.session(), "position": position, "title": "worker",
            "soldier": "one", "dir": dir, "commands": [["lark"]], "env": {},
        });
        let opened = desk.run("open", &input).ok().json();
        assert_eq!(opened["tab"], format!("{name}:{NEW}"));
        let (ids, shown) = {
            let tabs = tabs.lock().unwrap();
            (tabs.ids.clone(), tabs.ids[tabs.active])
        };
        assert_eq!(ids, expected, "{name}");
        assert_eq!(shown, [1, 2][active], "{name}");
    }
}

// VERIFIES places:any-terminal-works
#[test]
fn a_mistake_in_the_answer_of_kitty_shows_no_value() {
    let desk = Desk::new("exit 1\n");
    let folder = desk.sockets();
    fs::create_dir(&folder).unwrap();
    // The list has the environment of each program, and here one value stands in a wrong place.
    let part = json!({ "id": 1, "pid": "hidden-value", "env": { "KEY": "hidden-value" } });
    let tab = json!({ "id": 3, "title": "tab", "is_active": true, "windows": [part] });
    let windows = json!([{ "id": 7, "platform_window_id": 70, "tabs": [tab] }]);
    let remote = Remote::with_list(&folder.join("one"), windows);

    let shown = desk.run("list", &json!({})).ok().json();
    assert_eq!(shown, json!({ "sessions": [], "complete": false }));
    let input = json!({ "session": remote.session(), "tab": remote.tab(), "pid": null });
    let refused = desk.run("close", &input).failed();
    let refused = refused.error_says("the list of kitty cannot be read");
    let printed = format!("{refused:?}");
    assert!(!printed.contains("hidden-value"), "{printed}");

    // The input of an opening has the environment of the new program.
    let input = json!({
        "session": null, "position": null, "title": "worker", "soldier": "one", "dir": "/",
        "commands": [["true"]], "env": "hidden-value",
    });
    let refused = desk.run("open", &input).failed();
    let refused = refused.error_says("stdin holds no input of the action");
    let printed = format!("{refused:?}");
    assert!(!printed.contains("hidden-value"), "{printed}");
}

// VERIFIES places:any-terminal-works
#[test]
fn a_new_session_is_a_kitty_of_its_own() {
    let desk =
        Desk::new("printf '%s\\n' \"$@\" > ~/new\nenv > ~/env\nmv ~/new ~/words\nexec sleep 600\n");
    let world = &desk.world;
    let dir = world.path("~").display().to_string();
    let input = json!({
        "session": null, "position": null, "title": "worker", "soldier": "one", "dir": dir,
        "commands": [["lark"]],
        "env": { "PATH": world.env()["PATH"], "HOME": dir, "AGENTS_ARMY_SOCKET": "/own" },
    });
    let program = Sleeper::start();
    let (opened, remote) = thread::scope(|scope| {
        let open = scope.spawn(|| desk.run("open", &input));
        let words = wait_for("the start of kitty", || {
            fs::read_to_string(world.path("~/words")).ok()
        });
        let words: Vec<&str> = words.lines().collect();
        assert!(
            words.contains(&"allow_remote_control=socket-only"),
            "{words:?}"
        );
        let at = words.iter().position(|word| *word == "--listen-on");
        let socket = words[at.unwrap() + 1].strip_prefix("unix:").unwrap();
        assert_eq!(Path::new(socket).parent(), Some(&*desk.sockets()));
        let remote = Remote::start(Path::new(socket), &[program.pid()], "one");
        (open.join().unwrap(), remote)
    });
    let opened = opened.ok().json();
    let expected = json!({
        "session": remote.session(), "tab": remote.tab(), "desktop_window": "70",
    });
    assert_eq!(opened, expected);
    let expected = [
        (
            "set-user-vars".to_owned(),
            json!({ "match": "id:1", "var": ["agents_army_soldier=one"] }),
        ),
        (
            "set-tab-title".to_owned(),
            json!({ "match": "window_id:1", "title": "worker" }),
        ),
    ];
    assert_eq!(remote.orders(), expected);
    // Another tab that the user opens there belongs to no soldier.
    let env = world.read("~/env");
    assert!(!env.contains("AGENTS_ARMY_"), "{env}");
}

// VERIFIES places:any-terminal-works
#[test]
fn a_kitty_that_does_not_start_tells_its_cause() {
    let desk = Desk::new("printf 'no fonts\\nhere\\033[2J' >&2; exit 3\n");
    let dir = desk.world.path("~").display().to_string();
    let input = json!({
        "session": null, "position": null, "title": "shop", "soldier": null, "dir": dir,
        "commands": [["lark"]], "env": {},
    });
    let refused = desk.run("open", &input).failed();
    // The text of kitty stands in the one line of the error.
    let refused = refused.error_says("no fonts\\nhere\\u001b[2J");
    assert_eq!(refused.stderr.lines().count(), 1, "{refused}");
    assert_eq!(fs::read_dir(desk.sockets()).unwrap().count(), 0);
    let starts = desk.world.runtime_dir().join("starts");
    assert_eq!(fs::read_dir(starts).unwrap().count(), 0);
}

// VERIFIES places:any-terminal-works
#[test]
fn a_kitty_with_no_complete_window_does_not_stay() {
    // A kitty that shows no window in ten seconds ends in the same way as this one, which
    // refuses a name. It ends by itself later, so that a failure of this test ends too.
    let desk = Desk::new("printf '%s\\n' \"$$\" \"$@\" > ~/new\nmv ~/new ~/words\nexec sleep 30\n");
    let world = &desk.world;
    let input = json!({
        "session": null, "position": null, "title": "worker", "soldier": "one",
        "dir": world.path("~").display().to_string(), "commands": [["lark"]],
        "env": { "PATH": world.env()["PATH"], "HOME": world.path("~").display().to_string() },
    });
    let refused = thread::scope(|scope| {
        let open = scope.spawn(|| desk.run("open", &input));
        let words = wait_for("the start of kitty", || {
            fs::read_to_string(world.path("~/words")).ok()
        });
        let words: Vec<&str> = words.lines().collect();
        let at = words.iter().position(|word| *word == "--listen-on");
        let socket = words[at.unwrap() + 1].strip_prefix("unix:").unwrap();
        let part = json!({ "id": 1, "pid": 1, "is_active": true });
        let tab = json!({ "id": 3, "title": "tab", "is_active": true, "windows": [part] });
        let windows = json!([{ "id": 7, "platform_window_id": 70, "tabs": [tab] }]);
        let _remote = Remote::with_answers(Path::new(socket), move |command, _| {
            Answer::Now(if command == "ls" {
                json!({ "ok": true, "data": windows.to_string() })
            } else {
                json!({ "ok": false, "error": "no names here" })
            })
        });
        let process = Path::new("/proc").join(words[0]);
        wait_for("end of kitty", || (!process.exists()).then_some(()));
        open.join().unwrap()
    });
    let _ = refused.failed().error_says("no names here");
    assert_eq!(fs::read_dir(desk.sockets()).unwrap().count(), 0);
}

// --- Who can call an action --------------------------------------------------

/// Each of these actions, with what it says to a caller that it accepts. Two of them read
/// no input, and the other one gets none that it can use.
const ACTIONS: [(&[&str], &str); 3] = [
    (&["kitty", "list"], "`kitty` is missing"),
    (&["kitty", "screen"], "stdin holds no input"),
    (&["dwm", "desktops"], "X display"),
];

const ONLY_THE_USER: &str = "code: service/only-the-user";

/// The line that makes a pipe the input of a program. Its other end stays open, so a
/// program that reads it waits for ever.
const WITH_AN_OPEN_INPUT: &str = "exec 3<> ~/input; exec \"$@\" <&3";

/// Make the profile of `claude` wrong. The first text lets a reader find its programs, and
/// the second one does not.
fn damage_the_profile(world: &World, text: &str) {
    let file = "~/.config/agents-army/agents/claude.toml";
    let right = world.read(file);
    world.write(file, &format!("{text}\n{right}"));
}

/// Run each action inside an agent, and tell whether each one was refused before it read
/// its input.
fn is_refused(agent: &Agent, before: &[&str]) {
    for (action, _) in ACTIONS {
        let own = ["agents-army", "adapter"];
        let start = ["bash", "-c", WITH_AN_OPEN_INPUT, "-"];
        let words = [&start[..], before, &own, action].concat();
        let refused = agent.run_program(&words).refused();
        let refused = refused.error_says(ONLY_THE_USER);
        assert_eq!(refused.stdout, "", "{refused}");
    }
}

fn is_accepted(world: &World) {
    for (action, says) in ACTIONS {
        let words = [&["adapter"], action].concat();
        let output = world.command(&words).stdin("none").run().failed();
        let _ = output.never_says(ONLY_THE_USER).error_says(says);
    }
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn no_agent_calls_an_action_of_a_terminal_or_a_desktop() {
    for damage in [None, Some("unknown = 1"), Some("= no TOML")] {
        let world = World::new();
        let shop = world.project("shop");
        let input = world.path("~/input");
        mknodat(CWD, &input, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
        let soldier = world.open("one", "worker", &shop.dir);
        let by_hand = world.agent_on(world.in_lark(&shop.dir, &["claude"]).main());
        // The service saw both agents before the mistake.
        assert_eq!(world.soldiers().len(), 2);
        if let Some(text) = damage {
            damage_the_profile(&world, text);
        }
        let without = ["env", "-u", "AGENTS_ARMY_SOCKET"];
        let each_one = || {
            is_refused(&soldier, &[]);
            is_refused(&soldier, &without);
            is_refused(&by_hand, &without);
            is_accepted(&world);
        };
        each_one();
        world.service.stop();
        each_one();
    }
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn an_agent_that_the_service_saw_stays_an_agent() {
    let world = World::new();
    let shop = world.project("shop");
    let input = world.path("~/input");
    mknodat(CWD, &input, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
    // No shipped profile names this program.
    let file = "~/.config/agents-army/agents/robin.toml";
    let of = |program: &str| AgentProfile::new("robin").process(&[program]).toml();
    world.install_agent_program("heron");
    world.write(file, &of("heron"));
    let agent = world.agent_on(world.in_lark(&shop.dir, &["heron"]).main());
    let _ = world.unknown_soldier(&shop.dir);
    world.write(file, &of("no-such-agent"));
    is_refused(&agent, &["env", "-u", "AGENTS_ARMY_SOCKET"]);
    is_accepted(&world);
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn a_damaged_list_of_the_agents_refuses_nobody() {
    let world = World::new();
    let shop = world.project("shop");
    let soldier = world.open("one", "worker", &shop.dir);
    world.service.stop();
    let file = world.state_dir().join("agents.json");
    for text in ["no JSON", "{\"boot\": 1}", ""] {
        fs::write(&file, text).unwrap();
        is_accepted(&world);
        let words = ["agents-army", "adapter", "dwm", "desktops"];
        let refused = soldier.run_program(&words).refused();
        let _ = refused.error_says(ONLY_THE_USER);
    }
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn the_service_calls_each_action() {
    let world = World::new();
    let calls: Vec<String> = ACTIONS
        .iter()
        .map(|(action, _)| format!("agents-army adapter {} < ~/none", action.join(" ")))
        .collect();
    let probe = format!(
        "if [ \"$1\" = list ]; then ({}) > ~/new 2>&1; mv ~/new ~/said; fi\nexec lark \"$1\"\n",
        calls.join("; ")
    );
    world.write("~/none", "none");
    world.install_shell_program("probe", &probe);
    let actions = ["list", "open"].map(|one| format!("{one} = [\"probe\", \"{one}\"]\n"));
    let file = "~/.config/agents-army/terminals/lark.toml";
    world.write(file, &format!("[actions]\n{}", actions.concat()));
    let is_accepted = || {
        let _ = fs::remove_file(world.path("~/said"));
        let _ = world.user(&["config", "get", "places.terminal"]).ok();
        let said = world.read("~/said");
        assert!(!said.contains(ONLY_THE_USER), "{said}");
        for (_, says) in ACTIONS {
            assert!(said.contains(says), "no `{says}` in {said}");
        }
    };
    is_accepted();
    damage_the_profile(&world, "unknown = 1");
    is_accepted();
}

// --- The start of a tab ------------------------------------------------------

/// What the command of a tab says where no start waits for it.
const NOTHING_WAITS: &str = "no start of a tab waits there";

/// A value of the environment of a program that nobody else has to see.
const HIDDEN: &str = "hidden-value";

/// The program of a tab. It writes one line for each time that it runs.
const COUNTS: &str = "printf 'x\\n' >> ran; env > env; pwd > dir";

/// The files of the starts that wait.
fn starts(world: &World) -> Vec<PathBuf> {
    let folder = fs::read_dir(world.runtime_dir().join("starts"));
    let files = folder.into_iter().flatten();
    files.map(|entry| entry.unwrap().path()).collect()
}

/// Let kitty open a tab with this command, and give the command that kitty gets.
fn in_a_tab_of_kitty<W: Borrow<World>>(
    desk: &Desk<W>,
    name: &str,
    command: &Value,
    env: &Value,
) -> Vec<String> {
    let folder = desk.sockets();
    fs::create_dir_all(&folder).unwrap();
    let mut tabs = Tabs {
        ids: vec![1],
        active: 0,
    };
    let remote = Remote::with_answers(&folder.join(name), move |command, input| {
        tabs.answer(command, input)
    });
    let input = json!({
        "session": remote.session(), "position": null, "title": "shop", "soldier": null,
        "dir": desk.world.borrow().path("~"), "commands": [command], "env": env,
    });
    let _ = desk.run("open", &input).ok();
    let orders = remote.orders();
    let (_, launch) = orders.iter().find(|(order, _)| order == "launch").unwrap();
    assert!(!launch.to_string().contains(HIDDEN), "{launch}");
    serde_json::from_value(launch["args"].clone()).unwrap()
}

/// The program of a tab that [`COUNTS`], and its environment.
fn that_counts(desk: &Desk, name: &str) -> Vec<String> {
    let env = json!({ "PATH": desk.world.env()["PATH"], "KEY": HIDDEN });
    in_a_tab_of_kitty(desk, name, &json!(["sh", "-c", COUNTS]), &env)
}

/// Run the command of a tab, in another folder than the one of its start.
fn become_it(world: &World, command: &[String]) -> Output {
    let words: Vec<&str> = command[1..].iter().map(String::as_str).collect();
    world.command(&words).dir(&world.runtime_dir()).run()
}

// VERIFIES service:soldier-has-a-fixed-list
// VERIFIES soldiers:environment-is-clean
#[test]
fn a_tab_of_kitty_gets_the_environment_of_its_file() {
    let desk = Desk::new("exit 1\n");
    let world = &desk.world;
    let command = that_counts(&desk, "one");
    assert_eq!(starts(world).len(), 1);
    let words: Vec<&str> = command[1..].iter().map(String::as_str).collect();
    // kitty gives its own environment to each program.
    let start = world.command(&words).dir(&world.project("shop").dir);
    let start = start
        .env("KITTY_WINDOW_ID", "3")
        .env("OF_KITTY_ITSELF", "1");
    let _ = start.env("TERM", "xterm-kitty").run().ok();
    let env = world.read("~/env");
    let has = |line: &str| env.lines().any(|one| one == line);
    assert!(has("KITTY_WINDOW_ID=3") && has("TERM=xterm-kitty"), "{env}");
    assert!(has(&format!("KEY={HIDDEN}")), "{env}");
    assert!(!env.contains("OF_KITTY_ITSELF"), "{env}");
    let home = fs::canonicalize(world.path("~")).unwrap();
    assert_eq!(world.read("~/dir").trim_end(), home.display().to_string());
    assert_eq!(starts(world), Vec::<PathBuf>::new());

    let again = become_it(world, &command).failed();
    let _ = again.error_says(NOTHING_WAITS);
    assert_eq!(world.read("~/ran"), "x\n");
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn only_one_of_two_tabs_gets_a_start() {
    let desk = Desk::new("exit 1\n");
    let world = &desk.world;
    for round in 1..=10 {
        let command = that_counts(&desk, &format!("round-{round}"));
        let words: Vec<&str> = command[1..].iter().map(String::as_str).collect();
        let tabs = [(); 4].map(|()| world.command(&words).start());
        let ends = tabs.map(support::UserRun::wait);
        let lost = ends.iter().filter(|end| end.code == 1);
        assert_eq!(lost.count(), 3, "{ends:?}");
        assert_eq!(world.read("~/ran").lines().count(), round);
    }
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn a_tab_opens_no_file_that_is_no_start() {
    let desk = Desk::new("exit 1\n");
    let world = &desk.world;
    let command = that_counts(&desk, "one");
    let file = starts(world).pop().unwrap();
    let folder = file.parent().unwrap();
    let [text, inner, pipe] = ["text", "folder", "pipe"].map(|name| folder.join(name));
    fs::write(&text, HIDDEN).unwrap();
    fs::create_dir(&inner).unwrap();
    // A program that opens this one waits for ever.
    mknodat(CWD, &pipe, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
    let missing = folder.join("missing");
    let paths = [&text, &inner, &pipe, &missing, &folder.to_owned()];
    for path in paths {
        let mut other = command.clone();
        *other.last_mut().unwrap() = path.display().to_string();
        let refused = become_it(world, &other).failed();
        assert!(!refused.text().contains(HIDDEN), "{refused}");
    }
    assert_eq!(fs::read_to_string(&text).unwrap(), HIDDEN);
    assert!(inner.is_dir() && pipe.exists() && !missing.exists());

    // The same file in another folder is no start of the program.
    let copy = world.path("~/").join(file.file_name().unwrap());
    fs::copy(&file, &copy).unwrap();
    let mut other = command.clone();
    *other.last_mut().unwrap() = copy.display().to_string();
    let _ = become_it(world, &other).failed().error_says(NOTHING_WAITS);
    assert!(copy.exists() && file.exists() && !world.path("~/ran").exists());

    // With a second name, the file can belong to another place.
    let second = world.path("~/second");
    fs::hard_link(&file, &second).unwrap();
    let _ = become_it(world, &command)
        .failed()
        .error_says(NOTHING_WAITS);
    assert!(file.exists() && !world.path("~/ran").exists());
    fs::remove_file(&second).unwrap();
    let _ = become_it(world, &command).ok();
    assert_eq!(world.read("~/ran"), "x\n");
}

// VERIFIES service:state-is-private
#[test]
fn a_start_waits_for_the_late_tab_of_a_kitty_that_runs() {
    let desk = Desk::new("exit 1\n");
    let world = &desk.world;
    let folder = desk.sockets();
    fs::create_dir(&folder).unwrap();
    let remote = Remote::with_answers(&folder.join("one"), no_tab_comes(vec![1]));
    let env = json!({ "PATH": world.env()["PATH"], "KEY": HIDDEN });
    let input = json!({
        "session": remote.session(), "position": null, "title": "shop", "soldier": null,
        "dir": world.path("~"), "commands": [["sh", "-c", COUNTS]], "env": env,
    });
    let refused = desk.run("open", &input).failed().error_says("no tab here");
    assert!(!refused.text().contains(HIDDEN), "{refused}");
    assert_eq!(starts(world).len(), 1);
    let orders = remote.orders();
    let (_, launch) = orders.iter().find(|(order, _)| order == "launch").unwrap();
    let command: Vec<String> = serde_json::from_value(launch["args"].clone()).unwrap();
    let _ = become_it(world, &command).ok();
    assert_eq!(world.read("~/ran"), "x\n");
    assert_eq!(starts(world), Vec::<PathBuf>::new());
}

/// The answers of a kitty with these tabs, which opens no other one.
fn no_tab_comes(ids: Vec<u64>) -> impl FnMut(&str, &Value) -> Answer + Send + 'static {
    let mut tabs = Tabs { ids, active: 0 };
    move |command, input| {
        if command == "launch" {
            return Answer::Now(json!({ "ok": false, "error": "no tab here" }));
        }
        tabs.answer(command, input)
    }
}

// VERIFIES service:state-is-private
#[test]
fn a_start_goes_after_its_longest_wait() {
    let desk = Desk::new("exit 1\n");
    let world = &desk.world;
    let written = |file: &Path, minutes: u64| {
        let time = SystemTime::now() - Duration::from_mins(minutes);
        File::open(file).unwrap().set_modified(time).unwrap();
    };
    let late = that_counts(&desk, "late");
    let of_late = PathBuf::from(late.last().unwrap());
    written(&of_late, 9);
    let in_time = that_counts(&desk, "in-time");
    assert!(of_late.exists());
    written(&of_late, 11);
    let _ = that_counts(&desk, "next");
    assert!(!of_late.exists());
    assert_eq!(starts(world).len(), 2);

    // The tab itself comes too late, before each other look.
    let too_late = that_counts(&desk, "too-late");
    let of_too_late = PathBuf::from(too_late.last().unwrap());
    written(&of_too_late, 11);
    for command in [&late, &too_late] {
        let _ = become_it(world, command).failed().error_says(NOTHING_WAITS);
    }
    assert!(!of_too_late.exists() && !world.path("~/ran").exists());
    written(Path::new(in_time.last().unwrap()), 9);
    let _ = become_it(world, &in_time).ok();
    assert_eq!(world.read("~/ran"), "x\n");
}

// VERIFIES service:state-is-private
#[test]
fn a_first_tab_keeps_its_start_when_the_soldier_gets_no_tab() {
    let world = World::new();
    world.install_command("monitor");
    world.configure("[places]\nterminal = \"kitty\"\nfirst_tab = [\"monitor\"]\n");
    let shop = world.project("shop");
    let kitty = "printf '%s\\n' \"$@\" > ~/new\nmv ~/new ~/words\nexec sleep 600\n";
    let desk = Desk::of(&world, kitty);
    // The service looks for its own window system there.
    let screen = desk
        .sockets()
        .with_file_name(&world.env()["WAYLAND_DISPLAY"]);
    let _screen = UnixListener::bind(screen).unwrap();
    let call = world.command(&["open", "captain"]).dir(&shop.dir).start();
    let words = wait_for("the start of kitty", || {
        fs::read_to_string(world.path("~/words")).ok()
    });
    let words: Vec<&str> = words.lines().collect();
    let at = words
        .iter()
        .position(|word| *word == "--listen-on")
        .unwrap();
    let socket = words[at + 1].strip_prefix("unix:").unwrap();
    let remote = Remote::with_answers(Path::new(socket), no_tab_comes(vec![1]));
    let _ = call.wait().refused();
    assert!(remote.orders().iter().any(|(order, _)| order == "launch"));

    // Only the start of the first tab waits, and its tab still comes.
    let own = starts(&world);
    let [file] = &own[..] else {
        panic!("{own:?}");
    };
    let first = words.iter().position(|word| word.ends_with("/agents-army"));
    let command = &words[first.unwrap()..];
    assert_eq!(command.last().map(Path::new), Some(&**file));
    let _tab = world.in_terminal(command);
    assert_eq!(world.running_command("monitor").dir(), shop.dir);
    assert_eq!(starts(&world), Vec::<PathBuf>::new());
    drop(desk);
}

/// The command of the tab that `lark` opens last, from its request.
fn command_of_the_tab(world: &World) -> Vec<String> {
    let mut requests = world.actions_of("lark").into_iter();
    let (_, request) = requests.rfind(|(action, _)| action == "open").unwrap();
    serde_json::from_value(request["commands"][0].clone()).unwrap()
}

// VERIFIES service:soldier-has-a-fixed-list
#[test]
fn a_late_tab_takes_no_start_of_another_opening() {
    let world = World::new();
    let shop = world.project("shop");
    // The session exists, so each next tab is the one of a soldier.
    let _ = world.open("first", "worker", &shop.dir);
    let open = |name: &str, tab_opens: bool| {
        let opening = world.hold_the_next_opening(tab_opens);
        let name = format!("--name={name}");
        let words = ["open", "worker", "--new", &name];
        let call = world.command(&words).dir(&shop.dir).start();
        opening.wait_until_it_starts();
        (opening, call)
    };
    let (opening, call) = open("one", false);
    let late = command_of_the_tab(&world);
    opening.go_on();
    let _ = call.wait().refused();
    assert_eq!(starts(&world), Vec::<PathBuf>::new());

    let (opening, call) = open("two", true);
    let waits = starts(&world);
    assert_eq!(waits.len(), 1);
    let words: Vec<&str> = late.iter().map(String::as_str).collect();
    assert_eq!(world.in_terminal(&words).wait_for_the_end(), 1);
    assert_eq!(starts(&world), waits);
    opening.go_on();
    let _ = call.wait().ok();
    world.agent("two").wait_until_idle();
}

// VERIFIES soldiers:environment-is-clean
// VERIFIES places:any-terminal-works
#[test]
fn an_agent_keeps_what_its_terminal_says_about_itself() {
    let world = World::new();
    let shop = world.project("shop");
    let login = world.read("~/.bash_profile");
    let own = "export TERM=of-login COLORTERM=of-login SHOP_KEY=blue NEST_PANE=of-login\n";
    world.write("~/.bash_profile", &format!("{login}{own}"));
    // The session exists, so each next tab is the one of a soldier.
    let _ = world.open("first", "worker", &shop.dir);
    for in_kitty in [false, true] {
        let name = if in_kitty { "two" } else { "one" };
        let opening = world.hold_the_next_opening(true);
        let name_it = format!("--name={name}");
        let words = ["open", "worker", "--new", &name_it];
        let call = world.command(&words).dir(&shop.dir);
        let call = call.env("OF_THE_CALLER", "1").start();
        opening.wait_until_it_starts();
        let mut command = command_of_the_tab(&world);
        if in_kitty {
            // kitty writes no second file for this command.
            let desk = Desk::of(&world, "exit 1\n");
            command = in_a_tab_of_kitty(&desk, "one", &json!(command), &json!({}));
        }
        assert_eq!(starts(&world).len(), 1);
        // The terminal is slow, so this tab is the first one with the command.
        let words: Vec<&str> = command.iter().map(String::as_str).collect();
        let variables = [
            ("TERM", "of-the-tab"),
            ("COLORTERM", "of-the-tab"),
            ("NEST_TAB", "7"),
            ("NEST_PANE", "7"),
            ("KITTY_WINDOW_ID", "7"),
        ];
        let home = world.path("~");
        let _tab = world.in_terminal_with(&words, &home, support::WIDE, &variables);
        let agent = world.agent(name);
        agent.wait_until_idle();
        opening.go_on();
        let _ = call.wait().ok();

        for (variable, expected) in [
            ("TERM", Some("of-the-tab")),
            ("COLORTERM", Some("of-the-tab")),
            ("KITTY_WINDOW_ID", Some("7")),
            // In a tab of kitty, nobody knows who set such a name.
            ("NEST_TAB", (!in_kitty).then_some("7")),
            ("NEST_PANE", Some("of-login")),
            ("SHOP_KEY", Some("blue")),
            ("OF_THE_CALLER", None),
        ] {
            assert_eq!(agent.env(variable), expected, "{variable} in {name}");
        }
        assert_eq!(agent.dir(), shop.dir);
        assert_eq!(starts(&world), Vec::<PathBuf>::new());
    }
}
