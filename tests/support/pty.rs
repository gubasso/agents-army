//! A terminal that a test types into and reads.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::os::fd::OwnedFd;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags};
use rustix::pty::OpenptFlags;
use rustix::termios::Winsize;

use super::process::{is_running, runs_its_program, state_of_the_family};
use super::protocol::Order;
use super::server::Fake;
use super::wait::{SOON, look_until, wait_for};

/// The size of a terminal: rows, then columns.
pub type Size = (u16, u16);

/// A size where the dashboard shows the item at the right of the list.
pub const WIDE: Size = (40, 140);

/// How long the end of a program waits for its last output.
const LAST_OUTPUT: Duration = Duration::from_millis(500);
/// How long one look for the errors of a command waits.
const LOOK_FOR_ERRORS: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 20_000_000,
};

#[derive(Default)]
struct Signs {
    title: String,
    bells: usize,
    /// What the terminal owes to the program that asked it.
    answers: String,
}

impl vt100::Callbacks for Signs {
    fn audible_bell(&mut self, _: &mut vt100::Screen) {
        self.bells += 1;
    }

    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.title = String::from_utf8_lossy(title).into_owned();
    }

    /// Answer the two questions that every terminal answers: what it is, and
    /// where its cursor is. A shell can wait for them before it takes a key.
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        end: char,
    ) {
        let number = params.first().and_then(|param| param.first());
        match (first, number.copied().unwrap_or(0), end) {
            (None, 0, 'c') => self.answers.push_str("\x1b[?6c"),
            (None, 6, 'n') => {
                let (row, column) = screen.cursor_position();
                let _ = write!(self.answers, "\x1b[{};{}R", row + 1, column + 1);
            }
            _ => {}
        }
    }
}

struct Shown {
    parser: vt100::Parser<Signs>,
    raw: Vec<u8>,
    end: Option<i32>,
}

/// A new terminal: the end that the test holds, and the path of the other one.
pub(super) fn new_terminal() -> std::io::Result<(OwnedFd, PathBuf)> {
    let open = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    let master = rustix::pty::openpt(open)?;
    rustix::pty::grantpt(&master)?;
    rustix::pty::unlockpt(&master)?;
    let name = rustix::pty::ptsname(&master, Vec::new())?;
    let place = PathBuf::from(name.to_string_lossy().into_owned());
    Ok((master, place))
}

/// A terminal that takes only the errors of a command, so that a person can read
/// them and a test can tell them from the output.
pub(super) struct Errors {
    text: thread::JoinHandle<String>,
    command_ended: Arc<AtomicBool>,
}

impl Errors {
    /// The terminal, and the end of it that the command gets as its stderr.
    pub(super) fn new() -> std::io::Result<(Self, OwnedFd)> {
        let (master, place) = new_terminal()?;
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        let stderr = rustix::fs::open(&place, flags, Mode::empty())?;
        let mut master = File::from(master);
        let command_ended = Arc::new(AtomicBool::new(false));
        let is_over = Arc::clone(&command_ended);
        let text = thread::spawn(move || {
            let mut text = Vec::new();
            let mut bytes = [0; 8192];
            loop {
                // A program in the background can hold the terminal open.
                let last = is_over.load(Ordering::Acquire);
                let mut look = [PollFd::new(&master, PollFlags::IN)];
                let ready = poll(&mut look, Some(&LOOK_FOR_ERRORS));
                if matches!(ready, Ok(0)) && last {
                    break;
                }
                if matches!(ready, Ok(1..)) {
                    match master.read(&mut bytes) {
                        Ok(count @ 1..) => text.extend_from_slice(&bytes[..count]),
                        _ => break,
                    }
                }
            }
            String::from_utf8_lossy(&text).replace("\r\n", "\n")
        });
        let errors = Self {
            text,
            command_ended,
        };
        Ok((errors, stderr))
    }

