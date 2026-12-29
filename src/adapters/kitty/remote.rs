//! The remote control of kitty: one JSON object to its socket, and one back.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{self, Read as _, Write as _};
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Answer, HERE, display};
use crate::adapters::processes::{self, Process, Processes};

/// The lowest version of kitty that knows each command of this file.
const VERSION: [u32; 3] = [0, 42, 0];

const START: &[u8] = b"\x1bP@kitty-cmd";
const END: &[u8] = b"\x1b\\";

/// How long a search waits for one socket. The remote control answers at once.
const LIMIT_OF_A_LOOK: Duration = Duration::from_secs(1);

const LIMIT: Duration = Duration::from_secs(8);

/// The most bytes of an answer.
const LARGEST: u64 = 16 * 1024 * 1024;

/// The socket of `--single-instance`, which knows no remote control.
const OF_ONE_INSTANCE: &[u8] = b"\0kitty-ipc-";

/// One kitty process with its socket.
#[derive(Debug)]
pub struct Instance {
    pid: u32,
    address: SocketAddr,
}

#[derive(Debug, Deserialize)]
pub struct OsWindow {
    pub id: u64,
    pub platform_window_id: Option<u64>,
    pub tabs: Vec<Tab>,
}

#[derive(Debug, Deserialize)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    pub is_active: bool,
    pub windows: Vec<Pane>,
}

/// What kitty calls a window: one part of a tab.
#[derive(Debug, Deserialize)]
pub struct Pane {
    pub id: u64,
    pub pid: u32,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub user_vars: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Reply {
    ok: bool,
    #[serde(default)]
    data: Value,
    #[serde(default)]
    error: String,
}

/// Each instance on this desktop that answers, from the oldest to the newest.
pub fn all(processes: &Processes) -> Answer<Vec<(Instance, Vec<OsWindow>)>> {
    if HERE.is_empty() {
        return Err(
            "no desktop is here, because `DISPLAY` and `WAYLAND_DISPLAY` are not set".to_owned(),
        );
    }
    let own: Vec<&Process> = processes.all().filter(|one| is_kitty(one)).collect();
    if own.is_empty() {
        return Err("no kitty runs on this desktop".to_owned());
    }
    let mut found: Vec<_> = thread::scope(|scope| {
        #[expect(clippy::needless_collect, reason = "all looks start at once")]
        let looks: Vec<_> = own
            .iter()
            .map(|one| scope.spawn(|| Some((one.started, answering(one.pid)?))))
            .collect();
        let looks = looks.into_iter().filter_map(|look| look.join().ok()?);
        looks.collect()
    });
    found.sort_by_key(|(started, (instance, _))| (*started, instance.pid));
    if found.is_empty() {
        return Err(
            "no kitty takes a command. Write `allow_remote_control socket-only` and \
                    `listen_on unix:${XDG_RUNTIME_DIR}/kitty-{kitty_pid}` into `kitty.conf`, \
                    and start kitty again. Only your own user reaches a socket in that folder"
                .to_owned(),
        );
    }
    Ok(found.into_iter().map(|(_, instance)| instance).collect())
}

fn is_kitty(process: &Process) -> bool {
    let is_here = |(name, value): &(&str, String)| {
        let own = processes::variable(process.pid, name);
        own.is_some_and(|own| display(&own) == display(value))
    };
    processes::is_named(process, "kitty") && HERE.iter().any(is_here)
}

/// The instance of a process with its windows, where one socket answers.
fn answering(pid: u32) -> Option<(Instance, Vec<OsWindow>)> {
    let addresses = processes::sockets(pid).into_iter();
    let mut addresses = addresses.filter(|address| !address.starts_with(OF_ONE_INSTANCE));
    addresses.find_map(|address| {
        let address = address.strip_prefix(b"\0").map_or_else(
            || SocketAddr::from_pathname(OsStr::from_bytes(&address)),
            SocketAddr::from_abstract_name,
        );
        let address = address.ok()?;
        let instance = Instance { pid, address };
        let windows = instance.look(LIMIT_OF_A_LOOK).ok()?;
        Some((instance, windows))
    })
}

/// The instance that has a window.
pub fn of_a_window(window: &str) -> Answer<Instance> {
    let gone = || format!("kitty has no window `{window}`");
    let (pid, _) = window.split_once(':').ok_or_else(gone)?;
    let process = pid
        .parse()
        .ok()
        .and_then(|pid| Processes::look().get(pid).cloned());
    let process = process.filter(is_kitty).ok_or_else(gone)?;
    let answers = answering(process.pid);
    answers.map(|(instance, _)| instance).ok_or_else(gone)
}

/// The instance around this process, or else the oldest one.
pub fn for_a_new_window() -> Answer<Instance> {
    let around = std::env::var("KITTY_PID")
        .ok()
        .and_then(|pid| pid.parse().ok());
    let mut all = all(&Processes::look())?;
    let place = all.iter().position(|(one, _)| Some(one.pid) == around);
    Ok(all.swap_remove(place.unwrap_or(0)).0)
}

impl Instance {
    /// The id of a window that no other instance has.
    pub fn id_of(&self, window: u64) -> String {
        format!("{}:{window}", self.pid)
    }

