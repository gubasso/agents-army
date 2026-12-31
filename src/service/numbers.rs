//! The last number of each letter of an id, and the look for it after its record is lost.
//!
//! An id never names another item later. So where the record is damaged or missing, the
//! highest number comes from each place that can name one. Before a look found it, no new
//! item gets an id with this letter.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::sync::{Mutex, Notify};
use tokio::task::spawn_blocking;
use tokio::time::sleep;

use super::records::{self, Check, write_number};
use super::soldiers::Soldiers;
use super::{Service, items};
use crate::adapters::files;
use crate::adapters::history::History;
use crate::domain::id::{highest_number, without_escapes};
use crate::protocol::{Exit, Failure, LostNumber};

/// The pause between two looks for a lost number, while an item of the program waits.
const BEFORE_A_LOOK: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub struct Numbers {
    letter: char,
    /// The folder of the state with the records of this letter.
    folder: &'static str,
    last: Cell<u64>,
    /// Only one look runs at a time.
    turn: Mutex<()>,
    runs: Cell<bool>,
    /// How many looks ended.
    ends: Cell<u64>,
    /// Why the last look did not find the number.
    lost: RefCell<Option<Closed>>,
    /// A lost number is known again.
    pub is_back: Notify,
}

/// A place that nobody can read or write.
#[derive(Clone, Debug)]
struct Closed {
    place: PathBuf,
    why: String,
}

impl Numbers {
    /// `highest` is the highest number of the records in the folder.
    pub fn new(letter: char, folder: &'static str, highest: u64) -> Self {
        Self {
            letter,
            folder,
            last: Cell::new(highest),
            turn: Mutex::default(),
            runs: Cell::default(),
            ends: Cell::default(),
            lost: RefCell::default(),
            is_back: Notify::new(),
        }
    }

    pub const fn last(&self) -> u64 {
        self.last.get()
    }

    pub fn raise(&self, number: u64) {
        self.last.set(self.last.get().max(number));
    }

    fn record(&self) -> String {
        super::records::counter(self.folder)
    }

    /// Whether the record tells the last number now. The user can write it too.
    pub fn is_known(&self, soldiers: &Soldiers) -> bool {
        let Ok(Some(number)) = soldiers.last_number(self.folder) else {
            return false;
        };
        self.raise(number);
        if self.lost.replace(None).is_some() {
            self.is_back.notify_one();
        }
        true
    }

    /// Make sure that a new item can get a number. A lost record starts a look, and each
    /// call in this time waits for the same one.
    pub async fn find(&self, service: &Service) -> bool {
        if self.is_known(&service.soldiers) {
            return true;
        }
        let before = self.ends.get();
        let _turn = self.turn.lock().await;
        if self.ends.get() == before {
            self.runs.set(true);
            let lost = self.look(service).await.err();
            if let Some(Closed { place, why }) = &lost {
                tracing::error!(
                    "no new id with the letter `{}`, because its last number is lost, and `{}` \
                     cannot be used: {why}",
                    self.letter,
                    place.display()
                );
            }
            let is_known = lost.is_none();
            if self.lost.replace(lost).is_some() && is_known {
                self.is_back.notify_one();
            }
            self.ends.set(self.ends.get() + 1);
            self.runs.set(false);
        }
        self.lost.borrow().is_none()
    }

    /// As [`Self::find`], for a command that needs a number.
    pub async fn must_find(&self, service: &Service, what: &str) -> Result<(), Failure> {
        if self.find(service).await {
            return Ok(());
        }
        let record = service.folders.state.join(self.record());
        let mut why = format!(
            "`{}` does not tell the last number of the letter `{}`",
            record.display(),
            self.letter
        );
        if let Some(closed) = &*self.lost.borrow() {
            let place = closed.place.display();
            why = format!("{why}, and `{place}` cannot be used: {}", closed.why);
        }
        Err(Failure::new(Exit::Failed, "inbox/no-number", what, why)
            .next("Run `agents-army doctor service`, which names the highest number."))
    }

    /// Find the highest number, and write a new record with it.
    async fn look(&self, service: &Service) -> Result<(), Closed> {
        let (root, letter) = (service.folders.state.clone(), self.letter);
        let of_the_files = spawn_blocking(move || {
            let mut found = Found::new(letter);
            found.look_at_the_files(&root);
            found
        });
        let mut found = of_the_files.await.map_err(|error| Closed {
            place: service.folders.state.clone(),
            why: error.to_string(),
        })?;
        let folder = service.folders.state.join(items::FOLDER);
        let history = folder.join(".git");
        let read = History::read_each(folder, |text| found.read(text)).await;
        self.raise(found.highest);
        if let Some(closed) = found.closed {
            return Err(closed);
        }
        read.map_err(|error| Closed {
            place: history,
            why: error.to_string(),
        })?;
        // The user can have written it in the meantime.
        if self.is_known(&service.soldiers) {
            return Ok(());
        }
        let record = self.record();
        let place = service.folders.state.join(&record);
        let closed = |error| Closed {
            place: place.clone(),
            why: error,
        };
        let soldiers = &service.soldiers;
        let aside = soldiers.keep_aside(&record);
        let aside = aside.map_err(|error| closed(error.to_string()))?;
        let last = self.last.get();
        if let Some(aside) = aside {
            tracing::warn!(
                "`{}` was damaged, and its name is `{}` now. The new `{}` holds {last}, the \
                 highest number of the letter `{letter}`",
                place.display(),
                aside.display(),
                place.display(),
            );
        }
        let written = soldiers.commit(&[write_number(self.folder, last)]);
        written.map_err(|error| closed(error.to_string()))
    }

