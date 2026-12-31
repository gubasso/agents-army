//! The sockets between a command and the service.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader, BufWriter, IntoInnerError, Read, Seek as _, Write};
use std::os::unix::fs::FileTypeExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::fs::{Mode, fchmod};
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use tempfile::SpooledTempFile;
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt as _, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _,
};
use tokio::net::UnixListener;
use tokio::time::{timeout, timeout_at};

use super::files;

/// The most bytes that the address of a socket can have.
const LONGEST: usize = 107;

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

/// One call to a listener. Each limit is a moment, and an error of the kind `TimedOut`
/// says that it came.
pub struct Call {
    stream: BufReader<UnixStream>,
    /// How much of the request the listener has.
    sent: usize,
    /// The part of the next line that is there.
    line: Vec<u8>,
}

impl Call {
    /// Connect. An error of the kind `NotFound` or `ConnectionRefused` says that nobody
    /// listens.
    pub fn connect(socket: &Path, end: Instant) -> io::Result<Self> {
        Ok(Self {
            stream: BufReader::new(connect_until(socket, end)?),
            sent: 0,
            line: Vec::new(),
        })
    }

    /// Send the request. After the moment `end`, a later call goes on with the rest of it.
    pub fn send(&mut self, request: &[u8], end: Instant) -> io::Result<()> {
        while self.sent < request.len() {
            let stream = self.stream.get_mut();
            stream.set_write_timeout(Some(left_until(end)?))?;
            match stream.write(&request[self.sent..]) {
                Ok(taken) => self.sent += taken,
                // The listener can refuse the call before it takes the whole request. Its
                // line then says why.
                Err(error) if went_away(&error) => break,
                Err(error) if is_a_pause(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// The next line. It has no end where the listener went away before that. After the
    /// moment `end`, a later call goes on with the same line.
    pub fn line(&mut self, end: Option<Instant>) -> io::Result<Vec<u8>> {
        while !self.line.ends_with(b"\n") {
            let left = end.map(left_until).transpose()?;
            self.stream.get_ref().set_read_timeout(left)?;
            let part = match self.stream.fill_buf() {
                Ok(part) => part,
                Err(error) if went_away(&error) => break,
                Err(error) if is_a_pause(&error) => continue,
                Err(error) => return Err(error),
            };
            if part.is_empty() {
                break;
            }
            let end = part.iter().position(|byte| *byte == b'\n');
            let taken = end.map_or(part.len(), |end| end + 1);
            self.line.extend_from_slice(&part[..taken]);
            self.stream.consume(taken);
        }
        Ok(std::mem::take(&mut self.line))
    }

    pub fn say(&mut self, line: &[u8]) -> io::Result<()> {
        self.stream.get_mut().write_all(line)
    }

    /// The process that listens, where this process can see it.
    pub fn listener(&self) -> Option<u32> {
        let stream = self.stream.get_ref().try_clone().ok()?;
        stream.set_nonblocking(true).ok()?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .ok()?;
        let _inside = runtime.enter();
        let peer = tokio::net::UnixStream::from_std(stream).ok()?.peer_cred();
        // The number is zero where the listener is outside the namespace of this process.
        let pid = peer.ok()?.pid().filter(|pid| *pid > 0)?;
        u32::try_from(pid).ok()
    }
}

fn left_until(end: Instant) -> io::Result<Duration> {
    let left = end.saturating_duration_since(Instant::now());
    if left.is_zero() {
        let why = "it gives no answer";
        return Err(io::Error::new(io::ErrorKind::TimedOut, why));
    }
    Ok(left)
}

/// Whether a read or a write ended with no result, such as at its own limit.
fn is_a_pause(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

/// Whether the listener closed the connection of a call.
fn went_away(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::NotConnected
    )
}

/// The most bytes of a request, without the end of its line.
pub const LARGEST_REQUEST: u64 = 16 * 1024 * 1024;

/// How long a request can take to arrive whole with its release, and a caller to take
/// nothing of an answer. The clock of both stands still while the host sleeps.
const PATIENCE: Duration = Duration::from_secs(30);

/// How much of a request or of an answer is in memory before the rest goes into a file.
/// An answer has it twice: as a part on its way, and as an answer that needs no file.
/// Together, they are not above 1 MiB.
const PART: usize = 512 * 1024;

/// What a listener got.
#[derive(Debug, PartialEq, Eq)]
pub enum Arrived {
    /// The line of the request, with its end.
    Whole(Vec<u8>),
    TooLarge,
    /// The caller went away before the end of its request.
    Cut,
    TooSlow,
}

/// When a request that begins now has to be there with its release.
pub fn end_of_a_request() -> tokio::time::Instant {
    tokio::time::Instant::now() + PATIENCE
}

/// Confirm a request that arrived, and wait until its caller releases it. A caller that
/// went away or says something else releases nothing.
pub async fn is_released(
    stream: &mut (impl AsyncBufRead + AsyncWrite + Unpin),
    confirmation: &[u8],
    release: &[u8],
    end: tokio::time::Instant,
) -> bool {
    let mut said = vec![0; release.len()];
    let exchange = async {
        stream.write_all(confirmation).await?;
        stream.read_exact(&mut said).await
    };
    let is_there = matches!(timeout_at(end, exchange).await, Ok(Ok(_)));
    is_there && said == release
}

/// Read one request, with each limit. A long one waits in a file with no name until it
/// is whole. `folder` is a place that only this user can read, and an error is one of
/// that file.
pub async fn arrive(
    stream: &mut (impl AsyncBufRead + Unpin),
    folder: &Path,
    end: tokio::time::Instant,
) -> io::Result<Arrived> {
    let mut file = tempfile::spooled_tempfile_in(PART, folder);
    let Ok(end) = timeout_at(end, collect(stream, &mut file)).await else {
        return Ok(Arrived::TooSlow);
    };
    match end? {
        Collected::Line => {
            let mut line = Vec::new();
            file.rewind()?;
            file.read_to_end(&mut line)?;
            Ok(Arrived::Whole(line))
        }
        Collected::Limit => Ok(Arrived::TooLarge),
        Collected::Nothing => Ok(Arrived::Cut),
    }
}

/// What ended the parts of a request.
enum Collected {
    Line,
    Limit,
    /// The caller went away.
    Nothing,
}

/// Write each part into the file as it comes, up to the end of the line. Only an error
/// of the file is an error.
async fn collect(
    stream: &mut (impl AsyncBufRead + Unpin),
    file: &mut SpooledTempFile,
) -> io::Result<Collected> {
    // The end of the line comes after the last byte of the largest request.
    let mut left = usize::try_from(LARGEST_REQUEST).unwrap_or(usize::MAX);
    loop {
        let Ok(part) = stream.fill_buf().await else {
            return Ok(Collected::Nothing);
        };
        if part.is_empty() {
            return Ok(Collected::Nothing);
        }
        let end = part.iter().position(|byte| *byte == b'\n');
        if end.unwrap_or(part.len()) > left {
            return Ok(Collected::Limit);
        }
        let taken = end.map_or(part.len(), |end| end + 1);
        file.write_all(&part[..taken])?;
        stream.consume(taken);
        if end.is_some() {
            return Ok(Collected::Line);
        }
        left -= taken;
    }
}

/// An answer that waits for its caller. A long one waits in a file with no name.
#[derive(Debug)]
pub struct Waiting(SpooledTempFile);

impl Waiting {
    /// `folder` is a place that only this user can read.
    pub fn new(
        folder: &Path,
        write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<Self> {
        let mut file = BufWriter::new(tempfile::spooled_tempfile_in(PART, folder));
        write(&mut file)?;
        let mut file = file.into_inner().map_err(IntoInnerError::into_error)?;
        file.rewind()?;
        Ok(Self(file))
    }

    /// Send it in parts. The next part leaves the file when the caller took the one
    /// before it. A caller that takes nothing for too long is an error.
    pub async fn send(mut self, stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
        let mut part = Vec::new();
        loop {
            part.clear();
            let limit = u64::try_from(PART).unwrap_or(u64::MAX);
            Read::take(&mut self.0, limit).read_to_end(&mut part)?;
            if part.is_empty() {
                return Ok(());
            }
            let mut left = &part[..];
            while !left.is_empty() {
                let taken = timeout(PATIENCE, stream.write(left)).await;
                match taken.map_err(|_| too_slow())?? {
                    0 => return Err(io::ErrorKind::WriteZero.into()),
                    taken => left = &left[taken..],
                }
            }
        }
    }
}

fn too_slow() -> io::Error {
    let seconds = PATIENCE.as_secs();
    let why = format!("the caller took nothing of it for {seconds} seconds");
    io::Error::new(io::ErrorKind::TimedOut, why)
}

/// A connection where an answer can take for ever, and more lines follow it.
pub struct LongCall(tokio::io::BufReader<tokio::net::UnixStream>);

impl LongCall {
    /// Connect with no wait for a place in the queue of the listener.
    pub async fn start(socket: &Path, request: &[u8]) -> io::Result<Self> {
        let stream = connect_now(socket)?;
        stream.set_nonblocking(true)?;
        let mut stream = tokio::net::UnixStream::from_std(stream)?;
        stream.write_all(request).await?;
        Ok(Self(tokio::io::BufReader::new(stream)))
    }

    /// The next line. It is empty where the listener went away.
    pub async fn answer(&mut self) -> io::Result<Vec<u8>> {
        let mut line = Vec::new();
        self.0.read_until(b'\n', &mut line).await?;
        Ok(line)
    }

    pub async fn say(&mut self, line: &[u8]) -> io::Result<()> {
        self.0.write_all(line).await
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

/// The same in the folder of a soldier. The soldier can write there, so each step starts
/// at the open folder, and none follows a link.
pub fn listen_for_a_soldier(socket: &Path) -> io::Result<UnixListener> {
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

    fn started(socket: &Path, request: &[u8], end: Instant) -> io::Result<Call> {
        let mut call = Call::connect(socket, end)?;
        call.send(request, end)?;
        Ok(call)
    }

    #[tokio::test]
    async fn a_listener_that_takes_no_caller_ends_no_limit() {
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
        let soon = || Instant::now() + Duration::from_millis(50);
        let error = started(&socket, b"a", soon()).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(LongCall::start(&socket, b"").await.is_err());
        // The queue has a place again, and only the answer is missing.
        drop(net::accept(&own).unwrap());
        let mut call = started(&socket, b"a", soon()).unwrap();
        let error = call.line(Some(soon())).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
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
        let _listener = listen_for_a_soldier(&socket).unwrap();
        assert_eq!(mode_of(&socket) & 0o777, 0o600);
        assert!(connect_now(&socket).is_ok());
        assert_eq!(mode_of(&other) & 0o777, 0o640);
        assert_eq!(fs::read(&other).unwrap(), b"one");

        // A soldier can put a link in place of its folder too.
        let folder = home.path().join("two");
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, Permissions::from_mode(0o755)).unwrap();
        let link = home.path().join("link");
        symlink(&folder, &link).unwrap();
        assert!(listen_for_a_soldier(&link.join("sock")).is_err());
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
        let own = listen_for_a_soldier(&socket).unwrap();
        let call = other.accept().map(drop).unwrap_err();
        assert_eq!(call.kind(), io::ErrorKind::WouldBlock);
        let _caller = connect_now(&socket).unwrap();
        let _ = own.accept().await.unwrap();
        assert!(place.exists());
        // A listener of the soldier itself still counts.
        let error = listen_for_a_soldier(&socket).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    }

    #[tokio::test]
    async fn a_long_path_works_too() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("a".repeat(120));
        let socket = folder.join("sock");
        let error = started(&socket, b"", Instant::now()).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let _listener = listen(&socket).unwrap();
        assert!(connect_now(&socket).is_ok());
        let error = listen(&socket).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    }

    // VERIFIES service:soldier-has-a-fixed-list
    #[tokio::test(start_paused = true)]
    async fn a_request_has_a_size_and_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let of = |text: Vec<u8>| async move {
            let mut text = tokio::io::BufReader::new(&text[..]);
            arrive(&mut text, folder, end_of_a_request()).await.unwrap()
        };
        let largest = usize::try_from(LARGEST_REQUEST).unwrap();
        let whole = [vec![b'a'; largest], b"\n".to_vec()].concat();
        assert_eq!(of(whole.clone()).await, Arrived::Whole(whole));
        let larger = [vec![b'a'; largest + 1], b"\n".to_vec()].concat();
        assert_eq!(of(larger).await, Arrived::TooLarge);
        assert_eq!(of(b"half".to_vec()).await, Arrived::Cut);

        // Each new byte gives the caller no more time.
        let (own, mut other) = tokio::io::duplex(64);
        let write = async {
            for _ in 0..40 {
                other.write_all(b"a").await.unwrap();
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        };
        let start = tokio::time::Instant::now();
        let mut own = tokio::io::BufReader::new(own);
        let arrived = async {
            let arrived = arrive(&mut own, folder, end_of_a_request()).await.unwrap();
            (arrived, start.elapsed())
        };
        let ((arrived, time), ()) = tokio::join!(arrived, write);
        assert_eq!(arrived, Arrived::TooSlow);
        assert_eq!(time.as_secs(), 30);
    }

    // VERIFIES service:request-runs-to-its-end
    #[tokio::test(start_paused = true)]
    async fn only_the_word_of_its_caller_releases_a_request() {
        for (said, wanted) in [("go\n", true), ("no\n", false), ("g", false)] {
            let (own, mut other) = tokio::io::duplex(64);
            let mut own = tokio::io::BufReader::new(own);
            let start = tokio::time::Instant::now();
            other.write_all(said.as_bytes()).await.unwrap();
            let end = end_of_a_request();
            assert_eq!(is_released(&mut own, b"yes\n", b"go\n", end).await, wanted);
            let waited = start.elapsed().as_secs();
            assert_eq!(waited, if said == "g" { 30 } else { 0 }, "{said}");
            let mut confirmation = [0; 4];
            other.read_exact(&mut confirmation).await.unwrap();
            assert_eq!(&confirmation, b"yes\n");
        }
    }

    fn waiting(folder: &Path, text: &[u8]) -> Waiting {
        Waiting::new(folder, |file| file.write_all(text)).unwrap()
    }

    // VERIFIES service:soldier-has-a-fixed-list
    #[tokio::test(start_paused = true)]
    async fn a_slow_caller_gets_its_whole_answer() {
        let folder = tempfile::tempdir().unwrap();
        let text: Vec<u8> = (0..=250).cycle().take(3 * PART + 7).collect();
        let answer = waiting(folder.path(), &text);
        let (mut own, mut other) = tokio::io::duplex(PART / 2);
        let send = async {
            let sent = answer.send(&mut own).await;
            drop(own);
            sent
        };
        let take = async {
            let mut taken = Vec::new();
            loop {
                // It takes something just before the limit, again and again.
                tokio::time::sleep(PATIENCE.checked_sub(Duration::from_secs(1)).unwrap()).await;
                let mut part = (&mut other).take(200_000);
                if part.read_to_end(&mut taken).await.unwrap() == 0 {
                    return taken;
                }
            }
        };
        let (end, taken) = tokio::join!(send, take);
        end.unwrap();
        assert!(taken == text, "{} of {}", taken.len(), text.len());
    }

    // VERIFIES service:soldier-has-a-fixed-list
    #[tokio::test(start_paused = true)]
    async fn a_caller_that_takes_nothing_ends_its_answer() {
        let folder = tempfile::tempdir().unwrap();
        let answer = waiting(folder.path(), &[b'a'; 100]);
        let (mut own, _other) = tokio::io::duplex(64);
        let start = tokio::time::Instant::now();
        let error = answer.send(&mut own).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(start.elapsed().as_secs(), 30);
    }

    // VERIFIES service:soldier-has-a-fixed-list
    #[test]
    fn a_long_answer_waits_outside_the_memory() {
        let folder = tempfile::tempdir().unwrap();
        let is_in_a_file = |length: usize| {
            let answer = waiting(folder.path(), &vec![b'a'; length]);
            // The file has no name, so nothing of it stays.
            assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
            answer.0.is_rolled()
        };
        assert!(!is_in_a_file(PART));
        assert!(is_in_a_file(PART + 1));
        const { assert!(2 * PART <= 1024 * 1024) };
    }

    #[test]
    fn a_call_tells_how_much_arrived() {
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let answer = |request: &[u8], serve: fn(UnixStream)| {
            std::thread::scope(|scope| {
                let _ = scope.spawn(|| serve(listener.accept().unwrap().0));
                let end = Instant::now() + Duration::from_secs(20);
                let mut call = started(&socket, request, end).unwrap();
                assert_eq!(call.listener(), Some(std::process::id()));
                call.line(Some(end)).unwrap()
            })
        };
        // It refuses a large request that it did not read.
        let refuse = |mut stream: UnixStream| stream.write_all(b"no\n").unwrap();
        let large = vec![b'a'; 4 * 1024 * 1024];
        assert_eq!(answer(&large, refuse), b"no\n");
        assert_eq!(answer(&large, drop), b"");
        let half = |mut stream: UnixStream| {
            stream.read_exact(&mut [0; 2]).unwrap();
            stream.write_all(b"ye").unwrap();
        };
        assert_eq!(answer(b"a\n", half), b"ye");
    }

    #[test]
    fn a_line_goes_on_after_its_limit() {
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let soon = || Instant::now() + Duration::from_millis(50);
        let mut call = started(&socket, b"a\n", soon()).unwrap();
        let mut other = listener.accept().unwrap().0;
        other.write_all(b"on").unwrap();
        let error = call.line(Some(soon())).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        other.write_all(b"e\ntwo\n").unwrap();
        assert_eq!(call.line(None).unwrap(), b"one\n");
        assert_eq!(call.line(None).unwrap(), b"two\n");
    }
}
