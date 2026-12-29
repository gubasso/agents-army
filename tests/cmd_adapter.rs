//! The actions of the shipped profiles, with no kitty and no window system.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::{Read as _, Write as _};
use std::os::fd::OwnedFd;
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};

use support::{World, wait_for};

/// The desktop of one test. The program finds each `kitty` of its desktop among the
/// processes that it sees. Where nothing hides the processes of another test, that one
/// has another desktop.
fn desktop_of(world: &World) -> String {
    format!(":{}", world.path("~").display())
}

/// A process with the name `kitty` on a desktop. It holds this socket, where the test
/// answers.
struct Kitty(Child);

impl Kitty {
    fn start(desktop: &str, socket: Option<&UnixListener>) -> Self {
        let socket = socket.map(|socket| OwnedFd::from(socket.try_clone().unwrap()));
        // It waits for its input, which ends with the test.
        let mut command = Command::new("bash");
        command.arg0("kitty").args(["-c", "read -r"]);
        // It gets nothing else of the environment of the person who runs the test.
        command.env_clear();
        command.env("PATH", std::env::var_os("PATH").unwrap_or_default());
        command.env("DISPLAY", desktop).stdin(Stdio::piped());
        command.stdout(socket.map_or_else(Stdio::null, Stdio::from));
        let kitty = Self(command.spawn().unwrap());
        // The kernel can show the old command line for a moment after the start.
        let shows = |file: &str, entry: &str| {
            let path = format!("/proc/{}/{file}", kitty.0.id());
            let text = fs::read(path).unwrap_or_default();
            text.split(|byte| *byte == 0)
                .any(|one| one == entry.as_bytes())
        };
        let desktop = format!("DISPLAY={desktop}");
        wait_for("kitty with its name and its desktop", || {
            (shows("cmdline", "kitty") && shows("environ", &desktop)).then_some(())
        });
        kitty
    }
}

impl Drop for Kitty {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// It ends the wait of [`answer_once`] for a caller, also after a panic.
struct LastCaller<'a>(&'a UnixListener);

impl Drop for LastCaller<'_> {
    fn drop(&mut self) {
        if let Ok(address) = self.0.local_addr() {
            let _ = UnixStream::connect_addr(&address);
        }
    }
}

/// Answer one `ls` with a window and no tab, as the remote control of kitty does. A
/// caller that asks nothing gets no answer.
fn answer_once(socket: &UnixListener) {
    let (mut caller, _) = socket.accept().unwrap();
    let mut asked = Vec::new();
    while !asked.ends_with(b"\x1b\\") {
        let mut byte = [0];
        if caller.read_exact(&mut byte).is_err() {
            return;
        }
        asked.push(byte[0]);
    }
    let windows = r#"[{\"id\":7,\"platform_window_id\":70,\"tabs\":[]}]"#;
    let answer = format!("\x1bP@kitty-cmd{{\"ok\":true,\"data\":\"{windows}\"}}\x1b\\");
    caller.write_all(answer.as_bytes()).unwrap();
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn an_action_with_no_terminal_and_no_desktop_tells_its_cause() {
    let world = World::new();
    for words in [
        &["adapter", "kitty", "list"][..],
        &["adapter", "dwm", "desktops"],
    ] {
        let output = world.user(words).failed();
        assert_eq!(output.stdout, "", "{output}");
        assert_eq!(output.stderr.lines().count(), 1, "{output}");
    }
    for words in [
        &["adapter", "kitty", "focus"][..],
        &["adapter", "dwm", "place"],
    ] {
        let output = world.command(words).stdin("{\"schema_version\": 1}").run();
        let _ = output.failed().error_says("stdin holds no input");
    }
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn a_kitty_answers_on_a_path_and_on_an_abstract_socket() {
    let world = World::new();
    let desktop = desktop_of(&world);
    let list = || world.command(&["adapter", "kitty", "list"]);
    let path = world.path("~/kitty-1");
    let name = SocketAddr::from_abstract_name(path.as_os_str().as_bytes()).unwrap();
    for socket in [
        UnixListener::bind(&path).unwrap(),
        UnixListener::bind_addr(&name).unwrap(),
    ] {
        let kitty = Kitty::start(&desktop, Some(&socket));
        let window = format!("{}:7", kitty.0.id());
        let output = std::thread::scope(|scope| {
            scope.spawn(|| answer_once(&socket));
            let _end = LastCaller(&socket);
            list().env("DISPLAY", &desktop).run()
        });
        let output = output.ok();
        assert_eq!(output.json()["windows"][0]["window"], window, "{output}");
    }
}

// VERIFIES places:profile-adds-a-terminal
#[test]
fn the_advice_for_the_socket_of_kitty_names_a_private_path() {
    let world = World::new();
    let desktop = desktop_of(&world);
    let _kitty = Kitty::start(&desktop, None);
    let list = world.command(&["adapter", "kitty", "list"]);
    let output = list.env("DISPLAY", &desktop).run().failed();
    let _ = output
        .error_says("listen_on unix:${XDG_RUNTIME_DIR}/kitty-{kitty_pid}")
        .never_says("unix:@");
}