    /// What `doctor` tells about a lost number.
    pub fn lost(&self, service: &Service) -> Option<LostNumber> {
        let tell = |closed: Option<Closed>| LostNumber {
            letter: self.letter,
            record: service
                .folders
                .state
                .join(self.record())
                .display()
                .to_string(),
            highest: (self.ends.get() > 0).then(|| self.last.get()),
            closed: closed.map(|closed| (closed.place.display().to_string(), closed.why)),
        };
        if self.runs.get() {
            return Some(tell(None));
        }
        let lost = self.lost.borrow().clone()?;
        (!self.is_known(&service.soldiers)).then(|| tell(Some(lost)))
    }
}

/// Look for a lost number at the start, for each item of the program that needs one, and
/// again and again while one waits. `look` tells whether an item still waits after it.
/// `need` tells a new item, and `is_back` that a number is known again.
pub async fn look_again(look: impl AsyncFn() -> bool, need: &Notify, is_back: &Notify) {
    loop {
        if !look().await {
            need.notified().await;
            continue;
        }
        tokio::select! {
            () = need.notified() => {}
            () = is_back.notified() => {}
            () = sleep(BEFORE_A_LOOK) => {}
        }
    }
}

/// What a look found until now.
struct Found {
    letter: char,
    highest: u64,
    /// The first place that nobody can read, also for its damaged content.
    closed: Option<Closed>,
}

impl Found {
    const fn new(letter: char) -> Self {
        Self {
            letter,
            highest: 0,
            closed: None,
        }
    }

    fn read(&mut self, text: &str) {
        let number = highest_number(self.letter, text);
        self.highest = self.highest.max(number.unwrap_or_default());
    }

    /// The numbers of the records count since the start of the service.
    fn look_at_the_files(&mut self, root: &Path) {
        // A version that waits for its place in the history belongs to it.
        for (folder, is_right) in records::FOLDERS {
            self.look_in(&root.join(folder), "json", |found, file, text| {
                found.must_be_a_record(file, text, is_right);
                found.read(&without_escapes(&String::from_utf8_lossy(text)));
            });
        }
        self.look_in(&root.join(items::FOLDER), "md", |found, _, text| {
            found.read(&String::from_utf8_lossy(text));
        });
    }

    /// Read the name and the text of each file with this end.
    fn look_in(&mut self, folder: &Path, end: &str, read: impl Fn(&mut Self, &Path, &[u8])) {
        let files = self.open(folder, files_in(folder)).unwrap_or_default();
        let files = files.into_iter();
        for file in files.filter(|file| file.extension().is_some_and(|one| one == end)) {
            let name = file.file_stem().unwrap_or_default().to_string_lossy();
            self.read(&name);
            // A file that is gone now had its name in the list.
            if let Some(text) = self.open(&file, files::read(&file, u64::MAX)).flatten() {
                read(self, &file, &text);
            }
        }
    }

    /// A damaged record can have lost the text with a higher number. The cause quotes
    /// nothing of it.
    fn must_be_a_record(&mut self, file: &Path, text: &[u8], is_right: Check) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if records::number_in(&name).is_none() {
            return;
        }
        if let Err(error) = is_right(text) {
            let line = error.line().max(1);
            let why = format!("line {line} makes it no valid record");
            let _ = self.open(file, Err::<(), _>(io::Error::other(why)));
        }
    }

    fn open<T>(&mut self, place: &Path, read: io::Result<T>) -> Option<T> {
        let closed = |error: &io::Error| Closed {
            place: place.to_owned(),
            why: error.to_string(),
        };
        if let Err(error) = &read
            && self.closed.is_none()
        {
            self.closed = Some(closed(error));
        }
        read.ok()
    }
}

/// The files in a folder of the state, which can be missing.
fn files_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    entries.map(|entry| Ok(entry?.path())).collect()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tokio::time::timeout;

    use super::*;

    // VERIFIES service:damaged-file-stops-only-itself
    #[tokio::test(start_paused = true)]
    async fn a_look_comes_once_a_minute_while_an_item_waits() {
        let (need, is_back) = (Notify::new(), Notify::new());
        let (looks, waits) = (Cell::new(0), Cell::new(false));
        let look = async || {
            looks.set(looks.get() + 1);
            waits.get()
        };
        let work = look_again(look, &need, &is_back);
        tokio::pin!(work);
        let mut after = async |seconds: u64| {
            let time = Duration::from_secs(seconds);
            assert!(timeout(time, &mut work).await.is_err());
            looks.replace(0)
        };
        // One look at the start, and no other one while nothing waits.
        assert_eq!(after(600).await, 1);
        waits.set(true);
        need.notify_one();
        assert_eq!(after(599).await, 10);
        // A new need and a known number do not wait for the minute.
        need.notify_one();
        assert_eq!(after(1).await, 1);
        waits.set(false);
        is_back.notify_one();
        assert_eq!(after(600).await, 1);
    }
}
