//! Reads and writes files. Each new file and folder belongs to the user alone.

use std::ffi::{CStr, CString};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io::{self, Read, Seek, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, openat, statat};
use serde::{Deserialize, Serialize};

use crate::domain::path_pattern::{Below, fits};

/// The size of the largest file that a person writes for the program.
pub const BY_HAND: u64 = 1024 * 1024;

/// The content of a file, or `None` where no file is. A pipe, a device, and a
/// file above the limit are errors, so no path can block the caller.
pub fn read(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let read = fs::metadata(path).and_then(|data| {
        must_be_regular(&data)?;
        read_open(path, limit)
    });
    match read {
        Ok((content, _)) => Ok(Some(content)),
        // The file can also go after the first look. A link to nothing is a file that
        // nobody can read.
        Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(None),
        Err(error) => Err(error),
    }
}

/// Which file a path leads to now, and when it changed last. Each save gives another
/// one.
#[derive(Debug, PartialEq, Eq)]
struct Stamp {
    device: u64,
    number: u64,
    size: u64,
    changed: (i64, i64),
}

/// The stamp of a file, or `None` where no file is.
fn stamp(path: &Path) -> io::Result<Option<Stamp>> {
    match fs::metadata(path) {
        Ok(data) => Ok(Some(Stamp {
            device: data.dev(),
            number: data.ino(),
            size: data.len(),
            changed: (data.ctime(), data.ctime_nsec()),
        })),
        Err(error) if is_nothing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Move a file to a place, if the look says that the right file stands there. The look can
/// take a while. A save that comes during it stops the move, also one with an equal text,
/// and nothing comes between the last stamp and the move. The result tells whether the
/// file moved.
pub fn move_over(
    new: &Path,
    place: &Path,
    look: impl FnOnce() -> io::Result<bool>,
) -> io::Result<bool> {
    // Taken after the look, the stamp would hide a save that came during it.
    let before = stamp(place)?;
    if !look()? || stamp(place)? != before {
        return Ok(false);
    }
    fs::rename(new, place)?;
    Ok(true)
}

/// Which file a path led to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// Its real path, with no link in it.
    pub path: PathBuf,
    /// How many names it has.
    pub names: u64,
}

/// The content of a file that must exist, and which file it is. Both come from
/// the same open file, so no other one can take its place between them.
pub fn read_with_its_source(path: &Path, limit: u64) -> io::Result<(Vec<u8>, Source)> {
    must_be_regular(&fs::metadata(path)?)?;
    let (content, file) = read_open(path, limit)?;
    let source = Source {
        path: fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?,
        names: file.metadata()?.nlink(),
    };
    Ok((content, source))
}

fn must_be_regular(data: &Metadata) -> io::Result<()> {
    if data.is_file() {
        Ok(())
    } else {
        let why = "it is no regular file";
        Err(io::Error::new(io::ErrorKind::InvalidInput, why))
    }
}

fn read_open(path: &Path, limit: u64) -> io::Result<(Vec<u8>, File)> {
    // Another file can take the place now, and the open of a pipe would wait.
    let no_wait = OFlags::NONBLOCK.bits().cast_signed();
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(no_wait)
        .open(path)?;
    let metadata = file.metadata()?;
    must_be_regular(&metadata)?;
    if metadata.len() > limit {
        return Err(too_large(metadata.len(), limit));
    }
    let content = read_up_to(&file, limit)?;
    Ok((content, file))
}

fn too_large(size: u64, limit: u64) -> io::Error {
    let why = format!("it has {size} bytes, which is larger than the limit of {limit} bytes");
    io::Error::new(io::ErrorKind::FileTooLarge, why)
}

/// Read to the end, where that comes before the limit.
pub fn read_up_to(source: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    source
        .take(limit.saturating_add(1))
        .read_to_end(&mut content)?;
    if u64::try_from(content.len()).unwrap_or(u64::MAX) > limit {
        let why = format!("it is larger than {limit} bytes");
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, why));
    }
    Ok(content)
}

/// The start of an open file, up to the limit.
pub fn read_start(mut file: &File, limit: u64) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    file.rewind()?;
    file.take(limit).read_to_end(&mut content)?;
    Ok(content)
}

