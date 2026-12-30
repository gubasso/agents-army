//! What the service knows about itself, and the files of the state that nobody can
//! read. No look changes a file.

use std::fs;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;

use super::items::{self, NewVersion};
use super::messages::WITHOUT_A_NUMBER;
use super::numbers::Numbers;
use super::open::{REMEMBERED, Remembered};
use super::records::counter;
use super::sessions::{FOLDER as SESSIONS, failed};
use super::{Service, failures, owners_by_hand, runs_by_hand, seen, tasks, waits};
use crate::adapters::folders::{Folders, SCRATCH};
use crate::adapters::history::History as Versions;
use crate::adapters::{files, state};
use crate::config::{Configuration, Context, place};
use crate::domain::id::number_in_the_record;
use crate::domain::message::Message;
use crate::domain::owner_by_hand::Owner;
use crate::domain::question::Question;
use crate::domain::session::Session;
use crate::domain::task::history::History;
use crate::domain::task::read::read;
use crate::domain::task::restart::Moments;
use crate::protocol::{Answer, Damaged, Health, Reply, StateFiles, Unknown};

/// What only the running service can tell.
pub fn tell(service: &Service) -> Answer {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The service was not checked.", &error))?;
    let closed = sessions.iter().filter(|one| !service.sessions.is_open(one));
    Ok(Reply::Health(Health {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        closed: closed.map(|one| one.name.to_string()).collect(),
        notifies: notifies(&service.folders),
        lost: numbers_of(service)
            .into_iter()
            .filter_map(|numbers| numbers.lost(service))
            .collect(),
    }))
}

/// The numbers of each letter of an id.
pub const fn numbers_of(service: &Service) -> [&Numbers; 3] {
    [
        &service.questions.numbers,
        service.messages.numbers(),
        &service.waits.numbers,
    ]
}

/// Whether the user wants notifications, or the mistake that hides it.
pub fn notifies(folders: &Folders) -> Result<bool, String> {
    let key = ["inbox", "notify"];
    let own = Configuration::load(folders, &Context::General).map_err(|error| error.to_string())?;
    own.mistake_of(&key)
        .map_or_else(|| Ok(own.is_on(&key)), Err)
}

/// Each damaged file of the state. No text of a file is in the result.
pub async fn look_at_the_files(folders: &Folders) -> StateFiles {
    let mut look = Look {
        root: &folders.state,
        found: StateFiles::default(),
    };
    for journal in state::damaged_journals(&folders.state) {
        look.report(&journal, None);
    }
    look.log(&folders.log_file());
    look.value::<seen::Kept>(Path::new(seen::FILE));
    look.value::<Vec<Owner>>(Path::new(owners_by_hand::FILE));
    look.value::<runs_by_hand::Kept>(Path::new(runs_by_hand::FILE));
    look.value::<failures::Kept>(Path::new(failures::FILE));
    look.value::<Vec<Remembered>>(Path::new(REMEMBERED));
    look.records::<Message>("messages");
    look.records::<Question>("questions");
    look.records::<NewVersion>("item-versions");
    look.records::<Message>(WITHOUT_A_NUMBER);
    for folder in ["item-versions", WITHOUT_A_NUMBER] {
        look.counter(&counter(folder));
    }
    for folder in ["messages", "questions", waits::FOLDER] {
        look.last_number(&counter(folder));
    }
    look.sessions();
    let _ = look.names(Path::new(SCRATCH));
    look.items().await;
    look.found
}

struct Look<'a> {
    root: &'a Path,
    found: StateFiles,
}