    /// The whole text, after the end of the command.
    pub(super) fn text(self) -> String {
        self.command_ended.store(true, Ordering::Release);
        self.text.join().unwrap_or_default()
    }
}

/// It waits for the end of a program, and gives the exit code.
type End = Box<dyn FnOnce() -> i32 + Send>;

/// A program on a terminal of its own.
#[derive(Clone)]
pub struct Pty {
    pub pid: i32,
    pub argv: Vec<String>,
    /// The end of the terminal that the program uses.
    place: PathBuf,
    keyboard: Arc<Mutex<Option<File>>>,
    /// Whether the thread that reads the screen let the terminal go.
    screen_is_free: Arc<AtomicBool>,
    shown: Arc<Mutex<Shown>>,
}

impl Pty {
    /// Start a program, and return when it runs or ended. `start` holds the
    /// words before it, such as the one that gives it another boot id.
    pub(super) fn start(
        start: &[String],
        argv: &[String],
        dir: &Path,
        env: &BTreeMap<String, String>,
        size: Size,
    ) -> std::io::Result<Self> {
        Self::start_with(start, argv, size, |words, place| {
            // The program gets it open. A program that is late would open the path
            // after a close, when it can be the terminal of another test.
            let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
            let terminal = rustix::fs::open(place, flags, Mode::empty())?;
            let mut child = Command::new(&words[0])
                .args(&words[1..])
                .current_dir(dir)
                .env_clear()
                .envs(env)
                .stdin(terminal)
                .spawn()?;
            let pid = i32::try_from(child.id()).map_err(std::io::Error::other)?;
            let end = move || {
                child.wait().map_or(-1, |status| {
                    let signal = || 128 + status.signal().unwrap_or(0);
                    status.code().unwrap_or_else(signal)
                })
            };
            Ok((pid, Box::new(end) as End))
        })
    }

    /// As [`Pty::start`], but as a child of the program of a session. Nobody tells
    /// its exit code.
    pub(super) fn start_in(
        session: &Fake,
        argv: &[String],
        dir: &Path,
        env: &BTreeMap<String, String>,
        size: Size,
    ) -> std::io::Result<Self> {
        Self::start_with(&[], argv, size, |words, place| {
            let started = session.send(Order::Start {
                argv: words.to_vec(),
                dir: dir.to_owned(),
                env: env.clone(),
                terminal: place.to_owned(),
            });
            let started = started.recv_timeout(SOON).map_err(std::io::Error::other)?;
            let pid = started.as_i64().and_then(|pid| i32::try_from(pid).ok());
            let pid = pid.ok_or_else(|| std::io::Error::other("lark: no process"))?;
            let end = move || {
                while is_running(pid) {
                    thread::sleep(Duration::from_millis(5));
                }
                -1
            };
            Ok((pid, Box::new(end) as End))
        })
    }

