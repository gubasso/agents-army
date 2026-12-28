//! Reads and writes files. Each new file and folder belongs to the user alone.

use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;
use serde::{Deserialize, Serialize};

/// The size of the largest file that a person writes for the program.
pub const BY_HAND: u64 = 1024 * 1024;

/// The content of a file, or `None` where no file is. A pipe, a device, and a
/// file above the limit are errors, so no path can block the caller.
pub fn read(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    match fs::metadata(path) {
        Ok(data) => must_be_regular(&data)?,
        // A link to nothing is a file that nobody can read.
        Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    }
    let (content, _) = read_open(path, limit)?;
    Ok(Some(content))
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
    must_be_regular(&file.metadata()?)?;
    let content = read_up_to(&file, limit)?;
    Ok((content, file))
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

/// Make an empty folder that only this user can use. What was there goes away.
pub fn create_empty_folder(path: &Path) -> io::Result<()> {
    remove_folder(path)?;
    close_folder(path)
}

/// Remove a folder with all that it holds. It can be gone already.
pub fn remove_folder(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if !is_nothing(&error) => Err(error),
        _ => Ok(()),
    }
}

/// Whether this user can start the file as a program.
pub fn is_program(path: &Path) -> bool {
    path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

/// Create a folder and each one above it that is missing.
pub fn create_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Create a folder, or close one that is there for every other user.
pub fn close_folder(path: &Path) -> io::Result<()> {
    create_folder(path)?;
    fs::set_permissions(path, Permissions::from_mode(0o700))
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