/// Take what another program sends, up to its end or for this long. A text above
/// the limit is taken too, and only its start comes back.
pub fn take_all(
    source: impl Read + Send + 'static,
    limit: u64,
    time: Duration,
) -> io::Result<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    let work = move || {
        let mut source = source;
        let mut content = Vec::new();
        let read = source.by_ref().take(limit).read_to_end(&mut content);
        let is_sent = sender.send(read.map(|_| content)).is_ok();
        // A writer that finds a closed pipe can stop.
        if is_sent {
            let _ = io::copy(&mut source, &mut io::sink());
        }
    };
    thread::Builder::new().spawn(work)?;
    let start = Instant::now();
    let content = receiver.recv_timeout(time);
    let content = content.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    // The reader lets go of its side at the end of the source.
    let _ = receiver.recv_timeout(time.saturating_sub(start.elapsed()));
    Ok(content)
}

/// Make an empty folder that only this user can use. What was there goes away.
pub fn create_empty_folder(path: &Path) -> io::Result<()> {
    remove_folder(path)?;
    close_folder(path).map(drop)
}

/// Remove a folder with all that it holds. It can be gone already.
pub fn remove_folder(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if !is_nothing(&error) => Err(error),
        _ => Ok(()),
    }
}

/// Whether a plain file stands there, as [`find`] looks for one.
pub fn is_there(place: &Below) -> bool {
    find(place, |_| Some(())).is_some()
}

/// What the caller finds first in the plain files that stand there. The folder
/// itself can be a link of the user, and no link below it counts. A session can
/// change what is below at each moment, so each step starts at an open folder.
pub fn find<T>(place: &Below, look: impl Fn(&File) -> Option<T>) -> Option<T> {
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::PATH | OFlags::DIRECTORY).bits().cast_signed())
        .open(&place.folder);
    find_below(&folder.ok()?.into(), &place.names, &look)
}

fn find_below<T>(
    folder: &OwnedFd,
    names: &[String],
    look: &dyn Fn(&File) -> Option<T>,
) -> Option<T> {
    let (name, rest) = names.split_first()?;
    let go_on = |name: &CStr| {
        let open = |flags: OFlags| {
            let flags = flags | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            openat(folder, name, flags, Mode::empty()).ok()
        };
        if !rest.is_empty() {
            return find_below(&open(OFlags::PATH | OFlags::DIRECTORY)?, rest, look);
        }
        // The open of a device can do something, so the look comes first.
        let data = statat(folder, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
        if FileType::from_raw_mode(data.st_mode) != FileType::RegularFile {
            return None;
        }
        let file = File::from(open(OFlags::RDONLY | OFlags::NONBLOCK)?);
        must_be_regular(&file.metadata().ok()?).ok()?;
        look(&file)
    };
    if !name.contains('*') {
        return go_on(&CString::new(name.as_str()).ok()?);
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let list = openat(folder, ".", flags, Mode::empty()).ok()?;
    let entries = Dir::read_from(list).ok()?.flatten();
    entries
        .filter(|entry| {
            let own = entry.file_name().to_str();
            own.is_ok_and(|own| !matches!(own, "." | "..") && fits(name, own))
        })
        .find_map(|entry| go_on(entry.file_name()))
}

/// What the files that stand at a place tell about the start of a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Birth {
    NoFile,
    /// When the file was made that changed last.
    At(SystemTime),
    /// The file system does not tell it, or something other than a plain file is there.
    Unknown,
}

/// Look when the file at this place was made. It opens no file to read it. A file behind
/// a link does not count, so nobody can tell its time.
pub fn birth(place: &Below) -> Birth {
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::PATH | OFlags::DIRECTORY).bits().cast_signed())
        .open(&place.folder);
    let mut look = BirthLook::default();
    match folder {
        Ok(folder) => look.below(&folder.into(), &place.names, false),
        Err(error) => look.is_unsure = !is_nothing(&error),
    }
    match look.newest {
        Some((_, born)) => born.map_or(Birth::Unknown, Birth::At),
        None if look.is_unsure => Birth::Unknown,
        None => Birth::NoFile,
    }
}

