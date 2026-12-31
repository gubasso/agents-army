//! The files with the failures that no service took: the log, and `failures.log` in the
//! scratch folder of a soldier. A soldier can write anything into its own one.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::SystemTime;

use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, openat, renameat, statat};

use super::files;

/// The file in the scratch folder of a soldier.
pub const NAME: &str = "failures.log";

/// The most bytes of such a file that the service reads.
pub const LARGEST: u64 = 64 * 1024;

/// Add a line at the end of a file whose folder exists.
pub fn append(file: &Path, line: &str) -> io::Result<()> {
    files::open_to_append(file)?.write_all(line.as_bytes())
}

/// Add a line to the file of a soldier. The service reads only the start of a larger
/// file, so such a file grows no more.
pub fn append_in_the_scratch(folder: &Path, line: &str) -> io::Result<()> {
    let mut file = files::open_to_append(&folder.join(NAME))?;
    if file.metadata()?.len() > LARGEST {
        return Ok(());
    }
    file.write_all(line.as_bytes())
}

/// Move the file of a soldier to a new place. The result is false where no plain file
/// is there. No step follows a link of the soldier.
pub fn move_out(scratch: &Path, soldier: &str, to: &Path) -> io::Result<bool> {
    let nothing = |error: rustix::io::Errno| {
        let error = io::Error::from(error);
        if files::is_nothing(&error) {
            Ok(false)
        } else {
            Err(error)
        }
    };
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folder = match openat(CWD, scratch.join(soldier), flags, Mode::empty()) {
        Ok(folder) => folder,
        Err(error) => return nothing(error),
    };
    let data = match statat(&folder, NAME, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(data) => data,
        Err(error) => return nothing(error),
    };
    // A second name can belong to a file of another place.
    if FileType::from_raw_mode(data.st_mode) != FileType::RegularFile || data.st_nlink != 1 {
        let why = "it is no plain file";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    }
    renameat(&folder, NAME, CWD, to).or_else(|error| nothing(error).map(|_| ()))?;
    Ok(true)
}

/// The start of a file with failures.
pub struct Start {
    /// It has one byte more than the limit where the file is larger.
    pub bytes: Vec<u8>,
    /// The time of the last change.
    pub changed: SystemTime,
    /// The number of the file, which stays after a move.
    pub file: u64,
}

impl Start {
    fn of(file: &File) -> io::Result<Self> {
        let data = file.metadata()?;
        Ok(Self {
            bytes: files::read_start(file, LARGEST + 1)?,
            changed: data.modified()?,
            file: number_of(&data),
        })
    }
}

/// A number that no other file gets. The file system gives the number of a removed file to
/// a new one, so the time when the file was made is a part of it.
fn number_of(data: &fs::Metadata) -> u64 {
    let made = data.created().ok();
    let made = made.and_then(|made| made.duration_since(SystemTime::UNIX_EPOCH).ok());
    let made = made.map_or(0, |made| {
        made.as_secs()
            .wrapping_mul(1_000_000_000)
            .wrapping_add(u64::from(made.subsec_nanos()))
    });
    data.ino().rotate_left(32) ^ made
}

/// The start of a moved file. The result is `None` where it is no plain file.
pub fn read_moved(file: &Path) -> io::Result<Option<Start>> {
    // Another thing can take the place between the look and the move.
    if !fs::symlink_metadata(file)?.is_file() {
        return Ok(None);
    }
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed();
    let open = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(file)?;
    Start::of(&open).map(Some)
}

