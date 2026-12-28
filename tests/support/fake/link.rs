//! The connection of a fake program to its test.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;

use crate::protocol::{Hello, Plan, Role, ToFake, ToWorld};

/// The half that sends. Each thread can hold a copy.
#[derive(Clone)]
pub struct Sender(Arc<Mutex<UnixStream>>);

impl Sender {
    pub fn send(&self, message: &ToWorld) -> io::Result<()> {
        let mut line = serde_json::to_string(message)?;
        line.push('\n');
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_all(line.as_bytes())
    }

    pub fn done(&self, id: u64, result: Value) -> io::Result<()> {
        self.send(&ToWorld::Done { id, result })
    }
}

/// The half that receives.
pub struct Receiver(BufReader<UnixStream>);

impl Receiver {
    /// The next message, or nothing when the test ended.
    pub fn next(&mut self) -> io::Result<Option<ToFake>> {
        let mut line = String::new();
        if self.0.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(serde_json::from_str(&line)?))
    }
}

/// Tell the test that this program started, and get its plan.
pub fn connect(
    root: &Path,
    role: Role,
    name: &str,
    argv: &[String],
) -> io::Result<(Sender, Receiver, Plan)> {
    let stream = UnixStream::connect(root.join("world.sock"))
        .map_err(|error| io::Error::other(format!("{name}: no test listens: {error}")))?;
    let sender = Sender(Arc::new(Mutex::new(stream.try_clone()?)));
    let mut receiver = Receiver(BufReader::new(stream));
    sender.send(&ToWorld::Hello(Box::new(Hello {
        role,
        name: name.to_owned(),
        pid: i32::try_from(std::process::id()).map_err(io::Error::other)?,
        argv: argv.to_vec(),
        env: std::env::vars_os()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect(),
        dir: std::env::current_dir()?,
    })))?;
    match receiver.next()? {
        Some(ToFake::Welcome(plan)) => Ok((sender, receiver, plan)),
        other => Err(io::Error::other(format!("no welcome, but {other:?}"))),
    }
}