impl Look<'_> {
    fn report(&mut self, file: &Path, line: Option<usize>) {
        self.found.damaged.push(Damaged {
            place: place(&file.display().to_string(), line),
            owner: None,
        });
    }

    /// The value in a file, where one is there that can be read.
    fn value<T: DeserializeOwned>(&mut self, file: &Path) -> Option<T> {
        let file = self.root.join(file);
        match files::read(&file, u64::MAX) {
            Ok(text) => match serde_json::from_slice(&text?) {
                Ok(value) => return Some(value),
                Err(error) => self.report(&file, Some(error.line().max(1))),
            },
            // The place of its folder has its own report.
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => {}
            Err(_) => self.report(&file, None),
        }
        None
    }

    /// The names in a folder of the state, in their order.
    fn names(&mut self, folder: &Path) -> Vec<String> {
        let folder = self.root.join(folder);
        let read = || -> io::Result<Vec<String>> {
            let mut names = Vec::new();
            for entry in fs::read_dir(&folder)? {
                names.extend(entry?.file_name().into_string().ok());
            }
            names.sort();
            Ok(names)
        };
        read().unwrap_or_else(|error| {
            // Another thing in the place of the folder is no missing one.
            if error.kind() != io::ErrorKind::NotFound {
                self.report(&folder, None);
            }
            Vec::new()
        })
    }

    fn records<T: DeserializeOwned>(&mut self, folder: &str) {
        for name in self.names(Path::new(folder)) {
            let number = name.strip_suffix(".json").map(str::parse::<u64>);
            if matches!(number, Some(Ok(_))) {
                let _ = self.value::<T>(&Path::new(folder).join(name));
            }
        }
    }

    /// The last number of records that no id names. A damaged one stays.
    fn counter(&mut self, record: &str) {
        let file = self.root.join(record);
        match files::read(&file, u64::MAX) {
            Ok(None) => {}
            Ok(Some(text)) if number_in_the_record(&text).is_some() => {}
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => {}
            _ => self.report(&file, None),
        }
    }

    /// The record of a letter. The program writes a new one where this one is damaged.
    fn last_number(&mut self, record: &str) {
        let place = self.root.join(record);
        // The place of its folder has its own report.
        let is_lost = |error: &io::Error| error.kind() != io::ErrorKind::NotADirectory;
        let is_damaged = match files::read(&place, u64::MAX) {
            Ok(text) => text.is_some_and(|text| number_in_the_record(&text).is_none()),
            Err(error) => is_lost(&error),
        };
        if is_damaged {
            let place = place.display();
            self.found.unknown.push(Unknown {
                place: place.to_string(),
                text: format!(
                    "`{place}` is damaged. The program writes a new one at its next start, or \
                     when something needs a new id"
                ),
                next: "Start the service, and run the command again.".to_owned(),
            });
        }
    }

    fn sessions(&mut self) {
        for id in self.names(Path::new(SESSIONS)) {
            let folder = Path::new(SESSIONS).join(id);
            if !self.root.join(&folder).is_dir() {
                let place = self.root.join(&folder);
                self.report(&place, None);
                continue;
            }
            let session = self.value::<Session>(&folder.join("session.json"));
            let known = self.found.damaged.len();
            let history = self.value::<History>(&folder.join(tasks::HISTORY));
            let is_right = self.found.damaged.len() == known;
            let _ = self.value::<Moments>(&folder.join(tasks::MOMENTS));
            let history = is_right.then(|| history.unwrap_or_default());
            let owner = session.map(|session| session.name.to_string());
            self.tasks(&folder.join(tasks::TASKS), history.as_ref(), owner);
        }
    }

    fn tasks(&mut self, file: &Path, history: Option<&History>, owner: Option<String>) {
        let file = self.root.join(file);
        let line = match files::read(&file, tasks::LIMIT) {
            Ok(None) => return,
            Ok(Some(text)) => match read(&text, history.map(History::were_done).as_ref()) {
                Ok(_) => return,
                Err(wrong) => wrong.problems.first().map(|one| one.line),
            },
            Err(_) => None,
        };
        self.found.damaged.push(Damaged {
            place: place(&file.display().to_string(), line),
            owner,
        });
    }

    /// The items for the editor of the user, and their history.
    async fn items(&mut self) {
        let folder = Path::new(items::FOLDER);
        let known = self.found.damaged.len();
        let names = self.names(folder);
        let is_named = self.found.damaged.len() != known;
        for name in names {
            let file = self.root.join(folder).join(name);
            if file.extension().is_some_and(|end| end == "md")
                && files::read(&file, u64::MAX).is_err()
            {
                self.report(&file, None);
            }
        }
        let folder = self.root.join(folder);
        let versions = folder.join(".git");
        // The lock for a look needs the folder of the items too. Its own line tells that
        // nobody can open it, and it says nothing against the history.
        if is_named && fs::read_dir(&versions).is_ok() {
            return;
        }
        match Versions::is_readable(folder).await {
            Ok(true) => {}
            Ok(false) => self.report(&versions, None),
            Err(error) => {
                let next = match error.kind() {
                    io::ErrorKind::NotFound => {
                        "Install `git`, so that the service finds it in its `PATH`."
                    }
                    _ => "Run the command again.",
                };
                let place = versions.display();
                self.found.unknown.push(Unknown {
                    place: place.to_string(),
                    text: format!("nobody knows it of `{place}`: {error}"),
                    next: next.to_owned(),
                });
            }
        }
    }

    fn log(&mut self, file: &Path) {
        match file.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Ok(_) if files::can_append(file) => {}
            _ => self.report(file, None),
        }
    }
}
