//! The sockets between a command and the service.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use tokio::net::UnixListener;

use super::files;

/// The most bytes that the address of a socket can have.
const LONGEST: usize = 107;

/// How long a call with no limit of its own tries to connect.
const TO_CONNECT: Duration = Duration::from_secs(5);

/// The pause between two tries to connect to a listener with a full queue.
const FULL_QUEUE: Duration = Duration::from_millis(10);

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

/// Connect with no wait. The queue of a listener that takes no caller can be full, and
/// the error is then of the kind `WouldBlock`.
fn connect_now(socket: &Path) -> io::Result<UnixStream> {
    let short = Short::of(socket)?;
    let flags = SocketFlags::NONBLOCK | SocketFlags::CLOEXEC;
    let own = net::socket_with(AddressFamily::UNIX, SocketType::STREAM, flags, None)?;
    net::connect(&own, &SocketAddrUnix::new(&short.path)?)?;
    let stream = UnixStream::from(own);
    stream.set_nonblocking(false)?;
    Ok(stream)
}

fn connect_until(socket: &Path, end: Instant) -> io::Result<UnixStream> {
    loop {
        match connect_now(socket) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= end {
                    let why = "it takes no caller";
                    return Err(io::Error::new(io::ErrorKind::TimedOut, why));
                }
                sleep(FULL_QUEUE);
            }
            result => return result,
        }
    }
}

/// Whether somebody listens there. It never waits: a listener with a full queue is a
/// listener too.
pub fn has_a_listener(socket: &Path) -> bool {
    connect_now(socket).map_or_else(|error| error.kind() == io::ErrorKind::WouldBlock, |_| true)
}

/// Send one request, and read the answer to its end. An error of the kind
/// `NotFound` or `ConnectionRefused` says that nobody listens. With a limit, a
/// listener that takes no caller or is silent for so long is an error. Without one, only
/// the answer can take for ever.
pub fn ask(socket: &Path, request: &[u8], limit: Option<Duration>) -> io::Result<Vec<u8>> {
    let mut stream = connect_until(socket, Instant::now() + limit.unwrap_or(TO_CONNECT))?;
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
    /// Connect with no wait, so that the caller can look at something else between two
    /// tries.
    pub fn start(socket: &Path, request: &[u8]) -> io::Result<Self> {
        let mut stream = connect_now(socket)?;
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

    #[test]
    fn a_listener_that_takes_no_caller_ends_no_limit() {
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("sock");
        let own = net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
        net::bind(&own, &SocketAddrUnix::new(&socket).unwrap()).unwrap();
        net::listen(&own, 0).unwrap();
        // Nobody takes these callers, so the queue is full after them.
        let mut waiting = Vec::new();
        while let Ok(stream) = connect_now(&socket) {
            waiting.push(stream);
        }
        assert!(!waiting.is_empty());
        assert!(has_a_listener(&socket));
        let error = ask(&socket, b"", Some(Duration::from_millis(50))).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(LongCall::start(&socket, b"").is_err());
        // The queue has a place again, and only the answer is missing.
        drop(net::accept(&own).unwrap());
        let error = ask(&socket, b"", Some(Duration::from_millis(50))).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert!(connect_now(&socket).is_err());
    }

    #[tokio::test]
    async fn a_long_path_works_too() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("a".repeat(120));
        let socket = folder.join("sock");
        let error = ask(&socket, b"", None).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let _listener = listen(&socket).unwrap();
        assert!(connect_now(&socket).is_ok());
        let error = listen(&socket).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    }
}
