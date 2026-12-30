//! The remote control of kitty: one JSON object to its socket, and one back.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::FileTypeExt as _;
use std::path::{Path, PathBuf};
use std::thread::{self, ScopedJoinHandle};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde_json::{Value, json};

use super::Answer;
use crate::adapters::json::mistake;
use crate::adapters::socket::{connect_now, connect_until, has_a_listener};

/// The lowest version of kitty that knows each command of this file.
const VERSION: [u32; 3] = [0, 42, 0];

const START: &[u8] = b"\x1bP@kitty-cmd";
const END: &[u8] = b"\x1b\\";

/// How long a search waits for one socket. The remote control answers at once.
const LIMIT_OF_A_LOOK: Duration = Duration::from_secs(1);

const LIMIT: Duration = Duration::from_secs(8);

/// The most bytes of an answer.
const LARGEST: u64 = 16 * 1024 * 1024;

/// One kitty process, by its socket.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instance {
    /// The name of the socket in its folder, which no other instance has.
    name: String,
    socket: PathBuf,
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

/// What the sockets in the folder tell.
pub struct Found {
    /// Each instance that answers, from the oldest to the newest.
    pub all: Vec<(Instance, Vec<OsWindow>)>,
    /// Whether each program that listens gave an answer.
    pub is_complete: bool,
}

/// The folder with the socket of each instance.
pub fn folder() -> Answer<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|folder| !folder.is_empty());
    let runtime = runtime.ok_or("`XDG_RUNTIME_DIR` is not set")?;
    Ok(Path::new(&runtime).join("kitty"))
}

/// Ask each socket in the folder.
pub fn all() -> Answer<Found> {
    let mut sockets = sockets_in(&folder()?)?;
    sockets.sort();
    let answers: Vec<_> = thread::scope(|scope| {
        #[expect(clippy::needless_collect, reason = "all looks start at once")]
        let looks: Vec<_> = sockets
            .into_iter()
            .map(|(_, instance)| scope.spawn(|| ask_for_the_windows(instance)))
            .collect();
        looks.into_iter().map(ScopedJoinHandle::join).collect()
    });
    let mut found = Found {
        all: Vec::new(),
        is_complete: true,
    };
    for answer in answers {
        match answer {
            Ok(Look::Windows(instance, windows)) => found.all.push((instance, windows)),
            Ok(Look::Nobody) => {}
            Ok(Look::Silent) | Err(_) => found.is_complete = false,
        }
    }
    Ok(found)
}

/// Each socket in the folder, with the time when its program made it.
fn sockets_in(folder: &Path) -> Answer<Vec<(SystemTime, Instance)>> {
    let failed = |error: io::Error| format!("`{}` cannot be read: {error}", folder.display());
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.map_err(failed)?,
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(failed)?;
        // A socket can go away during the look.
        let Ok(data) = entry.metadata() else {
            continue;
        };
        let (Ok(made), Ok(name)) = (data.modified(), entry.file_name().into_string()) else {
            continue;
        };
        if data.file_type().is_socket() {
            let socket = entry.path();
            found.push((made, Instance { name, socket }));
        }
    }
    Ok(found)
}

/// What one socket tells.
enum Look {
    Windows(Instance, Vec<OsWindow>),
    /// No program listens there any more.
    Nobody,
    Silent,
}

fn ask_for_the_windows(instance: Instance) -> Look {
    let has_ended = |error: &io::Error| {
        matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        )
    };
    if connect_now(&instance.socket).is_err_and(|error| has_ended(&error)) {
        return Look::Nobody;
    }
    let windows = instance.look(LIMIT_OF_A_LOOK);
    windows.map_or(Look::Silent, |windows| Look::Windows(instance, windows))
}

/// The instance that has a window or a tab, by the id that [`Instance::id_of`] gave.
pub fn of_the_id(id: &str) -> Answer<(Instance, &str)> {
    let parts = id.rsplit_once(':');
    // The name is one file in the folder.
    let parts = parts.filter(|(name, _)| !name.is_empty() && !name.contains('/'));
    let (name, number) = parts.ok_or_else(|| gone(id))?;
    let instance = Instance {
        name: name.to_owned(),
        socket: folder()?.join(name),
    };
    Ok((instance, number))
}

fn gone(window: &str) -> String {
    format!("kitty has no window `{window}`")
}

impl Instance {
    pub const fn at(name: String, socket: PathBuf) -> Self {
        Self { name, socket }
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The id of a window or a tab, which no other instance gives.
    pub fn id_of(&self, number: u64) -> String {
        format!("{}:{number}", self.name)
    }

    pub fn windows(&self) -> Answer<Vec<OsWindow>> {
        self.look(LIMIT)
    }

    pub fn window(&self, id: &str) -> Answer<OsWindow> {
        let mut all = self.windows()?.into_iter();
        let own = all.find(|window| self.id_of(window.id) == id);
        own.ok_or_else(|| gone(id))
    }

    fn look(&self, limit: Duration) -> Answer<Vec<OsWindow>> {
        let answer = self.ask("ls", json!({}), limit)?;
        let text = answer.as_str().ok_or("kitty gave no list")?;
        let windows = serde_json::from_str::<Vec<OsWindow>>(text);
        let mut windows = windows.map_err(|error| {
            let why = mistake(text.as_bytes(), &error);
            format!("the list of kitty cannot be read: {why}")
        })?;
        windows.sort_by_key(|window| window.id);
        Ok(windows)
    }

    /// Whether no program listens any more.
    pub fn is_gone(&self) -> bool {
        !has_a_listener(&self.socket)
    }

    pub fn call(&self, command: &str, input: Value) -> Answer<Value> {
        self.ask(command, input, LIMIT)
    }

    /// Start a program, and give the id of its pane.
    pub fn launch(&self, input: Value) -> Answer<u64> {
        let answer = self.call("launch", input)?;
        let id = answer.as_u64().or_else(|| answer.as_str()?.parse().ok());
        id.ok_or_else(|| "kitty gave no id for the new tab".to_owned())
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
        let reply = reply.map_err(|error| {
            let why = mistake(&answer, &error);
            format!("the answer of kitty cannot be read: {why}")
        })?;
        if reply.ok {
            Ok(reply.data)
        } else {
            Err(format!("kitty refused `{command}`: {}", reply.error))
        }
    }

    fn send(&self, text: &str, limit: Duration) -> io::Result<Vec<u8>> {
        let end = Instant::now() + limit;
        // Each part gets the rest of the time, so a slow answer has no more than the limit.
        let rest = || {
            let rest = end.saturating_duration_since(Instant::now());
            let has_ended = rest.is_zero();
            (!has_ended).then_some(rest).ok_or(io::ErrorKind::TimedOut)
        };
        let mut stream = connect_until(&self.socket, end)?;
        stream.set_write_timeout(Some(rest()?))?;
        stream.write_all(&[START, text.as_bytes(), END].concat())?;
        let mut answer = Vec::new();
        let mut part = vec![0; 65536];
        let mut stream = stream.take(LARGEST);
        while !answer.ends_with(END) {
            stream.get_ref().set_read_timeout(Some(rest()?))?;
            match stream.read(&mut part)? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                size => answer.extend_from_slice(&part[..size]),
            }
        }
        let answer = answer.strip_prefix(START).unwrap_or(&answer);
        Ok(answer.strip_suffix(END).unwrap_or(answer).to_vec())
    }
}