/// What a look at the files of a place found up to now.
#[derive(Default)]
struct BirthLook {
    /// When the plain file changed that changed last, and when it was made.
    newest: Option<(SystemTime, Option<SystemTime>)>,
    /// Whether something was there that does not count, or that nobody can look at.
    is_unsure: bool,
}

impl BirthLook {
    /// `is_behind_a_link` tells whether a link led to this folder.
    fn below(&mut self, folder: &OwnedFd, names: &[String], is_behind_a_link: bool) {
        let Some((name, rest)) = names.split_first() else {
            return;
        };
        if !name.contains('*') {
            match CString::new(name.as_str()) {
                Ok(name) => self.at(folder, &name, rest, is_behind_a_link),
                Err(_) => self.is_unsure = true,
            }
            return;
        }
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let list = openat(folder, ".", flags, Mode::empty()).and_then(Dir::read_from);
        let Ok(list) = list else {
            self.is_unsure = true;
            return;
        };
        for entry in list {
            let Ok(entry) = entry else {
                self.is_unsure = true;
                return;
            };
            let own = entry.file_name().to_str();
            if own.is_ok_and(|own| !matches!(own, "." | "..") && fits(name, own)) {
                self.at(folder, entry.file_name(), rest, is_behind_a_link);
            }
        }
    }

    fn at(&mut self, folder: &OwnedFd, name: &CStr, rest: &[String], is_behind_a_link: bool) {
        let open = |flags: OFlags| {
            let flags = flags | OFlags::PATH | OFlags::CLOEXEC;
            openat(folder, name, flags, Mode::empty()).map_err(io::Error::from)
        };
        let found = open(OFlags::NOFOLLOW).and_then(|found| {
            let found = File::from(found);
            let data = found.metadata()?;
            if !data.is_symlink() {
                return Ok((found, data, is_behind_a_link));
            }
            let target = File::from(open(OFlags::empty())?);
            let data = target.metadata()?;
            Ok((target, data, true))
        });
        match found {
            Ok((found, data, _)) if !rest.is_empty() && !data.is_dir() => drop(found),
            Ok((found, _, is_behind)) if !rest.is_empty() => {
                self.below(&found.into(), rest, is_behind);
            }
            Ok((_, data, false)) if data.is_file() => {
                let changed = data.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if self.newest.is_none_or(|(newest, _)| changed > newest) {
                    let born = data.created().ok();
                    // A file system with no such time can give the start of 1970.
                    let born = born.filter(|born| *born > SystemTime::UNIX_EPOCH);
                    self.newest = Some((changed, born));
                }
            }
            Ok(_) => self.is_unsure = true,
            Err(error) => self.is_unsure |= !is_nothing(&error),
        }
    }
}

/// When an open file changed last.
pub fn changed(file: &File) -> Option<SystemTime> {
    file.metadata().and_then(|data| data.modified()).ok()
}

/// Whether this user can start the file as a program.
pub fn is_program(path: &Path) -> bool {
    path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

/// Whether this user can add text at the end of a file.
pub fn can_append(path: &Path) -> bool {
    path.is_file() && rustix::fs::access(path, rustix::fs::Access::WRITE_OK).is_ok()
}

/// Create a folder and each one above it that is missing.
pub fn create_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Create a folder, or close one that is there for every other user. A link in its place
/// is an error. The result is the open folder, which no later link can replace.
pub fn close_folder(path: &Path) -> io::Result<File> {
    create_folder(path)?;
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW;
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits().cast_signed())
        .open(path)?;
    fs::set_permissions(path_of(&folder), Permissions::from_mode(0o700))?;
    Ok(folder)
}

/// The same for a folder where no session writes. The user can keep it at another place.
pub fn close_own_folder(path: &Path) -> io::Result<()> {
    create_folder(path)?;
    close_folder(&fs::canonicalize(path)?).map(drop)
}

/// Open what has this name, also a link or a socket, for a look at it and nothing more.
/// The result is `None` where nothing has the name.
pub fn open_the_name(path: &Path) -> io::Result<Option<File>> {
    let flags = OFlags::PATH | OFlags::NOFOLLOW;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits().cast_signed())
        .open(path);
    match file {
        Err(error) if is_nothing(&error) => Ok(None),
        file => file.map(Some),
    }
}

