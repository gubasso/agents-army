//! The files with the start of each new tab. A command line shows each value of an
//! environment to every user, so a private file carries it. Each file waits for one tab,
//! which takes it one time.

use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tempfile::TempPath;

use super::environment::Variables;
use super::{action, files, folders, json, process};

/// The most bytes of a file. The arguments and the environment of a program have a lower
/// limit.
const LARGEST: u64 = 16 * 1024 * 1024;

/// How long a start waits for its tab.
const LONGEST: Duration = Duration::from_mins(10);

/// The random letters and digits in the name of a file. No name comes back.
const NAME: usize = 24;

const NOTHING_WAITS: &str = "no start of a tab waits there";

/// The words of the command that a tab runs, before its file.
const WORDS: [&str; 2] = ["adapter", "start"];

/// The option of this command in a tab of kitty.
const IN_KITTY: &str = "--in-kitty";

/// What a new tab becomes.
#[derive(Debug, Serialize, Deserialize)]
pub struct Content {
    pub command: Vec<String>,
    pub dir: String,
    pub env: Variables,
}

/// The file itself. A copy of it at another place holds the wrong name.
#[derive(Serialize, Deserialize)]
struct Written<T> {
    file: String,
    #[serde(flatten)]
    content: T,
}

/// A file that waits for its tab. It goes away with this value, unless a tab can take it.
#[derive(Debug)]
pub struct Prepared {
    file: TempPath,
}

impl Prepared {
    pub fn write(content: &Content) -> io::Result<Self> {
        let folder = folder().ok_or_else(|| io::Error::other("`XDG_RUNTIME_DIR` is not set"))?;
        files::close_folder(&folder)?;
        remove_the_late();
        // A tab can run its command long after its opening failed. A name that comes back
        // gives such a tab the start of another one.
        let mut name = tempfile::Builder::new();
        let mut file = name.prefix("").rand_bytes(NAME).tempfile_in(&folder)?;
        let name = file.path().file_name().unwrap_or_default();
        let written = Written {
            file: name.to_string_lossy().into_owned(),
            content,
        };
        file.write_all(&serde_json::to_vec(&written)?)?;
        let file = file.into_temp_path();
        Ok(Self { file })
    }

    /// The command that the tab runs.
    pub fn command(&self) -> io::Result<Vec<String>> {
        let text = |path: &Path| {
            let text = path.to_str().map(str::to_owned);
            text.ok_or_else(|| io::Error::other("a path of the start is no UTF-8"))
        };
        let mut command = vec![text(&action::own_file()?)?];
        command.extend(WORDS.map(str::to_owned));
        command.push(text(&self.file)?);
        Ok(command)
    }

    /// The tab is there, and takes the file.
    pub fn leave(mut self) {
        self.file.disable_cleanup(true);
    }
}

fn folder() -> Option<PathBuf> {
    Some(folders::runtime()?.join("starts"))
}

/// The same command for a tab of kitty, or `None` where it is another command.
pub fn for_kitty(command: &[String]) -> Option<Vec<String>> {
    let own = action::own_file().ok()?;
    let [program, words @ .., file] = command else {
        return None;
    };
    if Path::new(program) != own || words != WORDS {
        return None;
    }
    let mut command = vec![program.clone()];
    command.extend(WORDS.map(str::to_owned));
    command.extend([IN_KITTY.to_owned(), file.clone()]);
    Some(command)
}

/// Take a start that waits, and become its program. It returns only after an error.
pub fn become_the_program(file: &Path, in_kitty: bool) -> String {
    let mut content = match take(file) {
        Ok(content) => content,
        Err(why) => return why,
    };
    // A terminal adds what describes it to the environment that it got. kitty starts a
    // program with its own environment, so there only these names describe the tab.
    for (name, value) in std::env::vars_os() {
        let (Ok(name), Ok(value)) = (name.into_string(), value.into_string()) else {
            continue;
        };
        let is_of_kitty =
            name.starts_with("KITTY_") || matches!(name.as_str(), "TERMINFO" | "WINDOWID");
        if is_of_kitty {
            content.env.insert(name, value);
        } else if !in_kitty {
            content.env.entry(name).or_insert(value);
        }
    }
    let error = process::become_program(&content.command, &content.env, Path::new(&content.dir));
    let program = content.command.first().map_or("", String::as_str);
    format!("`{program}` does not start: {error}")
}

/// Take the file of a start that waits. Only one caller gets it, and the file is gone
/// then. Each other file stays closed and stays where it is, whatever the path says.
fn take(path: &Path) -> Result<Content, String> {
    let nothing = || NOTHING_WAITS.to_owned();
    let failed = |error: io::Error| format!("the start of the tab cannot be taken: {error}");
    let own = folder().ok_or("`XDG_RUNTIME_DIR` is not set")?;
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(nothing());
    };
    let own = files::open_the_name(&own).ok().flatten();
    let own = own.ok_or_else(nothing)?;
    let same = |one: &fs::Metadata, other: &fs::Metadata| {
        (one.dev(), one.ino()) == (other.dev(), other.ino())
    };
    let folder = fs::metadata(folder).map_err(|_| nothing())?;
    if !same(&own.metadata().map_err(failed)?, &folder) {
        return Err(nothing());
    }
    let path = files::path_of(&own).join(name);
    // This opens the name and not what it holds, so no link and no pipe counts.
    let found = files::open_the_name(&path).ok().flatten();
    let found = found.ok_or_else(nothing)?;
    // A file with a second name can belong to another place.
    let data = found.metadata().map_err(failed)?;
    if !data.is_file() || data.nlink() != 1 {
        return Err(nothing());
    }
    let file = File::open(files::path_of(&found)).map_err(failed)?;
    let mut text = Vec::new();
    let read = (&file).take(LARGEST).read_to_end(&mut text);
    read.map_err(failed)?;
    let written = serde_json::from_slice::<Written<Content>>(&text).map_err(|error| {
        let why = json::mistake(&text, &error);
        format!("the start of the tab cannot be read: {why}")
    })?;
    if name.to_str() != Some(&written.file) {
        return Err(nothing());
    }
    let is_late = is_late(&data);
    // Only one caller can remove it, and the service can do so at each moment.
    fs::remove_file(&path).map_err(|error| {
        if files::is_nothing(&error) {
            nothing()
        } else {
            failed(error)
        }
    })?;
    if is_late {
        return Err(nothing());
    }
    Ok(written.content)
}

fn is_late(file: &fs::Metadata) -> bool {
    let age = file.modified().ok().and_then(|time| time.elapsed().ok());
    age.is_some_and(|age| age > LONGEST)
}

/// Remove each file of an earlier start, at the start of the service.
pub fn remove_each() {
    remove(|_| true);
}

/// Remove each file whose tab did not come in time.
pub fn remove_the_late() {
    remove(is_late);
}

fn remove(goes: impl Fn(&fs::Metadata) -> bool) {
    let Some(folder) = folder() else {
        return;
    };
    // A link in the place of the folder leads to the files of somebody else.
    let Ok(Some(folder)) = files::open_the_name(&folder) else {
        return;
    };
    if !folder.metadata().is_ok_and(|data| data.is_dir()) {
        return;
    }
    let folder = files::path_of(&folder);
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        // It can go away between the two steps.
        if !entry.metadata().is_ok_and(|data| goes(&data)) {
            continue;
        }
        if let Err(error) = files::remove_if_any(&folder.join(entry.file_name())) {
            tracing::warn!("the start of a tab stays: {error}");
        }
    }
}
