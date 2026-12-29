//! The start of a program in a tab with exactly the environment that it needs.
//! kitty gives its own environment to a program, and a command line shows each
//! value to every user. So a private file carries both.

use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Answer;
use crate::adapters::environment::Variables;
use crate::adapters::terminal::Open;
use crate::adapters::{action, files, folders, json, process};

/// The most bytes of the file. The arguments and the environment of a program
/// have a lower limit.
const LARGEST: u64 = 16 * 1024 * 1024;

/// The file for the program in a new tab. It goes away with this value, unless
/// the program takes it.
pub struct Start {
    file: PathBuf,
    own: PathBuf,
    is_taken: bool,
}

#[derive(Serialize, Deserialize)]
struct Content {
    command: Vec<String>,
    dir: String,
    env: Variables,
}

impl Start {
    pub fn write(command: &[String], input: &Open) -> Answer<Self> {
        let failed = |error: io::Error| format!("the start of the tab cannot be written: {error}");
        let folder = folders::runtime().ok_or("`XDG_RUNTIME_DIR` is not set")?;
        let folder = folder.join("starts");
        files::create_folder(&folder).map_err(failed)?;
        let content = Content {
            command: command.to_vec(),
            dir: input.dir.clone(),
            env: input.env.clone(),
        };
        let content = serde_json::to_vec(&content).map_err(|error| failed(error.into()))?;
        let own = action::own_file().map_err(failed)?;
        let (file, mut stream) = new_file(&folder).map_err(failed)?;
        let start = Self {
            file,
            own,
            is_taken: false,
        };
        stream.write_all(&content).map_err(failed)?;
        Ok(start)
    }

    /// The command that kitty starts.
    pub fn command(&self) -> [&Path; 5] {
        let words = ["adapter", "kitty", "start"].map(Path::new);
        [&self.own, words[0], words[1], words[2], &self.file]
    }

    /// kitty started the program, which removes the file.
    pub fn leave(mut self) {
        self.is_taken = true;
    }
}

impl Drop for Start {
    fn drop(&mut self) {
        if !self.is_taken {
            let _ = files::remove_if_any(&self.file);
        }
    }
}

fn new_file(folder: &Path) -> io::Result<(PathBuf, std::fs::File)> {
    let mut number = 0;
    loop {
        let file = folder.join(format!("{}-{number}", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        let opened = options.write(true).create_new(true).mode(0o600).open(&file);
        match opened {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            opened => return Ok((file, opened?)),
        }
    }
}

/// Take a file, and become its program. It returns only after an error.
pub fn become_the_program(file: &Path) -> String {
    let content = files::read(file, LARGEST);
    let _ = files::remove_if_any(file);
    let content = match content {
        Ok(Some(content)) => {
            let read = serde_json::from_slice::<Content>(&content);
            read.map_err(|error| json::mistake(&content, &error))
        }
        Ok(None) => return "the start of the tab is gone".to_owned(),
        Err(error) => return format!("the start of the tab cannot be read: {error}"),
    };
    let mut content = match content {
        Ok(content) => content,
        Err(why) => return format!("the start of the tab cannot be read: {why}"),
    };
    // They describe the pane.
    for (name, value) in std::env::vars() {
        if name.starts_with("KITTY_") || matches!(name.as_str(), "TERMINFO" | "WINDOWID") {
            content.env.insert(name, value);
        }
    }
    let error = process::become_program(&content.command, &content.env, Path::new(&content.dir));
    let program = content.command.first().map_or("", String::as_str);
    format!("`{program}` does not start: {error}")
}
