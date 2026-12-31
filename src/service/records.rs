//! The records of one kind in the state: one file for each one, and a file with the
//! last number.

use std::cell::{Ref, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::items::NewVersion;
use super::messages::WITHOUT_A_NUMBER;
use super::numbers::Numbers;
use super::soldiers::Soldiers;
use crate::adapters::state::{Change, StateError};
use crate::domain::id::record_with;
use crate::domain::message::Message;
use crate::domain::question::Question;

/// Whether a text is a record of one kind.
pub type Check = fn(&[u8]) -> serde_json::Result<()>;

/// Each folder of the state with records, and the check that tells a damaged one.
pub const FOLDERS: [(&str, Check); 4] = [
    ("messages", is_a::<Message>),
    ("questions", is_a::<Question>),
    ("item-versions", is_a::<NewVersion>),
    (WITHOUT_A_NUMBER, is_a::<Message>),
];

fn is_a<T: DeserializeOwned>(text: &[u8]) -> serde_json::Result<()> {
    serde_json::from_slice::<T>(text).map(drop)
}

/// The number of the record with this file name. Another file is no record.
pub fn number_in(name: &str) -> Option<u64> {
    name.strip_suffix(".json")?.parse().ok()
}

/// Every record of a kind. The service alone writes them, so the memory and the
/// disk hold the same ones.
#[derive(Debug)]
pub struct Records<T> {
    folder: &'static str,
    all: RefCell<BTreeMap<u64, T>>,
    pub numbers: Numbers,
    /// The numbers of the ones that nobody can read.
    damaged: BTreeSet<u64>,
    /// Whether the file with the last number can be written. A damaged one stays, where
    /// no id holds the number.
    counts: bool,
}

impl<T: Serialize + DeserializeOwned> Records<T> {
    /// Read each record. A damaged one stays as it is and stops only itself.
    pub fn load(soldiers: &Soldiers, folder: &'static str) -> Result<Self, StateError> {
        let mut own = Self::of_a_letter(soldiers, folder, ' ')?;
        match soldiers.last_number(folder) {
            Ok(kept) => own.numbers.raise(kept.unwrap_or(0)),
            Err(error) => {
                tracing::error!("{error}");
                own.counts = false;
            }
        }
        Ok(own)
    }

    /// The same, where an id holds the letter and the number. Only [`Numbers`] tells
    /// whether a new one can come.
    pub fn of_a_letter(
        soldiers: &Soldiers,
        folder: &'static str,
        letter: char,
    ) -> Result<Self, StateError> {
        let mut all = BTreeMap::new();
        let mut last = 0;
        let mut damaged = BTreeSet::new();
        for name in soldiers.names_in(folder)? {
            let Some(number) = number_in(&name) else {
                continue;
            };
            last = last.max(number);
            match soldiers.read(&format!("{folder}/{name}")) {
                Ok(Some(record)) => {
                    all.insert(number, record);
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::error!("{error}");
                    damaged.insert(number);
                }
            }
        }
        Ok(Self {
            folder,
            all: RefCell::new(all),
            numbers: Numbers::new(letter, folder, last),
            damaged,
            counts: true,
        })
    }

    /// A number that no record had before. It counts once the change with it is
    /// made, so one change can hold only one new record of a kind.
    pub const fn new_number(&self) -> u64 {
        self.numbers.last() + 1
    }

    /// The change that writes a record.
    pub fn change(&self, number: u64, record: &T) -> Result<Vec<Change>, StateError> {
        let mut changes = vec![write(self.file(number), record)?];
        if self.counts && number > self.numbers.last() {
            changes.push(write_number(self.folder, number));
        }
        Ok(changes)
    }

    /// Take a record whose change was made.
    pub fn set(&self, number: u64, record: T) {
        self.numbers.raise(number);
        self.all.borrow_mut().insert(number, record);
    }

    /// Write a record, and take it.
    pub fn save(&self, soldiers: &Soldiers, number: u64, record: T) -> Result<(), StateError> {
        soldiers.commit(&self.change(number, &record)?)?;
        self.set(number, record);
        Ok(())
    }

    pub fn remove(&self, soldiers: &Soldiers, number: u64) -> Result<(), StateError> {
        soldiers.commit(&[self.removal(number)])?;
        self.drop_one(number);
        Ok(())
    }

    /// The change that removes a record.
    pub fn removal(&self, number: u64) -> Change {
        Change::Remove(self.file(number))
    }

    /// Forget a record whose removal was made.
    pub fn drop_one(&self, number: u64) {
        self.all.borrow_mut().remove(&number);
    }

    /// Every record by its number. No caller keeps it over a wait.
    pub fn all(&self) -> Ref<'_, BTreeMap<u64, T>> {
        self.all.borrow()
    }

    /// Whether the record with a number is there, and nobody can read it.
    pub fn is_damaged(&self, number: u64) -> bool {
        self.damaged.contains(&number)
    }

    fn file(&self, number: u64) -> PathBuf {
        Path::new(self.folder).join(format!("{number}.json"))
    }
}

pub fn counter(folder: &str) -> String {
    format!("{folder}/last-number")
}

/// The change that writes the last number of a folder.
pub fn write_number(folder: &str, number: u64) -> Change {
    Change::Write(counter(folder).into(), record_with(number).into())
}

pub fn write(file: PathBuf, value: &impl Serialize) -> Result<Change, StateError> {
    let text = serde_json::to_vec_pretty(value);
    let text = text.map_err(|error| StateError::Damaged(file.clone(), error))?;
    Ok(Change::Write(file, text))
}