    pub fn windows(&self) -> Answer<Vec<OsWindow>> {
        self.look(LIMIT)
    }

    pub fn window(&self, id: &str) -> Answer<OsWindow> {
        let mut all = self.windows()?.into_iter();
        let own = all.find(|window| self.id_of(window.id) == id);
        own.ok_or_else(|| format!("kitty has no window `{id}`"))
    }

    fn look(&self, limit: Duration) -> Answer<Vec<OsWindow>> {
        let answer = self.ask("ls", json!({}), limit)?;
        let text = answer.as_str().ok_or("kitty gave no list")?;
        let windows = serde_json::from_str::<Vec<OsWindow>>(text);
        let mut windows =
            windows.map_err(|error| format!("the list of kitty cannot be read: {error}"))?;
        windows.sort_by_key(|window| window.id);
        Ok(windows)
    }

    pub fn call(&self, command: &str, input: Value) -> Answer<Value> {
        self.ask(command, input, LIMIT)
    }

    /// Start a program, and give the id of its pane.
    pub fn launch(&self, input: Value) -> Answer<u64> {
        let answer = self.call("launch", input)?;
        let id = answer.as_u64().or_else(|| answer.as_str()?.parse().ok());
        id.ok_or_else(|| format!("kitty gave no id for the new tab: {answer}"))
    }

    /// Run an action of kitty on the tab with this pane.
    pub fn act_on(&self, action: &str, pane: u64) -> Answer<()> {
        let input = json!({ "action": action, "match_window": format!("id:{pane}") });
        self.call("action", input).map(drop)
    }

    #[expect(clippy::needless_pass_by_value, reason = "the callers build the value")]
    fn ask(&self, command: &str, input: Value, limit: Duration) -> Answer<Value> {
        let what = json!({ "cmd": command, "version": VERSION, "payload": input });
        let answer = self.send(&what.to_string(), limit);
        let answer = answer.map_err(|error| format!("kitty does not answer: {error}"))?;
        let reply = serde_json::from_slice::<Reply>(&answer);
        let reply =
            reply.map_err(|error| format!("the answer of kitty cannot be read: {error}"))?;
        if reply.ok {
            Ok(reply.data)
        } else {
            Err(format!("kitty refused `{command}`: {}", reply.error))
        }
    }

    fn send(&self, text: &str, limit: Duration) -> io::Result<Vec<u8>> {
        let mut stream = UnixStream::connect_addr(&self.address)?;
        stream.set_read_timeout(Some(limit))?;
        stream.set_write_timeout(Some(limit))?;
        stream.write_all(&[START, text.as_bytes(), END].concat())?;
        let mut answer = Vec::new();
        let mut part = vec![0; 65536];
        let mut stream = stream.take(LARGEST);
        while !answer.ends_with(END) {
            match stream.read(&mut part)? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                size => answer.extend_from_slice(&part[..size]),
            }
        }
        let answer = answer.strip_prefix(START).unwrap_or(&answer);
        Ok(answer.strip_suffix(END).unwrap_or(answer).to_vec())
    }
}
