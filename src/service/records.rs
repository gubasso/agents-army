//! The records of one kind in the state: one file for each one, and a file with the
//! last number.

use std::cell::{Cell, Ref, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::sessions::Sessions;
use crate::adapters::state::{Change, StateError};

/// Every record of a kind. The service alone writes them, so the memory and the
/// disk hold the same ones.
#[derive(Debug)]
pub struct Records<T> {
    folder: &'static str,
    all: RefCell<BTreeMap<u64, T>>,
    last: Cell<u64>,
    /// The numbers of the ones that nobody can read.
    damaged: BTreeSet<u64>,
    /// Whether the file with the last number can be written. A damaged one stays.
    counts: bool,
}

impl<T: Serialize + DeserializeOwned> Records<T> {
    /// Read each record. A damaged one stays as it is and stops only itself.
    pub fn load(sessions: &Sessions, folder: &'static str) -> Result<Self, StateError> {
        let mut all = BTreeMap::new();
        let mut last = 0;
        let mut damaged = BTreeSet::new();
        for name in sessions.names_in(folder)? {
            let number = name
                .strip_suffix(".json")
                .and_then(|name| name.parse().ok());
            let Some(number) = number else {
                continue;
            };
            last = last.max(number);
            match sessions.read(&format!("{folder}/{name}")) {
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
        let (kept, counts) = match sessions.read::<u64>(&counter(folder)) {
            Ok(kept) => (kept.unwrap_or(0), true),
            Err(error) => {
                tracing::error!("{error}");
                (0, false)
            }
        };
        Ok(Self {
            folder,
            all: RefCell::new(all),
            last: Cell::new(last.max(kept)),
            damaged,
            counts,
        })
    }

    /// A number that no record had before. It counts once the change with it is
    /// made, so one change can hold only one new record of a kind.
    pub const fn new_number(&self) -> u64 {
        self.last.get() + 1
    }

    /// The change that writes a record.
    pub fn change(&self, number: u64, record: &T) -> Result<Vec<Change>, StateError> {
        let mut changes = vec![write(self.file(number), record)?];
        if self.counts && number > self.last.get() {
            changes.push(write(counter(self.folder).into(), &number)?);
        }
        Ok(changes)
    }

    /// Take a record whose change was made.
    pub fn set(&self, number: u64, record: T) {
        self.last.set(self.last.get().max(number));
        self.all.borrow_mut().insert(number, record);
    }

    /// Write a record, and take it.
    pub fn save(&self, sessions: &Sessions, number: u64, record: T) -> Result<(), StateError> {
        sessions.commit(&self.change(number, &record)?)?;
        self.set(number, record);
        Ok(())
    }

    pub fn remove(&self, sessions: &Sessions, number: u64) -> Result<(), StateError> {
        sessions.commit(&[Change::Remove(self.file(number))])?;
        self.all.borrow_mut().remove(&number);
        Ok(())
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

pub fn write(file: PathBuf, value: &impl Serialize) -> Result<Change, StateError> {
    let text = serde_json::to_vec_pretty(value);
    let text = text.map_err(|error| StateError::Damaged(file.clone(), error))?;
    Ok(Change::Write(file, text))
}
