//! The sockets between a command and the service.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::fs::FileTypeExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::fs::{Mode, fchmod};
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use tokio::net::UnixListener;

use super::files;

/// The most bytes that the address of a socket can have.
const LONGEST: usize = 107;

/// How long a call with no limit of its own tries to connect.
const TO_CONNECT: Duration = Duration::from_secs(5);

/// The most callers that wait for their turn.
const QUEUE: i32 = 1024;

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
        Ok(Self {
            path: files::path_of(&folder).join(name),
            _folder: Some(folder),
        })
    }
}

/// Connect with no wait. The queue of a listener that takes no caller can be full, and
/// the error is then of the kind `WouldBlock`.
pub fn connect_now(socket: &Path) -> io::Result<UnixStream> {
    let short = Short::of(socket)?;
    let flags = SocketFlags::NONBLOCK | SocketFlags::CLOEXEC;
    let own = net::socket_with(AddressFamily::UNIX, SocketType::STREAM, flags, None)?;
    net::connect(&own, &SocketAddrUnix::new(&short.path)?)?;
    let stream = UnixStream::from(own);
    stream.set_nonblocking(false)?;
    Ok(stream)
}

/// Connect, and wait for a place in the queue of the listener until this time.
pub fn connect_until(socket: &Path, end: Instant) -> io::Result<UnixStream> {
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
        files::close_own_folder(folder)?;
    }
    listen_at(socket)
}

/// The same in the folder of a session. The session can write there, so each step starts
/// at the open folder, and none follows a link.
pub fn listen_for_a_session(socket: &Path) -> io::Result<UnixListener> {
    let (Some(folder), Some(name)) = (socket.parent(), socket.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let folder = files::close_folder(folder)?;
    listen_at(&files::path_of(&folder).join(name))
}

fn listen_at(socket: &Path) -> io::Result<UnixListener> {
    // The connect goes through the open file, so no link leads it to another socket.
    if let Some(old) = files::open_the_name(socket)?
        && old.metadata()?.file_type().is_socket()
        && has_a_listener(&files::path_of(&old))
    {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    files::remove_if_any(socket)?;
    let short = Short::of(socket)?;
    let flags = SocketFlags::NONBLOCK | SocketFlags::CLOEXEC;
    let own = net::socket_with(AddressFamily::UNIX, SocketType::STREAM, flags, None)?;
    // The file of the socket gets this mode, so at no moment another user reaches it.
    fchmod(&own, Mode::from_raw_mode(0o600))?;
    net::bind(&own, &SocketAddrUnix::new(&short.path)?)?;
    net::listen(&own, QUEUE)?;
    UnixListener::from_std(own.into())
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

    // VERIFIES service:file-is-read-as-the-caller
    #[tokio::test]
    async fn a_link_in_place_of_a_socket_changes_no_target() {
        use std::fs::{self, Permissions};
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let mode_of = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode();
        let home = tempfile::tempdir().unwrap();
        let other = home.path().join("other");
        fs::write(&other, "one").unwrap();
        fs::set_permissions(&other, Permissions::from_mode(0o640)).unwrap();
        let socket = home.path().join("one/sock");
        fs::create_dir(home.path().join("one")).unwrap();
        symlink(&other, &socket).unwrap();
        let _listener = listen_for_a_session(&socket).unwrap();
        assert_eq!(mode_of(&socket) & 0o777, 0o600);
        assert!(connect_now(&socket).is_ok());
        assert_eq!(mode_of(&other) & 0o777, 0o640);
        assert_eq!(fs::read(&other).unwrap(), b"one");

        // A session can put a link in place of its folder too.
        let folder = home.path().join("two");
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, Permissions::from_mode(0o755)).unwrap();
        let link = home.path().join("link");
        symlink(&folder, &link).unwrap();
        assert!(listen_for_a_session(&link.join("sock")).is_err());
        assert_eq!(mode_of(&folder) & 0o777, 0o755);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    // VERIFIES service:file-is-read-as-the-caller
    #[tokio::test]
    async fn a_link_to_another_listener_gives_it_no_call() {
        let home = tempfile::tempdir().unwrap();
        let place = home.path().join("other");
        let other = std::os::unix::net::UnixListener::bind(&place).unwrap();
        other.set_nonblocking(true).unwrap();
        let socket = home.path().join("one/sock");
        std::fs::create_dir(home.path().join("one")).unwrap();
        std::os::unix::fs::symlink(&place, &socket).unwrap();
        let own = listen_for_a_session(&socket).unwrap();
        let call = other.accept().map(drop).unwrap_err();
        assert_eq!(call.kind(), io::ErrorKind::WouldBlock);
        let _caller = connect_now(&socket).unwrap();
        let _ = own.accept().await.unwrap();
        assert!(place.exists());
        // A listener of the session itself still counts.
        let error = listen_for_a_session(&socket).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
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