    fn start_with(
        start: &[String],
        argv: &[String],
        size: Size,
        spawn: impl FnOnce(&[String], &Path) -> std::io::Result<(i32, End)>,
    ) -> std::io::Result<Self> {
        let none = || std::io::Error::other("a terminal has rows and columns");
        let rows = NonZeroU16::new(size.0).ok_or_else(none)?;
        let columns = NonZeroU16::new(size.1).ok_or_else(none)?;
        let (master, place) = new_terminal()?;
        rustix::termios::tcsetwinsize(
            &master,
            Winsize {
                ws_row: size.0,
                ws_col: size.1,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )?;
        let mut words = start.to_vec();
        let on_terminal = super::world::fake_program().to_string_lossy().into_owned();
        words.extend([on_terminal.clone(), "on-terminal".to_owned()]);
        words.extend_from_slice(argv);
        let (pid, wait_for_its_end) = spawn(&words, &place)?;
        let shown = Arc::new(Mutex::new(Shown {
            parser: vt100::Parser::new_with_callbacks(rows, columns, 1000, Signs::default()),
            raw: Vec::new(),
            end: None,
        }));
        let keyboard = File::from(master);
        let mut screen = keyboard.try_clone()?;
        // Until then, a list of the processes shows the words before the program.
        let runs = look_until(SOON, || runs_its_program(pid, &on_terminal).then_some(()));
        if runs.is_none() {
            let late = format!("`{}` does not start", argv.join(" "));
            return Err(std::io::Error::other(late));
        }
        let pty = Self {
            pid,
            argv: argv.to_vec(),
            place,
            keyboard: Arc::new(Mutex::new(Some(keyboard))),
            screen_is_free: Arc::default(),
            shown,
        };
        let ended = Arc::clone(&pty.shown);
        let over = Arc::new(AtomicBool::new(false));
        let program_ended = Arc::clone(&over);
        let (all_read, last_output) = mpsc::channel::<()>();
        thread::spawn(move || {
            let code = wait_for_its_end();
            over.store(true, Ordering::Release);
            // The screen comes first, so that a test that saw the end sees the last
            // output too. A program in the background can hold the terminal open.
            let _ = last_output.recv_timeout(LAST_OUTPUT);
            lock(&ended).end = Some(code);
        });
        let shown = Arc::clone(&pty.shown);
        let keyboard = Arc::clone(&pty.keyboard);
        let is_free = Arc::clone(&pty.screen_is_free);
        thread::spawn(move || {
            // It goes away with this thread, and that is the sign.
            let _all_read = all_read;
            let mut bytes = [0; 8192];
            loop {
                let count = screen.read(&mut bytes);
                // The user closed the terminal, and nobody sees more of it.
                if lock_keyboard(&keyboard).is_none() {
                    break;
                }
                match count {
                    Ok(count) if count > 0 => {
                        let mut shown = lock(&shown);
                        shown.parser.process(&bytes[..count]);
                        shown.raw.extend_from_slice(&bytes[..count]);
                        let answers = std::mem::take(&mut shown.parser.callbacks_mut().answers);
                        drop(shown);
                        if !answers.is_empty() {
                            type_into(&keyboard, &answers);
                        }
                    }
                    // Nothing has the terminal open now. The program ended, or
                    // it closed the terminal and goes on.
                    _ if program_ended.load(Ordering::Acquire) => break,
                    _ => thread::sleep(Duration::from_millis(2)),
                }
            }
            drop(screen);
            is_free.store(true, Ordering::Release);
        });
        Ok(pty)
    }

    /// The text on the screen.
    #[must_use]
    pub fn screen(&self) -> String {
        lock(&self.shown).parser.screen().contents()
    }

    /// Each line of the screen, with its trailing spaces cut.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let shown = lock(&self.shown);
        let screen = shown.parser.screen();
        let (_, columns) = screen.size();
        screen
            .rows(0, columns.get())
            .map(|row| row.trim_end().to_owned())
            .collect()
    }

    /// Every byte that the program wrote, for a rule about control characters.
    #[must_use]
    pub fn raw(&self) -> String {
        String::from_utf8_lossy(&lock(&self.shown).raw).into_owned()
    }

    /// Whether one cell of the screen has a color of its own.
    #[must_use]
    pub fn has_color(&self) -> bool {
        let shown = lock(&self.shown);
        let screen = shown.parser.screen();
        let (rows, columns) = screen.size();
        (0..rows.get()).any(|row| {
            (0..columns.get()).any(|column| {
                screen.cell(row, column).is_some_and(|cell| {
                    cell.fgcolor() != vt100::Color::Default
                        || cell.bgcolor() != vt100::Color::Default
                })
            })
        })
    }

    /// The title that the program gave to its terminal.
    #[must_use]
    pub fn title(&self) -> String {
        lock(&self.shown).parser.callbacks().title.clone()
    }

    /// How often the terminal rang.
    #[must_use]
    pub fn bells(&self) -> usize {
        lock(&self.shown).parser.callbacks().bells
    }