/// The start of a file that stays in its folder, as [`read_moved`] gives it. The result is
/// `None` where no plain file is there. No step follows a link.
pub fn read_in_place(folder: &Path, name: &str) -> io::Result<Option<Start>> {
    let flags = OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let of_the_folder = flags | OFlags::PATH | OFlags::DIRECTORY;
    let open = openat(CWD, folder, of_the_folder, Mode::empty()).and_then(|folder| {
        let flags = flags | OFlags::RDONLY | OFlags::NONBLOCK;
        openat(&folder, name, flags, Mode::empty())
    });
    let file = match open.map_err(io::Error::from) {
        Ok(file) => File::from(file),
        Err(error) if files::is_nothing(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let data = file.metadata()?;
    // A second name can belong to a file of another place.
    if !data.is_file() || data.nlink() != 1 {
        return Ok(None);
    }
    Start::of(&file).map(Some)
}

/// Remove what is no plain file, and nothing that a link leads to.
pub fn remove_moved(file: &Path) -> io::Result<()> {
    if fs::symlink_metadata(file)?.is_dir() {
        fs::remove_dir_all(file)
    } else {
        fs::remove_file(file)
    }
}

/// The lines of one look at the log.
#[derive(Debug, PartialEq, Eq)]
pub struct Log {
    /// Each line with the place after it.
    pub lines: Vec<(u64, String)>,
    /// The place after the last whole line.
    pub end: u64,
    /// The number of the file.
    pub file: u64,
}

/// The whole lines after a place in the log that `counts` accepts. A log that is shorter
/// than the place is a new one.
pub fn read_log(file: &Path, place: u64, counts: impl Fn(&str) -> bool) -> io::Result<Log> {
    let mut file = File::open(file)?;
    let data = file.metadata()?;
    let mut place = if data.len() < place { 0 } else { place };
    file.seek(SeekFrom::Start(place))?;
    let mut reader = BufReader::new(file);
    let mut found = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let length = reader.read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            return Ok(Log {
                lines: found,
                end: place,
                file: number_of(&data),
            });
        }
        place += u64::try_from(length).unwrap_or(0);
        let text = String::from_utf8_lossy(&line);
        if counts(&text) {
            found.push((place, text.into_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::time::{Duration, Instant};

    use super::*;

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn only_a_plain_file_leaves_the_folder_of_a_soldier() {
        let root = tempfile::tempdir().unwrap();
        let (scratch, to) = (root.path().join("scratch"), root.path().join("moved"));
        fs::create_dir_all(scratch.join("one")).unwrap();
        let own = scratch.join("one").join(NAME);
        let secret = root.path().join("secret");
        fs::write(&secret, "secret").unwrap();
        let out = |soldier: &str| move_out(&scratch, soldier, &to);
        let read = |soldier: &str| read_in_place(&scratch.join(soldier), NAME);
        let reads_nothing = || !matches!(read("one"), Ok(Some(_)));
        assert!(!out("one").unwrap());
        assert!(!out("none").unwrap());
        assert!(read("one").unwrap().is_none());
        assert!(read("none").unwrap().is_none());

        symlink(&secret, &own).unwrap();
        assert!(out("one").is_err());
        assert!(reads_nothing());
        fs::remove_file(&own).unwrap();
        fs::hard_link(&secret, &own).unwrap();
        assert!(out("one").is_err());
        assert!(reads_nothing());
        fs::remove_file(&own).unwrap();
        fs::create_dir(&own).unwrap();
        assert!(out("one").is_err());
        assert!(reads_nothing());
        fs::remove_dir(&own).unwrap();
        rustix::fs::mknodat(CWD, &own, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
        assert!(out("one").is_err());
        assert!(reads_nothing());
        fs::remove_file(&own).unwrap();
        // The folder of the soldier is a link.
        symlink(scratch.join("one"), scratch.join("two")).unwrap();
        append_in_the_scratch(&scratch.join("one"), "a\n").unwrap();
        assert!(!out("two").unwrap_or(false));
        assert!(!to.exists());
        assert!(!matches!(read("two"), Ok(Some(_))));
        assert_eq!(read("one").unwrap().unwrap().bytes, b"a\n");

        assert!(out("one").unwrap());
        assert!(!own.exists());
        assert_eq!(read_moved(&to).unwrap().unwrap().bytes, b"a\n");
        assert_eq!(fs::read(&secret).unwrap(), b"secret");
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn a_link_at_the_new_place_is_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let (secret, link) = (root.path().join("secret"), root.path().join("link"));
        fs::write(&secret, "secret").unwrap();
        symlink(&secret, &link).unwrap();
        assert!(read_moved(&link).unwrap().is_none());
        remove_moved(&link).unwrap();
        assert!(!link.is_symlink());
        assert_eq!(fs::read(&secret).unwrap(), b"secret");
        let folder = root.path().join("folder");
        fs::create_dir(&folder).unwrap();
        assert!(read_moved(&folder).unwrap().is_none());
        remove_moved(&folder).unwrap();
        assert!(!folder.exists());
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn a_large_file_grows_no_more() {
        let root = tempfile::tempdir().unwrap();
        let largest = usize::try_from(LARGEST).unwrap();
        let own = root.path().join(NAME);
        fs::write(&own, "x".repeat(largest)).unwrap();
        append_in_the_scratch(root.path(), "one\n").unwrap();
        append_in_the_scratch(root.path(), "two\n").unwrap();
        assert_eq!(fs::read(&own).unwrap().len(), largest + 4);
        assert_eq!(read_moved(&own).unwrap().unwrap().bytes.len(), largest + 1);
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_new_file_has_another_number() {
        let root = tempfile::tempdir().unwrap();
        let (own, moved) = (root.path().join(NAME), root.path().join("moved"));
        let number = |file: &Path| number_of(&fs::metadata(file).unwrap());
        fs::write(&own, "one\n").unwrap();
        let first = number(&own);
        append(&own, "two\n").unwrap();
        fs::rename(&own, &moved).unwrap();
        assert_eq!(number(&moved), first);
        fs::remove_file(&moved).unwrap();
        // The next file can get the place of the removed one. The clock of a file system
        // has steps of some milliseconds.
        let start = Instant::now();
        loop {
            fs::write(&own, "one\n").unwrap();
            if number(&own) != first {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            fs::remove_file(&own).unwrap();
        }
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn each_line_of_the_log_is_read_once() {
        let root = tempfile::tempdir().unwrap();
        let log = root.path().join("service.log");
        let read = |place| {
            let found = read_log(&log, place, |line| line.starts_with('f')).unwrap();
            let lines = found.lines.into_iter();
            let lines: Vec<String> = lines.map(|(end, line)| format!("{end} {line}")).collect();
            (lines, found.end)
        };
        fs::write(&log, "f1\nother\nf2\nf3").unwrap();
        let (lines, place) = read(0);
        assert_eq!(
            (lines, place),
            (vec!["3 f1".to_owned(), "12 f2".to_owned()], 12)
        );
        // The writer did not end this line yet.
        append(&log, " more\n").unwrap();
        assert_eq!(read(place), (vec!["20 f3 more".to_owned()], 20));
        assert_eq!(read(20), (Vec::new(), 20));
        fs::write(&log, "f4\n").unwrap();
        assert_eq!(read(20), (vec!["3 f4".to_owned()], 3));
    }
}
