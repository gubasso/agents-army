//! The sockets between a command and the service.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use tokio::net::UnixListener;

use super::files;

/// The most bytes that the address of a socket can have.
const LONGEST: usize = 107;

/// A path to a socket that fits into an address.
struct Short {
    path: PathBuf,
    /// The open folder that the path goes through.
    _folder: Option<File>,
}

impl Short {
    /// A longer path goes through the number of its open folder.
    fn of(socket: &Path) -> io::Result<Self> {
        let whole = || Self {
            path: socket.to_owned(),
            _folder: None,
        };
        if socket.as_os_str().len() <= LONGEST {
            return Ok(whole());
        }
        let (Some(folder), Some(name)) = (socket.parent(), socket.file_name()) else {
            return Ok(whole());
        };
        let folder = File::open(folder)?;
        let number = folder.as_raw_fd();
        Ok(Self {
            path: Path::new(&format!("/proc/self/fd/{number}")).join(name),
            _folder: Some(folder),
        })
    }
}

fn connect(socket: &Path) -> io::Result<UnixStream> {
    let short = Short::of(socket)?;
    UnixStream::connect(&short.path)
}

/// Whether somebody listens there. It never waits: a listener that takes no caller
/// has a full queue, and it is a listener too.
pub fn has_a_listener(socket: &Path) -> bool {
    let look = || -> io::Result<()> {
        let short = Short::of(socket)?;
        let flags = SocketFlags::NONBLOCK | SocketFlags::CLOEXEC;
        let own = net::socket_with(AddressFamily::UNIX, SocketType::STREAM, flags, None)?;
        net::connect(&own, &SocketAddrUnix::new(&short.path)?)?;
        Ok(())
    };
    look().map_or_else(|error| error.kind() == io::ErrorKind::WouldBlock, |()| true)
}

/// Send one request, and read the answer to its end. An error of the kind
/// `NotFound` or `ConnectionRefused` says that nobody listens. With a limit, a
/// listener that is silent for so long is an error.
pub fn ask(socket: &Path, request: &[u8], limit: Option<Duration>) -> io::Result<Vec<u8>> {
    let mut stream = connect(socket)?;
    stream.set_read_timeout(limit)?;
    stream.set_write_timeout(limit)?;
    stream.write_all(request)?;
    stream.shutdown(Shutdown::Write)?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(answer)
}

/// A connection where the answer can take for ever, and a second line follows it.
pub struct LongCall(BufReader<UnixStream>);

impl LongCall {
    pub fn start(socket: &Path, request: &[u8]) -> io::Result<Self> {
        let mut stream = connect(socket)?;
        stream.write_all(request)?;
        Ok(Self(BufReader::new(stream)))
    }

    /// The next line. It is empty where the listener went away.
    pub fn answer(&mut self) -> io::Result<Vec<u8>> {
        let mut line = Vec::new();
        self.0.read_until(b'\n', &mut line)?;
        Ok(line)
    }

    pub fn say(&mut self, line: &[u8]) -> io::Result<()> {
        self.0.get_mut().write_all(line)
    }
}

impl AsFd for LongCall {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.get_ref().as_fd()
    }
}

/// Whether somebody listens on the socket that `listen` got.
pub fn is_in_use(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::AddrInUse
}

/// Open a socket that only this user can reach. An old one that nobody uses
/// goes away, and one with a listener stays.
pub fn listen(socket: &Path) -> io::Result<UnixListener> {
    if let Some(folder) = socket.parent() {
        files::close_folder(folder)?;
    }
    if has_a_listener(socket) {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    files::remove_if_any(socket)?;
    let short = Short::of(socket)?;
    let listener = UnixListener::bind(&short.path)?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_long_path_works_too() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("a".repeat(120));
        let socket = folder.join("sock");
        let error = ask(&socket, b"", None).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let _listener = listen(&socket).unwrap();
        assert!(connect(&socket).is_ok());
        let error = listen(&socket).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    }
}
