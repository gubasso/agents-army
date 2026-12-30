//! The files of the state. Only the service writes them.
//!
//! A change of one file replaces the old one in one step. A change of several
//! files goes through a journal in the folder `journal/`:
//!
//! 1. Each new file goes to `new-<number>`, and each old one gets a second name,
//!    `old-<number>`. The program changes no file of the state in place, so the
//!    second name keeps the old content.
//! 2. `changes.json` names the place of each one.
//! 3. Each new file moves to its place.
//! 4. `changes.json` goes away. From here on, the change counts.
//!
//! After a failure or a crash before step 4, each old file goes back to its
//! place, and that can run twice. The disk has the journal before the first file
//! goes back, so a crash there leaves the rest to the next start.
//!
//! A person can save a file of theirs at each moment, also between these steps. So the
//! change looks at it right before its move, and ends where it is another text. No step
//! back replaces a text of the person.
//!
//! A journal that nobody can read stays as it is, and the next one is in use:
//! `journal-2/`, and so on.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::files;

/// The folder of the first journal. A later one has a number after it.
const JOURNAL: &str = "journal";
const CHANGES: &str = "changes.json";

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("`{}` cannot be used: {}", .0.display(), .1)]
    File(PathBuf, #[source] io::Error),
    #[error("`{}` is damaged: {}", .0.display(), .1)]
    Damaged(PathBuf, #[source] serde_json::Error),
    #[error("`{}` is damaged: it holds no whole number in one line", .0.display())]
    NoNumber(PathBuf),
    #[error("one change uses `{}` as a file and as a folder", .0.display())]
    Overlap(PathBuf),
    #[error("another service uses the state in `{}`", .0.display())]
    InUse(PathBuf),
    /// Somebody else saved a file after the look that a change comes from.
    #[error("`{}` changed at the same moment", .0.display())]
    Changed(PathBuf),
}

/// One change of the state. The path starts at the folder of the state.
#[derive(Clone, Debug)]
pub enum Change {
    Write(PathBuf, Vec<u8>),
    /// A new text for a file that a person edits too. It lands only where the file still
    /// has the old text, or is still missing.
    Replace {
        place: PathBuf,
        old: Option<String>,
        new: String,
    },
    Remove(PathBuf),
}

impl Change {
    fn place(&self) -> &Path {
        let (Self::Write(place, _) | Self::Replace { place, .. } | Self::Remove(place)) = self;
        place
    }
}

/// One file of a change in the journal. Its number is its place in the list.
#[derive(Debug, Serialize, Deserialize)]
struct Step {
    place: PathBuf,
    has_new: bool,
    has_old: bool,
    /// The folders that the change creates, from the deepest one.
    new_folders: Vec<PathBuf>,
    /// The new text of a file that a person edits too. A step back finds out with it
    /// whether the file is still the one of the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new_text: Option<String>,
}

/// The folder of the state, which no other service uses at the same time.
#[derive(Debug)]
pub struct State {
    root: PathBuf,
    /// The folder of the journal in use.
    journal: PathBuf,
    /// A failed change whose old files are not all back.
    failed: Option<Vec<Step>>,
    lock: File,
}

/// A child process holds a copy of the file until its program starts, and a closed
/// file alone would keep the lock until then.
impl Drop for State {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

impl State {
    /// Open the state, and take back a change that a crash cut.
    pub fn open(root: &Path) -> Result<Self, StateError> {
        let at = |path: PathBuf| |error| StateError::File(path, error);
        files::close_own_folder(root).map_err(at(root.to_owned()))?;
        let lock_file = root.join("lock");
        let lock = files::open_to_append(&lock_file).map_err(at(lock_file.clone()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(StateError::InUse(root.to_owned())),
            Err(TryLockError::Error(error)) => return Err(StateError::File(lock_file, error)),
        }
        let (journal, failed) = open_the_journal(root)?;
        let mut state = Self {
            root: root.to_owned(),
            journal,
            failed,
            lock,
        };
        state.settle()?;
        Ok(state)
    }

    /// The content of a file of the state, or `None` where no file is.
    pub fn read(&mut self, path: &Path) -> Result<Option<Vec<u8>>, StateError> {
        self.read_up_to(path, u64::MAX)
    }

    fn read_up_to(&mut self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, StateError> {
        self.settle()?;
        let path = self.root.join(path);
        files::read(&path, limit).map_err(|error| StateError::File(path, error))
    }

    /// The content of a file of the state up to a limit, with the time of its last
    /// change. A larger file is an error.
    pub fn read_with_its_time(
        &mut self,
        path: &Path,
        limit: u64,
    ) -> Result<Option<(Vec<u8>, SystemTime)>, StateError> {
        let content = self.read_up_to(path, limit)?;
        let path = self.root.join(path);
        let read = |content| {
            let time = fs::metadata(&path).and_then(|data| data.modified());
            let time = time.map_err(|error| StateError::File(path.clone(), error))?;
            Ok((content, time))
        };
        content.map(read).transpose()
    }

    /// The names of what stands in a folder of the state, in their order.
    pub fn names_in(&mut self, folder: &Path) -> Result<Vec<String>, StateError> {
        self.settle()?;
        let folder = self.root.join(folder);
        let read = || -> io::Result<Vec<String>> {
            let mut names = Vec::new();
            for entry in fs::read_dir(&folder)? {
                names.extend(entry?.file_name().into_string().ok());
            }
            names.sort();
            Ok(names)
        };
        match read() {
            Err(error) if files::is_nothing(&error) => Ok(Vec::new()),
            result => result.map_err(|error| StateError::File(folder, error)),
        }
    }

    /// Give a file that nobody can read another name beside its own, and tell that name.
    /// Its content stays as it is. The result is `None` where no file is.
    pub fn keep_aside(&mut self, path: &Path) -> Result<Option<PathBuf>, StateError> {
        self.settle()?;
        let old = self.root.join(path);
        let at = |error| StateError::File(old.clone(), error);
        if !files::is_taken(&old).map_err(at)? {
            return Ok(None);
        }
        let mut number = 1;
        let new = loop {
            let mut name = old.clone().into_os_string();
            name.push(format!(".damaged-{number}"));
            let new = PathBuf::from(name);
            if !files::is_taken(&new).map_err(at)? {
                break new;
            }
            number += 1;
        };
        fs::rename(&old, &new).map_err(at)?;
        self.sync_from(old.parent().unwrap_or(&self.root))
            .map_err(at)?;
        Ok(Some(new))
    }

    /// Make all of these changes, or none of them. After a success, a crash
    /// loses nothing. After an error, the change never lands, with one exception:
    /// the disk refuses each write, the journal too, and the process ends before a
    /// later call works. Then the disk can hold the complete change, and never a
    /// part of it.
    pub fn commit(&mut self, changes: &[Change]) -> Result<(), StateError> {
        self.settle()?;
        // Such a change has an order, and no step back is safe at each point.
        let places = || changes.iter().map(Change::place);
        if let Some(file) =
            places().find(|file| places().any(|other| other != *file && other.starts_with(file)))
        {
            return Err(StateError::Overlap(file.to_owned()));
        }
        let steps = self.prepare(changes)?;
        let result = self.make(&steps, changes);
        if result.is_err() {
            self.failed = Some(steps);
            // Where this fails too, the next call tries it again, and nobody
            // reads or changes the state before it works.
            let _ = self.settle();
        }
        result
    }

    /// Take a failed change back in full.
    fn settle(&mut self) -> Result<(), StateError> {
        if let Some(steps) = &self.failed {
            self.keep_the_journal(steps)?;
            for (number, step) in steps.iter().enumerate().rev() {
                self.take_back(number, step)?;
            }
            self.remove_the_journal()?;
            self.failed = None;
        }
        Ok(())
    }

    /// Write each new file, and keep each old one. Nothing of the state changes.
    fn prepare(&self, changes: &[Change]) -> Result<Vec<Step>, StateError> {
        let journal = &self.journal;
        let at = |path: &Path| {
            let path = path.to_owned();
            |error| StateError::File(path, error)
        };
        // What is left belongs to a change that ended.
        for entry in fs::read_dir(journal).map_err(at(journal))? {
            let path = entry.map_err(at(journal))?.path();
            files::remove_if_any(&path).map_err(at(&path))?;
        }
        let steps = changes.iter().enumerate().map(|(number, change)| {
            let place = change.place();
            debug_assert!(is_inside(place), "{} leaves the state", place.display());
            let new = match change {
                Change::Write(_, content) => Some(&content[..]),
                Change::Replace { new, .. } => Some(new.as_bytes()),
                Change::Remove(_) => None,
            };
            if let Some(content) = new {
                let file = self.new_file(number);
                files::write_synced(&file, content).map_err(at(&file))?;
            }
            let full = self.root.join(place);
            let has_old = match fs::hard_link(&full, self.old_file(number)) {
                Ok(()) => true,
                Err(error) if files::is_nothing(&error) => false,
                Err(error) => return Err(StateError::File(full, error)),
            };
            let above = place.ancestors().skip(1);
            let new_folders = above.filter(|folder| !self.root.join(folder).exists());
            Ok(Step {
                place: place.to_owned(),
                has_new: new.is_some(),
                has_old,
                new_folders: new_folders.map(Path::to_owned).collect(),
                new_text: match change {
                    Change::Replace { new, .. } => Some(new.clone()),
                    _ => None,
                },
            })
        });
        let steps = steps.collect::<Result<_, _>>()?;
        files::sync_folder(journal).map_err(at(journal))?;
        Ok(steps)
    }

    fn make(&self, steps: &[Step], changes: &[Change]) -> Result<(), StateError> {
        let is_one = steps.len() == 1;
        if !is_one {
            self.write_the_journal(steps)?;
        }
        for (number, (step, change)) in steps.iter().zip(changes).enumerate() {
            if let Change::Replace { old, .. } = change {
                self.replace(number, step, old.as_deref())?;
            } else {
                self.run(number, step)?;
            }
        }
        if is_one {
            Ok(())
        } else {
            self.remove_the_journal()
        }
    }

    fn write_the_journal(&self, steps: &[Step]) -> Result<(), StateError> {
        let place = self.journal.join(CHANGES);
        let new = place.with_extension("new");
        let text =
            serde_json::to_vec(steps).map_err(|error| StateError::Damaged(place.clone(), error))?;
        files::write_synced(&new, &text)
            .and_then(|()| fs::rename(&new, &place))
            .and_then(|()| files::sync_folder(&self.journal))
            .map_err(|error| StateError::File(place, error))
    }

    /// Make sure that the disk has the journal before the first step back. A
    /// crash in the middle then leaves the rest to the next start. The journal is
    /// missing for a change of one file, and after a failure of its removal.
    fn keep_the_journal(&self, steps: &[Step]) -> Result<(), StateError> {
        let place = self.journal.join(CHANGES);
        if place.exists() {
            return files::sync_folder(&self.journal)
                .map_err(|error| StateError::File(place, error));
        }
        // No step back needs a new file, and a full disk needs the space.
        for number in 0..steps.len() {
            let _ = files::remove_if_any(&self.new_file(number));
        }
        self.write_the_journal(steps)
    }

    fn remove_the_journal(&self) -> Result<(), StateError> {
        let place = self.journal.join(CHANGES);
        files::remove_if_any(&place)
            .and_then(|()| files::sync_folder(&self.journal))
            .map_err(|error| StateError::File(place, error))
    }

    fn run(&self, number: usize, step: &Step) -> Result<(), StateError> {
        let place = self.root.join(&step.place);
        let folder = place.parent().unwrap_or(&self.root);
        let result = if step.has_new {
            files::create_folder(folder).and_then(|()| fs::rename(self.new_file(number), &place))
        } else {
            files::remove_if_any(&place)
        };
        result
            .and_then(|()| self.sync_from(folder))
            .map_err(|error| StateError::File(place, error))
    }

    /// Move a new file to its place where nobody saved another text there since the look
    /// at the old one. Each wait for the disk is over. The read of a large file takes a
    /// while too, so a look at its stamp comes last, and nothing between it and the move.
    fn replace(&self, number: usize, step: &Step, old: Option<&str>) -> Result<(), StateError> {
        let place = self.root.join(&step.place);
        let folder = place.parent().unwrap_or(&self.root);
        let new = self.new_file(number);
        let moved = || -> io::Result<bool> {
            files::create_folder(folder)?;
            files::move_over(&new, &place, || {
                let now = files::read(&place, u64::MAX)?;
                Ok(now.as_deref() == old.map(str::as_bytes))
            })
        };
        let at = |error| StateError::File(place.clone(), error);
        if !moved().map_err(at)? {
            return Err(StateError::Changed(place));
        }
        self.sync_from(folder).map_err(at)
    }

    /// Put the old file back, also where the step did not run.
    fn take_back(&self, number: usize, step: &Step) -> Result<(), StateError> {
        let place = self.root.join(&step.place);
        let folder = place.parent().unwrap_or(&self.root);
        // A file that nobody can read is no work of the change either.
        let is_of_the_change = |new: &String| {
            let now = files::read(&place, u64::MAX);
            now.is_ok_and(|now| now.as_deref() == Some(new.as_bytes()))
        };
        let result = if !step.new_text.as_ref().is_none_or(is_of_the_change) {
            Ok(())
        } else if step.has_old {
            // The old file keeps its name in the journal for a second run.
            let back = self.journal.join("back");
            files::remove_if_any(&back)
                .and_then(|()| fs::hard_link(self.old_file(number), &back))
                .and_then(|()| fs::rename(&back, &place))
        } else {
            files::remove_if_any(&place)
        };
        result
            .and_then(|()| {
                let mut folders = step.new_folders.iter();
                folders.try_for_each(|folder| files::remove_empty_folder(&self.root.join(folder)))
            })
            .and_then(|()| self.sync_from(folder))
            .map_err(|error| StateError::File(place, error))
    }

    /// Wait until the disk has a folder and each one above it, because some of
    /// them can be new.
    fn sync_from(&self, folder: &Path) -> io::Result<()> {
        folder
            .ancestors()
            .take_while(|folder| folder.starts_with(&self.root))
            .filter(|folder| folder.is_dir())
            .try_for_each(files::sync_folder)
    }

    fn new_file(&self, number: usize) -> PathBuf {
        self.journal.join(format!("new-{number}"))
    }

    fn old_file(&self, number: usize) -> PathBuf {
        self.journal.join(format!("old-{number}"))
    }
}

/// The journals of a state, by their numbers.
fn journals(root: &Path) -> io::Result<Vec<(u32, PathBuf)>> {
    let mut journals = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let number = name.to_str().and_then(|name| {
            let rest = name.strip_prefix(JOURNAL)?;
            if rest.is_empty() {
                return Some(1);
            }
            rest.strip_prefix('-')?.parse().ok()
        });
        journals.extend(number.map(|number| (number, entry.path())));
    }
    journals.sort();
    Ok(journals)
}

/// The change that a journal holds, or why nobody can take it back.
fn change_in(journal: &Path) -> Result<Option<Vec<Step>>, String> {
    let text = files::read(&journal.join(CHANGES), u64::MAX).map_err(|error| error.to_string())?;
    let Some(text) = text else {
        return Ok(None);
    };
    let steps: Vec<Step> = serde_json::from_slice(&text).map_err(|error| error.to_string())?;
    for (number, step) in steps.iter().enumerate() {
        let mut places = step.new_folders.iter().chain([&step.place]);
        if !places.all(|place| is_inside(place)) {
            return Err("it names a place outside the state".to_owned());
        }
        if step.has_old && !journal.join(format!("old-{number}")).is_file() {
            return Err(format!("the old file {number} is missing"));
        }
    }
    Ok(Some(steps))
}

/// The journal in use, and the change that it holds. A damaged one stays as it is,
/// and the next one takes its place.
fn open_the_journal(root: &Path) -> Result<(PathBuf, Option<Vec<Step>>), StateError> {
    let journals = journals(root).map_err(|error| StateError::File(root.to_owned(), error))?;
    let (mut number, mut journal) = journals
        .last()
        .cloned()
        .unwrap_or_else(|| (1, root.join(JOURNAL)));
    let failed = change_in(&journal).unwrap_or_else(|_| {
        number += 1;
        journal = root.join(format!("{JOURNAL}-{number}"));
        None
    });
    files::close_own_folder(&journal).map_err(|error| StateError::File(journal.clone(), error))?;
    Ok((journal, failed))
}

/// The file of each journal that nobody can read. Of the last change in it, a part
/// can be in the state.
pub fn damaged_journals(root: &Path) -> Vec<PathBuf> {
    let journals = journals(root).unwrap_or_default().into_iter();
    let damaged = journals.filter(|(_, journal)| change_in(journal).is_err());
    damaged.map(|(_, journal)| journal.join(CHANGES)).collect()
}

fn is_inside(path: &Path) -> bool {
    let is_name = |part: Component<'_>| matches!(part, Component::Normal(_));
    path.components().count() > 0 && path.components().all(is_name)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn write(path: &str, text: &str) -> Change {
        Change::Write(path.into(), text.into())
    }

    fn read(root: &Path, path: &str) -> Option<String> {
        fs::read_to_string(root.join(path)).ok()
    }

    /// Everything below the state that another user of the host can open.
    fn open_to_others(folder: &Path) -> Vec<PathBuf> {
        let mut open = Vec::new();
        let mut folders = vec![folder.to_owned()];
        while let Some(folder) = folders.pop() {
            let entries = fs::read_dir(&folder)
                .unwrap()
                .map(|one| one.unwrap().path());
            for path in entries.chain([folder.clone()]) {
                if fs::metadata(&path).unwrap().permissions().mode() & 0o077 != 0 {
                    open.push(path.clone());
                }
                if path.is_dir() && path != folder {
                    folders.push(path);
                }
            }
        }
        open
    }

    #[test]
    fn every_change_lands_and_only_the_user_reads_it() {
        let home = tempfile::tempdir().unwrap();
        // The folder was there before, and others could read it.
        let root = home.path().join("state");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        let mut state = State::open(&root).unwrap();
        state.commit(&[write("one.json", "1")]).unwrap();
        state
            .commit(&[
                write("one.json", "2"),
                write("deep/er/two.json", "2"),
                Change::Remove("never.json".into()),
            ])
            .unwrap();
        assert_eq!(read(&root, "one.json").as_deref(), Some("2"));
        assert_eq!(read(&root, "deep/er/two.json").as_deref(), Some("2"));
        state.commit(&[Change::Remove("one.json".into())]).unwrap();
        assert_eq!(read(&root, "one.json"), None);
        assert_eq!(open_to_others(&root), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_crash_leaves_all_of_a_change_or_none_of_it() {
        let changes = [
            write("one", "new"),
            write("a/b/two", "new"),
            Change::Remove("three".into()),
        ];
        let old = [("one", "old"), ("three", "old")];
        let new = [("a/b/two", "new"), ("one", "new")];
        // How many steps ran before the crash. After the last one, the journal
        // goes away too.
        for done in 0..=changes.len() + 1 {
            let home = tempfile::tempdir().unwrap();
            let root = home.path();
            let mut state = State::open(root).unwrap();
            let first = old.map(|(path, text)| write(path, text));
            state.commit(&first).unwrap();
            let steps = state.prepare(&changes).unwrap();
            state.write_the_journal(&steps).unwrap();
            for (number, step) in steps.iter().enumerate().take(done) {
                state.run(number, step).unwrap();
            }
            if done > steps.len() {
                state.remove_the_journal().unwrap();
            }
            drop(state);

            // A second crash in the middle of the repair changes nothing.
            if done > 0 && done <= steps.len() {
                let mut state = unsettled(root);
                state.failed = None;
                state.take_back(done - 1, &steps[done - 1]).unwrap();
            }
            drop(State::open(root).unwrap());
            let expected: &[(&str, &str)] = if done > steps.len() { &new } else { &old };
            assert_eq!(files_of(root), named(expected), "{done}");
            assert_eq!(root.join("a").exists(), done > steps.len());
        }
    }

    fn replace(old: Option<&str>, new: &str) -> Change {
        Change::Replace {
            place: "tasks".into(),
            old: old.map(str::to_owned),
            new: new.to_owned(),
        }
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_text_that_a_person_saved_takes_no_change_of_an_older_one() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let mut state = State::open(root).unwrap();
        state.commit(&[write("history", "old")]).unwrap();
        let history = || write("history", "new");
        let is_refused = |state: &mut State, changes: &[Change]| {
            let refused = state.commit(changes);
            assert!(matches!(refused, Err(StateError::Changed(_))));
            assert_eq!(read(root, "history").as_deref(), Some("old"));
        };
        // The file came, changed, or went away since the look.
        fs::write(root.join("tasks"), "saved").unwrap();
        for old in [None, Some("before")] {
            is_refused(&mut state, &[replace(old, "new")]);
            is_refused(&mut state, &[replace(old, "new"), history()]);
            is_refused(&mut state, &[history(), replace(old, "new")]);
            assert_eq!(read(root, "tasks").as_deref(), Some("saved"));
        }
        fs::remove_file(root.join("tasks")).unwrap();
        is_refused(&mut state, &[replace(Some("saved"), "new"), history()]);
        assert_eq!(read(root, "tasks"), None);
        state.commit(&[replace(None, "one"), history()]).unwrap();
        state.commit(&[replace(Some("one"), "two")]).unwrap();
        drop(state);
        drop(State::open(root).unwrap());
        let expected = [("history", "new"), ("tasks", "two")];
        assert_eq!(files_of(root), named(&expected));
    }

    // VERIFIES tasks:writes-are-checked-first
    // VERIFIES service:failure-loses-nothing
    #[test]
    fn a_crash_leaves_the_last_text_of_a_person() {
        let changes = [replace(Some("old"), "new"), write("history", "new")];
        // How many steps ran before the crash, and how the person saves after them.
        for done in 0..=changes.len() {
            for save in [None, Some(false), Some(true)] {
                let home = tempfile::tempdir().unwrap();
                let root = home.path();
                let mut state = State::open(root).unwrap();
                let first = [write("tasks", "old"), write("history", "old")];
                state.commit(&first).unwrap();
                let steps = state.prepare(&changes).unwrap();
                state.write_the_journal(&steps).unwrap();
                for (number, step) in steps.iter().enumerate().take(done) {
                    state.run(number, step).unwrap();
                }
                drop(state);
                if let Some(is_in_place) = save {
                    let file = root.join("tasks");
                    let draft = if is_in_place {
                        file.clone()
                    } else {
                        root.join("draft")
                    };
                    fs::write(&draft, "saved").unwrap();
                    fs::rename(&draft, &file).unwrap();
                }
                drop(State::open(root).unwrap());
                let tasks = save.map_or("old", |_| "saved");
                let expected = [("history", "old"), ("tasks", tasks)];
                assert_eq!(files_of(root), named(&expected), "{done} {save:?}");
            }
        }
    }

    /// The state as a start finds it, before it takes a change back.
    fn unsettled(root: &Path) -> State {
        State {
            root: root.to_owned(),
            journal: root.join(JOURNAL),
            failed: None,
            lock: File::open(root).unwrap(),
        }
    }

    fn named(files: &[(&str, &str)]) -> Vec<(PathBuf, String)> {
        let own = |(path, text): &(&str, &str)| (PathBuf::from(path), (*text).to_owned());
        files.iter().map(own).collect()
    }

    /// Each file of the state with its content, without those of the machinery.
    fn files_of(root: &Path) -> Vec<(PathBuf, String)> {
        let mut files = Vec::new();
        let mut folders = vec![root.to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_owned();
                if name.starts_with(JOURNAL) || name == Path::new("lock") {
                    continue;
                }
                if path.is_dir() {
                    folders.push(path);
                } else {
                    files.push((name, fs::read_to_string(&path).unwrap()));
                }
            }
        }
        files.sort();
        files
    }

    #[test]
    fn a_failed_change_never_lands() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let mut state = State::open(root).unwrap();
        // A file stands where the first change needs a folder.
        let start = [write("tasks", "base"), write("a", "obstacle")];
        state.commit(&start).unwrap();
        let first = [write("tasks", "base+A"), write("a/x", "A")];
        assert!(state.commit(&first).is_err());

        // The obstacle stays, and stops neither another change nor a start.
        let read = state.read(Path::new("tasks")).unwrap();
        assert_eq!(read.as_deref(), Some(&b"base"[..]));
        state
            .commit(&[write("other", "1"), write("b/y", "1")])
            .unwrap();
        drop(state);
        let mut state = State::open(root).unwrap();

        // The obstacle goes away, and the first change does not come back.
        state.commit(&[Change::Remove("a".into())]).unwrap();
        state
            .commit(&[write("tasks", "base+B"), write("c", "B")])
            .unwrap();
        drop(state);
        drop(State::open(root).unwrap());
        let expected = [
            ("b/y", "1"),
            ("c", "B"),
            ("other", "1"),
            ("tasks", "base+B"),
        ];
        assert_eq!(files_of(root), named(&expected));
    }

    #[test]
    fn a_crash_while_a_failed_change_goes_back_leaves_none_of_it() {
        let old = [("a/one", "old"), ("b", "old"), ("c", "old")];
        // The change failed in its last moment: each step ran, and the journal
        // is on the disk, or its removal came that far.
        for count in 1..=old.len() {
            for is_removed in [false, true] {
                let home = tempfile::tempdir().unwrap();
                let root = home.path();
                let mut state = State::open(root).unwrap();
                let first = old.map(|(path, text)| write(path, text));
                state.commit(&first).unwrap();
                let changes = old.map(|(path, _)| write(path, "new"));
                let steps = state.prepare(&changes[..count]).unwrap();
                state.write_the_journal(&steps).unwrap();
                for (number, step) in steps.iter().enumerate() {
                    state.run(number, step).unwrap();
                }
                if is_removed {
                    state.remove_the_journal().unwrap();
                }
                state.failed = Some(steps);
                // The last step back cannot run, and then the process ends.
                let close = |mode| {
                    let mode = fs::Permissions::from_mode(mode);
                    fs::set_permissions(root.join("a"), mode).unwrap();
                };
                close(0o500);
                assert!(state.settle().is_err());
                drop(state);
                close(0o700);
                drop(State::open(root).unwrap());
                assert_eq!(files_of(root), named(&old), "{count} {is_removed}");
            }
        }
    }

    #[test]
    fn one_change_uses_no_path_as_a_file_and_a_folder() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let mut state = State::open(root).unwrap();
        state
            .commit(&[write("a", "old"), write("ab", "old")])
            .unwrap();
        for first in [Change::Remove("a".into()), write("a", "new")] {
            let mut changes = [first, write("ab", "new"), write("a/x", "new")];
            for _ in 0..2 {
                let end = state.commit(&changes);
                assert!(matches!(end, Err(StateError::Overlap(_))), "{changes:?}");
                assert_eq!(files_of(root), named(&[("a", "old"), ("ab", "old")]));
                changes.reverse();
            }
        }
    }

    #[test]
    fn nobody_uses_the_state_before_a_failed_change_is_taken_back() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let mut state = State::open(root).unwrap();
        let start = [write("a/tasks", "base"), write("b", "base")];
        state.commit(&start).unwrap();
        let steps = state
            .prepare(&[write("a/tasks", "half"), write("b", "half")])
            .unwrap();
        state.write_the_journal(&steps).unwrap();
        state.run(0, &steps[0]).unwrap();
        state.failed = Some(steps);
        let close = |mode| {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(root.join("a"), mode).unwrap();
        };
        close(0o500);
        assert!(state.read(Path::new("a/tasks")).is_err());
        assert!(state.commit(&[write("c", "1")]).is_err());
        close(0o700);
        let read = state.read(Path::new("a/tasks")).unwrap();
        assert_eq!(read.as_deref(), Some(&b"base"[..]));
        assert_eq!(files_of(root), named(&[("a/tasks", "base"), ("b", "base")]));
    }

    // VERIFIES service:damaged-file-stops-only-itself
    #[test]
    fn a_damaged_journal_is_named_and_kept_and_stops_nothing() {
        let step = |place: &str| {
            format!(r#"[{{"place":"{place}","has_new":true,"has_old":true,"new_folders":[]}}]"#)
        };
        // No JSON, no old file, and a place outside the state.
        for (text, has_old) in [("[{", true), (&step("a"), false), (&step("../a"), true)] {
            let home = tempfile::tempdir().unwrap();
            let root = home.path();
            let mut state = State::open(root).unwrap();
            state.commit(&[write("a", "1")]).unwrap();
            drop(state);
            let journal = root.join(JOURNAL).join(CHANGES);
            let old = root.join(JOURNAL).join("old-0");
            fs::remove_file(&old).unwrap_or_default();
            if has_old {
                fs::write(&old, "0").unwrap();
            }
            fs::write(&journal, text).unwrap();
            // The next start uses the same second journal.
            for round in ["2", "3"] {
                let mut state = State::open(root).unwrap();
                assert_eq!(
                    damaged_journals(root),
                    std::slice::from_ref(&journal),
                    "{text}"
                );
                state
                    .commit(&[write("a", round), write("b", round)])
                    .unwrap();
                assert_eq!(read(root, "a").as_deref(), Some(round));
            }
            assert_eq!(fs::read_to_string(&journal).unwrap(), text);
            assert!(!root.join("journal-3").exists());
        }
    }

    // VERIFIES service:failure-loses-nothing
    #[test]
    fn a_second_journal_takes_a_change_back_too() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        drop(State::open(root).unwrap());
        fs::write(root.join(JOURNAL).join(CHANGES), "[{").unwrap();
        let mut state = State::open(root).unwrap();
        state
            .commit(&[write("a", "old"), write("b", "old")])
            .unwrap();
        let steps = state.prepare(&[write("a", "new"), write("b", "new")]);
        let steps = steps.unwrap();
        state.write_the_journal(&steps).unwrap();
        state.run(0, &steps[0]).unwrap();
        drop(state);
        drop(State::open(root).unwrap());
        assert_eq!(read(root, "a").as_deref(), Some("old"));
    }

    #[test]
    fn two_services_never_share_a_state() {
        let home = tempfile::tempdir().unwrap();
        let first = State::open(home.path()).unwrap();
        let second = State::open(home.path());
        assert!(matches!(second, Err(StateError::InUse(_))));
        drop(first);
        assert!(State::open(home.path()).is_ok());
    }
}