    /// Type keys as the user does. A control key is its character, such as
    /// `\r` for Enter, `\x02` for ctrl-b, and `\x1b[B` for the arrow down.
    pub fn keys(&self, keys: &str) {
        type_into(&self.keyboard, keys);
    }

    /// Paste a text and send it with Enter.
    pub fn paste(&self, text: &str) {
        self.keys(&format!("\x1b[200~{text}\x1b[201~"));
        self.keys("\r");
    }

    /// Tell the program that its terminal got or lost the focus, where the
    /// program asked for that.
    pub fn focus(&self, has_it: bool) {
        if self.raw().contains("\x1b[?1004h") {
            self.keys(if has_it { "\x1b[I" } else { "\x1b[O" });
        }
    }

    /// Wait until the screen holds a text.
    #[track_caller]
    pub fn shows(&self, text: &str) -> &Self {
        self.wait_until(&format!("`{text}` on the screen"), |screen| {
            screen.contains(text)
        })
    }

    /// Wait until the screen no longer holds a text.
    #[track_caller]
    pub fn hides(&self, text: &str) -> &Self {
        self.wait_until(&format!("screen without `{text}`"), |screen| {
            !screen.contains(text)
        })
    }

    /// Wait until the screen fits. The failure shows the last screen.
    #[track_caller]
    pub fn wait_until(&self, what: &str, fits: impl Fn(&str) -> bool) -> &Self {
        let seen =
            super::wait::look_until(super::wait::SOON, || fits(&self.screen()).then_some(()));
        assert!(
            seen.is_some(),
            "no {what}. `{}` {}, and its screen is:\n{}\nIts last output: {:?}\nIts processes:\n{}",
            self.argv.join(" "),
            self.end()
                .map_or_else(|| "runs".to_owned(), |code| format!("ended with {code}")),
            self.screen(),
            self.last_output(),
            state_of_the_family(self.pid)
        );
        self
    }

    /// The end of the output, with its control characters.
    fn last_output(&self) -> String {
        let raw: Vec<char> = self.raw().chars().collect();
        raw[raw.len().saturating_sub(600)..].iter().collect()
    }

    /// The exit code, once the program ended.
    #[must_use]
    pub fn end(&self) -> Option<i32> {
        lock(&self.shown).end
    }

    /// Wait for the end of the program, and give its exit code.
    #[track_caller]
    pub fn wait_for_the_end(&self) -> i32 {
        wait_for(&format!("end of `{}`", self.argv.join(" ")), || self.end())
    }

    /// The user closes the terminal. The kernel sends the hangup, and each read
    /// of the terminal ends. A signal alone is no close: it misses a program
    /// that is not on its terminal yet, and a shell that gets it during its
    /// start can go on to its prompt.
    #[track_caller]
    pub fn close(&self) {
        // While this copy is open, no other terminal gets the same place.
        let last_copy = lock_keyboard(&self.keyboard).take();
        // The thread of the screen can wait in a read, and one sign ends that.
        let sign = OFlags::RDWR | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let closed = look_until(SOON, || {
            if !self.screen_is_free.load(Ordering::Acquire)
                && let Ok(place) = rustix::fs::open(&self.place, sign, Mode::empty())
            {
                let _ = rustix::io::write(&place, b"\0");
            }
            self.screen_is_free.load(Ordering::Acquire).then_some(())
        });
        assert!(closed.is_some(), "`{}` stays open", self.place.display());
        drop(last_copy);
    }
}

fn type_into(keyboard: &Mutex<Option<File>>, keys: &str) {
    if let Some(keyboard) = lock_keyboard(keyboard).as_mut() {
        // A program that ended reads no key.
        let _ = keyboard.write_all(keys.as_bytes());
    }
}

fn lock_keyboard(keyboard: &Mutex<Option<File>>) -> MutexGuard<'_, Option<File>> {
    keyboard.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}
