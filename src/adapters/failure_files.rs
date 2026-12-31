//! The files with the failures that no service took: the log, and `failures.log` in the
//! scratch folder of a session. A session can write anything into its own one.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::SystemTime;

use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, openat, renameat, statat};

use super::files;

/// The file in the scratch folder of a session.
pub const NAME: &str = "failures.log";

/// The most bytes of such a file that the service reads.
pub const LARGEST: u64 = 64 * 1024;

/// Add a line at the end of a file whose folder exists.
pub fn append(file: &Path, line: &str) -> io::Result<()> {
    files::open_to_append(file)?.write_all(line.as_bytes())
}

/// Add a line to the file of a session. The service reads only the start of a larger
/// file, so such a file grows no more.
pub fn append_in_the_scratch(folder: &Path, line: &str) -> io::Result<()> {
    let mut file = files::open_to_append(&folder.join(NAME))?;
    if file.metadata()?.len() > LARGEST {
        return Ok(());
    }
    file.write_all(line.as_bytes())
}

/// Move the file of a session to a new place. The result is false where no plain file
/// is there. No step follows a link of the session.
pub fn move_out(scratch: &Path, session: &str, to: &Path) -> io::Result<bool> {
    let nothing = |error: rustix::io::Errno| {
        let error = io::Error::from(error);
        if files::is_nothing(&error) {
            Ok(false)
        } else {
            Err(error)
        }
    };
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folder = match openat(CWD, scratch.join(session), flags, Mode::empty()) {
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

/// The start of a moved file, with one byte more than the limit where it is larger, and the
/// time of its last change. The result is `None` where it is no plain file.
pub fn read_moved(file: &Path) -> io::Result<Option<(Vec<u8>, SystemTime)>> {
    // Another thing can take the place between the look and the move.
    if !fs::symlink_metadata(file)?.is_file() {
        return Ok(None);
    }
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed();
    let open = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(file)?;
    let start = files::read_start(&open, LARGEST + 1)?;
    Ok(Some((start, open.metadata()?.modified()?)))
}

/// The start of a file that stays in its folder, as [`read_moved`] gives it. The result is
/// `None` where no plain file is there. No step follows a link.
pub fn read_in_place(folder: &Path, name: &str) -> io::Result<Option<(Vec<u8>, SystemTime)>> {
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
    let start = files::read_start(&file, LARGEST + 1)?;
    Ok(Some((start, data.modified()?)))
}

/// Remove what is no plain file, and nothing that a link leads to.
pub fn remove_moved(file: &Path) -> io::Result<()> {
    if fs::symlink_metadata(file)?.is_dir() {
        fs::remove_dir_all(file)
    } else {
        fs::remove_file(file)
    }
}

/// The whole lines after a place in the log that `counts` accepts, and the place after
/// the last whole line. A log that is shorter than the place is a new one.
pub fn read_log(
    file: &Path,
    place: u64,
    counts: impl Fn(&str) -> bool,
) -> io::Result<(Vec<String>, u64)> {
    let mut file = File::open(file)?;
    let mut place = if file.metadata()?.len() < place {
        0
    } else {
        place
    };
    file.seek(SeekFrom::Start(place))?;
    let mut reader = BufReader::new(file);
    let mut found = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let length = reader.read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            return Ok((found, place));
        }
        place += u64::try_from(length).unwrap_or(0);
        let text = String::from_utf8_lossy(&line);
        if counts(&text) {
            found.push(text.into_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn only_a_plain_file_leaves_the_folder_of_a_session() {
        let root = tempfile::tempdir().unwrap();
        let (scratch, to) = (root.path().join("scratch"), root.path().join("moved"));
        fs::create_dir_all(scratch.join("one")).unwrap();
        let own = scratch.join("one").join(NAME);
        let secret = root.path().join("secret");
        fs::write(&secret, "secret").unwrap();
        let out = |session: &str| move_out(&scratch, session, &to);
        let read = |session: &str| read_in_place(&scratch.join(session), NAME);
        let reads_nothing = || !matches!(read("one"), Ok(Some(_)));
        assert!(!out("one").unwrap());
        assert!(!out("none").unwrap());
        assert_eq!(read("one").unwrap(), None);
        assert_eq!(read("none").unwrap(), None);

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
        // The folder of the session is a link.
        symlink(scratch.join("one"), scratch.join("two")).unwrap();
        append_in_the_scratch(&scratch.join("one"), "a\n").unwrap();
        assert!(!out("two").unwrap_or(false));
        assert!(!to.exists());
        assert!(!matches!(read("two"), Ok(Some(_))));
        assert_eq!(read("one").unwrap().unwrap().0, b"a\n");

        assert!(out("one").unwrap());
        assert!(!own.exists());
        assert_eq!(read_moved(&to).unwrap().unwrap().0, b"a\n");
        assert_eq!(fs::read(&secret).unwrap(), b"secret");
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn a_link_at_the_new_place_is_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let (secret, link) = (root.path().join("secret"), root.path().join("link"));
        fs::write(&secret, "secret").unwrap();
        symlink(&secret, &link).unwrap();
        assert_eq!(read_moved(&link).unwrap(), None);
        remove_moved(&link).unwrap();
        assert!(!link.is_symlink());
        assert_eq!(fs::read(&secret).unwrap(), b"secret");
        let folder = root.path().join("folder");
        fs::create_dir(&folder).unwrap();
        assert_eq!(read_moved(&folder).unwrap(), None);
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
        assert_eq!(read_moved(&own).unwrap().unwrap().0.len(), largest + 1);
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn each_line_of_the_log_is_read_once() {
        let root = tempfile::tempdir().unwrap();
        let log = root.path().join("service.log");
        let read = |place| read_log(&log, place, |line| line.starts_with('f')).unwrap();
        fs::write(&log, "f1\nother\nf2\nf3").unwrap();
        let (lines, place) = read(0);
        assert_eq!((lines, place), (vec!["f1".to_owned(), "f2".to_owned()], 12));
        // The writer did not end this line yet.
        append(&log, " more\n").unwrap();
        assert_eq!(read(place), (vec!["f3 more".to_owned()], 20));
        assert_eq!(read(20), (Vec::new(), 20));
        fs::write(&log, "f4\n").unwrap();
        assert_eq!(read(20), (vec!["f4".to_owned()], 3));
    }
}
