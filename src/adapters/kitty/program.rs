//! The start of one kitty process for one session.

use std::fs::File;
use std::io::{Read as _, Seek as _};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustix::process::{Pid, Signal, kill_process_group};

use super::Answer;
use super::remote::{self, Instance};
use super::start::Start;
use crate::adapters::ewmh::Display;
use crate::adapters::terminal::Open;
use crate::adapters::{files, process};

/// How long kitty has for its first window.
const TO_START: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(20);

/// The variables of a soldier. A tab that the user opens beside it belongs to none.
const OF_A_SOLDIER: &str = "AGENTS_ARMY_";

/// The variables that lead to the desktop and to the sockets.
const OF_THE_DESKTOP: [&str; 4] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_RUNTIME_DIR",
];

/// A new kitty process. It ends with this value, unless the caller leaves it.
pub struct Program {
    pub instance: Instance,
    child: Child,
    errors: File,
    is_left: bool,
    /// The start of each program in it. No tab comes after the end of kitty, so each file
    /// goes away with it.
    starts: Vec<Start>,
}

/// The file of kitty, where it can open a window here. A window system that hangs holds
/// this look until the caller ends the action. An error of its own would say that kitty
/// cannot run here, and then another terminal would take its place.
pub fn kitty() -> Answer<PathBuf> {
    let path = std::env::var("PATH").unwrap_or_default();
    let file = process::find_program("kitty", &path).ok_or("the program `kitty` is missing")?;
    if waits_on_wayland() || Display::connect().is_ok() {
        Ok(file)
    } else {
        Err("no window system runs here, as `WAYLAND_DISPLAY` and `DISPLAY` name it".to_owned())
    }
}

fn waits_on_wayland() -> bool {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    set("WAYLAND_DISPLAY").is_some_and(|name| {
        // The name can be a full path, which takes the place of the folder.
        let folder = set("XDG_RUNTIME_DIR").unwrap_or_default();
        UnixStream::connect(Path::new(&folder).join(name)).is_ok()
    })
}

impl Program {
    /// Start kitty with the program of its first tab.
    pub fn start(input: &Open, first: Start) -> Answer<Self> {
        // The `PATH` of the new tab can lack it.
        let kitty = kitty()?;
        let failed = |error: std::io::Error| format!("kitty cannot start: {error}");
        let folder = remote::folder()?;
        files::create_folder(&folder).map_err(failed)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |time| time.as_millis());
        // No other session ever has this name, also after its end. The address of a socket
        // has room for about a hundred bytes.
        let name = format!("agents-army-{:x}-{now:x}", std::process::id());
        let socket = folder.join(&name);
        let mut address = std::ffi::OsString::from("unix:");
        address.push(&socket);
        let errors = tempfile::tempfile_in(&folder).map_err(failed)?;
        let env = input.env.iter();
        let env = env.filter(|(name, _)| !name.starts_with(OF_A_SOLDIER));
        let here = OF_THE_DESKTOP.map(|name| Some((name, std::env::var_os(name)?)));
        let child = Command::new(kitty)
            // The startup session of the user has tabs of its own.
            .args(["--session", "none"])
            .args(["--override", "allow_remote_control=socket-only"])
            .arg("--listen-on")
            .arg(address)
            .args(&first.command)
            .current_dir(&input.dir)
            .env_clear()
            .envs(env)
            .envs(here.into_iter().flatten())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(errors.try_clone().map_err(failed)?)
            // The end of this value ends the whole group.
            .process_group(0)
            .spawn();
        Ok(Self {
            instance: Instance::at(name, socket),
            child: child.map_err(failed)?,
            errors,
            is_left: false,
            starts: vec![first],
        })
    }

    /// Wait for the first window, and give the id of its pane.
    pub fn first_pane(&mut self) -> Answer<u64> {
        let end = Instant::now() + TO_START;
        loop {
            let windows = self.instance.windows();
            let pane = windows.as_ref().ok().and_then(|windows| {
                let tab = windows.first()?.tabs.first()?;
                Some(tab.windows.first()?.id)
            });
            if let Some(pane) = pane {
                return Ok(pane);
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                return Err(format!(
                    "kitty ended at once with {status}. {}",
                    self.cause()
                ));
            }
            if Instant::now() > end {
                let seconds = TO_START.as_secs();
                let why = windows.err().unwrap_or_default();
                let cause = self.cause();
                return Err(format!(
                    "kitty showed no window in {seconds} seconds: {why}. {cause}"
                ));
            }
            sleep(PAUSE);
        }
    }

    fn cause(&mut self) -> String {
        let mut text = Vec::new();
        let _ = self.errors.rewind();
        let _ = self.errors.read_to_end(&mut text);
        String::from_utf8_lossy(&text).trim().to_owned()
    }

    /// Keep the start of one more program in this kitty.
    pub fn keep(&mut self, start: Start) {
        self.starts.push(start);
    }

    /// kitty goes on after the action.
    pub fn leave(mut self) -> Instance {
        self.is_left = true;
        self.starts.drain(..).for_each(Start::leave);
        self.instance.clone()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        if self.is_left {
            return;
        }
        let group = i32::try_from(self.child.id()).ok().and_then(Pid::from_raw);
        if let Some(group) = group {
            let _ = kill_process_group(group, Signal::KILL);
        }
        let _ = self.child.wait();
        let _ = files::remove_if_any(self.instance.socket());
    }
}