/// A path to an open file or folder, whatever stands at its first path now.
pub fn path_of(file: &File) -> PathBuf {
    format!("/proc/self/fd/{}", file.as_raw_fd()).into()
}

/// Open a file to add text at its end.
pub fn open_to_append(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

/// Write a new file, and wait until the disk has it.
pub fn write_synced(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(content)?;
    file.sync_all()
}

/// Wait until the disk has the names in a folder.
pub fn sync_folder(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

/// Whether something has this name, also a link to nothing.
pub fn is_taken(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if is_nothing(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Remove a file that can be gone already.
pub fn remove_if_any(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if !is_nothing(&error) => Err(error),
        _ => Ok(()),
    }
}

/// Whether an error says that a path names nothing.
pub fn is_nothing(error: &io::Error) -> bool {
    use io::ErrorKind::{NotADirectory, NotFound};
    matches!(error.kind(), NotFound | NotADirectory)
}

/// Remove a folder that can be gone already. One that holds something stays.
pub fn remove_empty_folder(path: &Path) -> io::Result<()> {
    match fs::remove_dir(path) {
        Err(error) if !is_nothing(&error) && error.kind() != io::ErrorKind::DirectoryNotEmpty => {
            Err(error)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES service:damaged-file-stops-only-itself
    #[test]
    fn a_file_that_goes_during_its_read_is_no_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("one.json");
        let ended = std::sync::atomic::AtomicBool::new(false);
        let errors = std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..20_000 {
                    fs::write(&file, "one").unwrap();
                    fs::remove_file(&file).unwrap();
                }
                ended.store(true, std::sync::atomic::Ordering::Relaxed);
            });
            let mut errors = 0;
            while !ended.load(std::sync::atomic::Ordering::Relaxed) {
                errors += usize::from(read(&file, BY_HAND).is_err());
            }
            errors
        });
        assert_eq!(errors, 0);
    }

    // VERIFIES tasks:writes-are-checked-first
    #[test]
    fn a_save_during_the_look_stops_the_move() {
        let root = tempfile::tempdir().unwrap();
        let [place, new, draft] = ["tasks", "new", "draft"].map(|name| root.path().join(name));
        fs::write(&new, "new").unwrap();
        fs::write(&draft, "old").unwrap();
        // Each look finds the text that it wants, and somebody saves the file in it.
        let stops = |save: &dyn Fn() -> io::Result<()>, left: Option<&str>| {
            let moved = move_over(&new, &place, || save().map(|()| true));
            assert!(!moved.unwrap());
            assert_eq!(fs::read_to_string(&place).ok().as_deref(), left);
        };
        stops(&|| fs::write(&place, "old"), Some("old"));
        // An editor puts another file there, with an equal text.
        stops(&|| fs::rename(&draft, &place), Some("old"));
        // Another one writes into the same file.
        stops(&|| fs::write(&place, "older"), Some("older"));
        stops(&|| fs::remove_file(&place), None);
        // The look finds another text.
        assert!(!move_over(&new, &place, || Ok(false)).unwrap());
        assert!(move_over(&new, &place, || Ok(true)).unwrap());
        assert_eq!(fs::read_to_string(&place).unwrap(), "new");
    }

    #[test]
    fn a_star_leads_to_each_fitting_file() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("me/projects/shop");
        fs::create_dir_all(folder.join("b.jsonl")).unwrap();
        fs::write(folder.join("a-1.jsonl"), "").unwrap();
        let is_there = |names: &str| is_there(&below(root.path(), names));
        assert!(is_there("me/projects/shop/a-1.jsonl"));
        assert!(is_there("*/projects/s*/*-1.jsonl"));
        for names in ["*/a-1.jsonl", "*/projects/*/b.jsonl", "none/*/*/a-1.jsonl"] {
            assert!(!is_there(names), "{names}");
        }
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[test]
    fn a_link_in_place_of_a_folder_changes_no_target() {
        let root = tempfile::tempdir().unwrap();
        let other = root.path().join("other");
        fs::create_dir(&other).unwrap();
        fs::set_permissions(&other, Permissions::from_mode(0o755)).unwrap();
        fs::write(other.join("text"), "one").unwrap();
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&other, &link).unwrap();
        let mode = || fs::metadata(&other).unwrap().permissions().mode() & 0o777;
        assert!(close_folder(&link).is_err());
        assert_eq!(mode(), 0o755);
        // An empty folder takes the place of the link, and the target keeps its files.
        create_empty_folder(&link).unwrap();
        assert!(!link.is_symlink() && link.is_dir());
        assert_eq!(mode(), 0o755);
        assert_eq!(fs::read(other.join("text")).unwrap(), b"one");
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[test]
    fn no_link_below_the_folder_leads_to_a_file() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let real = root.path().join("real");
        fs::create_dir_all(real.join("one")).unwrap();
        fs::create_dir(root.path().join("other")).unwrap();
        fs::write(real.join("one/a.jsonl"), "").unwrap();
        fs::write(root.path().join("other/b.jsonl"), "").unwrap();
        symlink("a.jsonl", real.join("one/c.jsonl")).unwrap();
        symlink("../other", real.join("two")).unwrap();
        // The user can put the folder itself at another place.
        let link = root.path().join("link");
        symlink(&real, &link).unwrap();
        for folder in [&real, &link] {
            assert!(is_there(&below(folder, "*/a.jsonl")));
            for names in ["one/c.jsonl", "*/c.jsonl", "two/b.jsonl", "*/b.jsonl"] {
                assert!(!is_there(&below(folder, names)), "{names}");
            }
        }
        // A star is no way up.
        assert!(!is_there(&below(&real, "*/other/b.jsonl")));
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[test]
    fn only_a_plain_file_tells_when_it_was_made() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let real = root.path().join("real");
        fs::create_dir_all(real.join("one/d.jsonl")).unwrap();
        fs::create_dir(root.path().join("other")).unwrap();
        fs::write(root.path().join("other/b.jsonl"), "").unwrap();
        let before = SystemTime::now() - Duration::from_secs(1);
        let file = real.join("one/a.jsonl");
        fs::write(&file, "").unwrap();
        // The time of the last change says nothing about the start.
        let changed = File::options().append(true).open(&file).unwrap();
        changed
            .set_modified(before - Duration::from_hours(1))
            .unwrap();
        symlink("a.jsonl", real.join("one/c.jsonl")).unwrap();
        symlink("nothing", real.join("one/e.jsonl")).unwrap();
        symlink("../other", real.join("two")).unwrap();
        let birth_of = |names: &str| birth(&below(&real, names));
        for names in ["one/a.jsonl", "*/a.jsonl", "*/*.jsonl"] {
            assert!(
                matches!(birth_of(names), Birth::At(time) if time > before),
                "{names}"
            );
        }
        for names in [
            "one/c.jsonl",
            "*/c.jsonl",
            "one/d.jsonl",
            "two/b.jsonl",
            "*/b.jsonl",
        ] {
            assert_eq!(birth_of(names), Birth::Unknown, "{names}");
        }
        for names in [
            "one/f.jsonl",
            "one/e.jsonl",
            "*/f.jsonl",
            "none/a.jsonl",
            "*/a.jsonl/f",
        ] {
            assert_eq!(birth_of(names), Birth::NoFile, "{names}");
        }
        // Of several files, the one that changed last tells it, whatever their order is.
        let first = birth_of("one/a.jsonl");
        std::thread::sleep(Duration::from_millis(20));
        fs::create_dir(real.join("six")).unwrap();
        let other = real.join("six/a.jsonl");
        fs::write(&other, "").unwrap();
        let second = birth_of("six/a.jsonl");
        assert_ne!(first, second);
        let changed = File::options().append(true).open(&other).unwrap();
        for (hours, newest) in [(2, first), (0, second)] {
            changed
                .set_modified(before - Duration::from_hours(hours))
                .unwrap();
            assert_eq!(birth_of("*/a.jsonl"), newest);
        }
        let no_folder = root.path().join("none");
        assert_eq!(birth(&below(&no_folder, "*/a.jsonl")), Birth::NoFile);
    }

    fn below(folder: &Path, names: &str) -> Below {
        Below {
            folder: folder.display().to_string(),
            names: names.split('/').map(str::to_owned).collect(),
        }
    }
}
