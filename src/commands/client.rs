//! One request to the service.

use std::cell::{Cell, RefCell};
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::runtime_folder;
use crate::adapters::socket::{self, Call};
use crate::adapters::{folders, systemd};
use crate::protocol::{Answer, Exit, Failure, Release, Reply, Request, decode, encode};
use crate::service::{Runner, too_large, who_runs_this};
use crate::ui;

/// The code of a service that runs and gives no answer.
pub const NO_ANSWER: &str = "service/no-answer";

/// The code of a service that does not run.
pub const NOT_RUNNING: &str = "service/not-running";

/// The code of a service that runs and does not confirm in time.
pub const HANGS: &str = "service/hangs";

/// The code of a service that confirmed, and whose answer takes too long.
pub const SLOW: &str = "service/slow";

/// The code of a service that was there, and took no request before the end of the time.
pub const NOT_TAKEN: &str = "service/not-taken";

const NOT_ARRIVED: &str = "The answer did not arrive.";

/// How long a command waits for a service that does not run or does not confirm. With it,
/// the whole command ends in less than ten seconds.
pub const START: Duration = Duration::from_secs(9);

/// How long a command with a limit of its own waits for the confirmation.
const LONGEST_CONFIRMATION: Duration = Duration::from_secs(10);

/// The pause between two tries.
const PAUSE: Duration = Duration::from_millis(100);

/// After this time, a command says what it waits for.
const SILENCE: Duration = Duration::from_secs(1);

/// The end of one try.
enum Tried {
    Answered(Answer),
    /// Nobody listens on the socket.
    NoListener,
    /// The service did not confirm the request in time, so it will not act on it. The
    /// failure has no next step yet.
    Hangs(Failure, Listener),
    /// The service confirmed the request, and gave no answer in time.
    Slow(Failure),
    /// The connection ended before the caller released the request.
    Cut(Failure),
    /// The connection ended after that, and before the answer was whole. The service did
    /// the work, or it did not.
    Lost(Failure),
}

/// The process of a service that hangs, where this command can tell it.
type Listener = Option<u32>;

/// How long a command waits for each step of one call.
struct Patience {
    /// Until this moment, the service has to confirm the request.
    confirmation: Instant,
    /// `None` where the answer can take for ever.
    answer: Option<Instant>,
    /// When the command says that it waits for the service, or `None` where it said so.
    silence: Cell<Option<Instant>>,
    /// The look for the systemd of the user, which goes on during the wait.
    look: RefCell<Option<JoinHandle<bool>>>,
}

impl Patience {
    /// Only the confirmation has a limit.
    fn to_confirm(limit: Duration) -> Self {
        Self {
            confirmation: Instant::now() + limit,
            answer: None,
            silence: Cell::new(Some(Instant::now() + SILENCE)),
            look: RefCell::default(),
        }
    }

    /// The limit is the one of the whole call, and its command says itself what it does. A
    /// service that hangs shows earlier, at the confirmation.
    fn for_all(limit: Duration) -> Self {
        let end = Instant::now() + limit;
        Self {
            confirmation: end.min(Instant::now() + LONGEST_CONFIRMATION),
            answer: Some(end),
            silence: Cell::new(None),
            look: RefCell::default(),
        }
    }

    /// Say that the command waits, where it is time. It says so once.
    fn tell(&self, whom: &str) {
        if self.silence.get().is_none_or(|at| Instant::now() < at) {
            return;
        }
        self.silence.set(None);
        let seconds = START.as_secs();
        ui::message(&format!(
            "The command waits up to {seconds} seconds for the service {whom}.\n"
        ));
        // The look then takes no time after the wait.
        if runner() == Runner::User {
            let look = thread::spawn(|| systemd::answers(LIMIT_OF_SYSTEMD));
            *self.look.borrow_mut() = Some(look);
        }
    }

    /// Whether a systemd of the user answers.
    fn has_systemd(&self) -> bool {
        let look = self.look.borrow_mut().take();
        look.map_or_else(
            || systemd::answers(LIMIT_OF_SYSTEMD),
            |look| look.join().unwrap_or(false),
        )
    }

    /// Do a step up to the confirmation. Each step goes on where its last try ended.
    fn step<T>(&self, mut step: impl FnMut(Instant) -> std::io::Result<T>) -> std::io::Result<T> {
        if let Some(silence) = self.silence.get().filter(|at| *at < self.confirmation) {
            match step(silence) {
                Err(error) if error.kind() == ErrorKind::TimedOut => {
                    self.tell("to take the request");
                }
                done => return done,
            }
        }
        step(self.confirmation)
    }
}

// SATISFIES service:request-runs-to-its-end
fn try_once(socket: &Path, request: &Request, patience: &Patience, what: &str) -> Tried {
    let failed = |why: String| {
        Failure::new(Exit::Failed, NO_ANSWER, what, why)
            .next("Stop the service, and start it again with `agents-army service run`.")
    };
    let read = |line: &[u8]| {
        decode::<Answer>(line).unwrap_or_else(|error| {
            let why = format!("the answer of the service cannot be read: {error}");
            Err(failed(why))
        })
    };
    let (line, release) = match (encode(request), encode(&Release::Go)) {
        (Ok(line), Ok(release)) => (line, release),
        (Err(error), _) | (_, Err(error)) => {
            return Tried::Answered(Err(failed(error.to_string())));
        }
    };
    let size = line.len() - 1;
    if u64::try_from(size).is_ok_and(|size| size > socket::LARGEST_REQUEST) {
        return Tried::Answered(Err(too_large(Some(size))));
    }
    let hangs = |error: Error, listener| {
        let why = format!("the service hangs: {error}");
        Tried::Hangs(Failure::new(Exit::Failed, HANGS, what, why), listener)
    };
    let not_called = |error: Error, listener| match error.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => Tried::NoListener,
        ErrorKind::TimedOut => hangs(error, listener),
        _ => Tried::Answered(Err(failed(format!("the service did not answer: {error}")))),
    };
    let mut call = match patience.step(|until| Call::connect(socket, until)) {
        Ok(call) => call,
        Err(error) => return not_called(error, None),
    };
    if let Err(error) = patience.step(|until| call.send(&line, until)) {
        return not_called(error, call.listener());
    }
    let first = match patience.step(|until| call.line(Some(until))) {
        Ok(first) => first,
        Err(error) => return not_called(error, call.listener()),
    };
    let cut = || {
        let why = "the service closed the connection before it took the request";
        Tried::Cut(not_taken(what, why))
    };
    if !first.ends_with(b"\n") {
        return cut();
    }
    let first = read(&first);
    // A refusal comes in place of the confirmation.
    if !matches!(first, Ok(Reply::Confirms)) {
        return Tried::Answered(first);
    }
    if call.say(&release).is_err() {
        return cut();
    }
    match call.line(patience.answer) {
        Ok(line) if line.ends_with(b"\n") => Tried::Answered(read(&line)),
        Ok(_) => Tried::Lost(lost()),
        Err(error) if error.kind() == ErrorKind::TimedOut => {
            let why = "the service took the request, and gave no answer in time";
            let failure = Failure::new(Exit::Failed, SLOW, what, why);
            Tried::Slow(failure.next("Run the command again."))
        }
        Err(error) => not_called(error, call.listener()),
    }
}

/// The failure of a request that no service took, although one was there.
fn not_taken(what: &str, why: &str) -> Failure {
    Failure::new(Exit::Failed, NOT_TAKEN, what, why).next("Nothing changed. Run the command again.")
}

/// The failure of a request whose answer did not arrive whole. The service ended, or it
/// closed the connection at one of its limits.
fn lost() -> Failure {
    let why = "the connection to the service ended before the end of the answer, so this command \
               cannot know the result";
    Failure::new(Exit::Failed, NO_ANSWER, NOT_ARRIVED, why).next(
        "The service took the request. While the service runs, the request runs to its end. If \
         the service ended, it possibly stopped in the middle. Look at the result before you run \
         the command again.",
    )
}

/// Ask the service once, with this limit for the whole call. The result is `None` where no
/// service runs.
pub fn ask(socket: &Path, request: &Request, limit: Duration, what: &str) -> Option<Answer> {
    let patience = Patience::for_all(limit);
    answer_of(try_once(socket, request, &patience, what), &patience)
}

fn answer_of(tried: Tried, patience: &Patience) -> Option<Answer> {
    match tried {
        Tried::Answered(answer) => Some(answer),
        Tried::NoListener => None,
        Tried::Hangs(failure, listener) => Some(Err(
            failure.next(next_step(Missing::Hangs(listener), patience))
        )),
        Tried::Slow(failure) | Tried::Cut(failure) | Tried::Lost(failure) => Some(Err(failure)),
    }
}

/// Ask a service only where it runs and confirms within this limit. The error is the
/// reason why it did not take the request.
pub fn ask_in_passing(
    socket: &Path,
    request: &Request,
    limit: Duration,
    what: &str,
) -> Result<Answer, Box<str>> {
    match try_once(socket, request, &Patience::to_confirm(limit), what) {
        Tried::Answered(answer) => Ok(answer),
        Tried::Slow(failure) | Tried::Lost(failure) => Ok(Err(failure)),
        Tried::Hangs(failure, _) | Tried::Cut(failure) => Err(failure.why.into()),
        Tried::NoListener => Err(why_no_service(socket).into()),
    }
}

/// The variable that names the socket of a soldier.
pub const SOCKET: &str = "AGENTS_ARMY_SOCKET";

/// The socket of the soldier that runs this command, or `None` for the user.
pub fn own_socket() -> Option<PathBuf> {
    let socket = std::env::var_os(SOCKET)?;
    (!socket.is_empty()).then(|| socket.into())
}

/// Who runs this command, also where no service answers.
pub fn runner() -> Runner {
    who_runs_this(own_socket().is_some())
}

/// The socket of the caller. A soldier names its own one, so only the user needs
/// the folder of the sockets.
pub fn socket_of_the_caller(what: &str) -> Result<PathBuf, Failure> {
    own_socket().map_or_else(
        || runtime_folder(what).map(|runtime| folders::user_socket(&runtime)),
        Ok,
    )
}

/// One try on the socket of the caller. An agent can outlive its soldier, and then its
/// call goes the way of each other agent.
fn try_as_the_caller(socket: &Path, request: &Request, patience: &Patience, what: &str) -> Tried {
    let of_the_user = own_socket().and_then(|_| folders::runtime());
    let of_the_user = of_the_user.map(|runtime| folders::user_socket(&runtime));
    // A service opens the socket of the user last. So a soldier whose socket is closed
    // after this look is gone, and not only early.
    let of_a_service = of_the_user.filter(|socket| socket::has_a_listener(socket));
    match (try_once(socket, request, patience, what), of_a_service) {
        (Tried::NoListener, Some(of_the_user)) => try_once(&of_the_user, request, patience, what),
        (tried, _) => tried,
    }
}

/// Ask the service on the socket of the caller, and wait for one that does not run yet.
pub fn call(socket: &Path, request: &Request, what: &str) -> Result<Reply, Failure> {
    if !request.needs_an_id() {
        return call_with_patience(socket, request, what);
    }
    after_the_silence(
        || tell_a_look_for_a_number(socket),
        || call_with_patience(socket, request, what),
    )
}

/// Say that the service looks for the last number of a letter, where it does so now.
fn tell_a_look_for_a_number(socket: &Path) {
    let health = try_as_the_caller(socket, &Request::Health, &Patience::for_all(SILENCE), "");
    let Tried::Answered(Ok(Reply::Health(health))) = health else {
        return;
    };
    for lost in health.lost.iter().filter(|lost| lost.closed.is_none()) {
        ui::message(&format!(
            "The command waits for the service, which looks for the last number of the ids with \
             the letter `{}`.\n",
            lost.letter
        ));
    }
}

/// Do a work, and call `tell` where it takes more than a second.
pub fn after_the_silence<T>(tell: impl FnOnce() + Send, work: impl FnOnce() -> T) -> T {
    let (done, is_done) = mpsc::channel::<()>();
    thread::scope(|scope| {
        scope.spawn(move || {
            if is_done.recv_timeout(SILENCE) == Err(RecvTimeoutError::Timeout) {
                tell();
            }
        });
        let result = work();
        drop(done);
        result
    })
}

// SATISFIES service:missing-service-is-named
fn call_with_patience(socket: &Path, request: &Request, what: &str) -> Result<Reply, Failure> {
    let patience = Patience::to_confirm(START);
    let mut failure = None;
    let mut is_first = true;
    loop {
        // Only a request that the service did not take goes out again.
        match try_as_the_caller(socket, request, &patience, what) {
            Tried::Cut(cut) => failure = Some(cut),
            Tried::NoListener => failure = None,
            // Only the first try has the whole time, so a later one does not tell whether
            // the service hangs.
            Tried::Hangs(..) if !is_first => {
                let late = "the service came late, and did not take the request in the rest of \
                            the time";
                return Err(failure.unwrap_or_else(|| not_taken(what, late)));
            }
            tried => return answer_of(tried, &patience).unwrap_or(Ok(Reply::Nothing)),
        }
        if Instant::now() >= patience.confirmation {
            return Err(failure.unwrap_or_else(|| no_service(socket, what, &patience)));
        }
        is_first = false;
        patience.tell("to start");
        thread::sleep(PAUSE);
    }
}

/// As [`call`], with this limit for the whole call and no wait for a service that does not
/// run.
pub fn call_once(
    socket: &Path,
    request: &Request,
    limit: Duration,
    what: &str,
) -> Result<Reply, Failure> {
    let patience = Patience::for_all(limit);
    let tried = try_as_the_caller(socket, request, &patience, what);
    answer_of(tried, &patience).unwrap_or_else(|| Err(no_service(socket, what, &patience)))
}

/// Whether the service took a request with one try.
pub fn is_taken(socket: &Path, request: &Request, limit: Duration) -> bool {
    let tried = try_as_the_caller(socket, request, &Patience::for_all(limit), "");
    matches!(tried, Tried::Answered(Ok(_)))
}

/// Whether a call without a limit for its answer failed before a service took it.
pub fn took_nothing(failure: &Failure) -> bool {
    [HANGS, NOT_RUNNING, NOT_TAKEN].contains(&&*failure.code)
}

/// The failure of an answer that belongs to another request.
pub fn wrong_answer(what: &str) -> Failure {
    let why = "the service gave the answer to another request";
    Failure::new(Exit::Failed, NO_ANSWER, what, why)
        .next("Restart the service, so that it has the version of the command.")
}

/// The failure of a command whose socket has no listener.
fn no_service(own: &Path, what: &str, patience: &Patience) -> Failure {
    let next = next_step(Missing::DoesNotRun, patience);
    Failure::new(Exit::Failed, NOT_RUNNING, what, why_no_service(own)).next(next)
}

/// Why nobody answers on a socket with no listener.
pub fn why_no_service(own: &Path) -> String {
    let own = own.display();
    if folders::runtime().is_none() {
        // Without the folder of the sockets, nobody can look for the service.
        format!("nothing listens on `{own}`: the service does not run, or it knows no such soldier")
    } else {
        format!("the service does not run: nothing listens on `{own}`")
    }
}

/// How long the systemd of the user can take to say that it runs.
const LIMIT_OF_SYSTEMD: Duration = Duration::from_secs(5);

/// Why a service does not take a request.
#[derive(Clone, Copy)]
enum Missing {
    DoesNotRun,
    /// It runs, and confirms or answers nothing.
    Hangs(Listener),
}

/// The step for a service that hangs, where systemd starts it again.
pub const RESTART: &str = "Restart the service with `agents-army service restart --now`. This \
                           command ends each running script as `interrupted`.";

// SATISFIES service:missing-service-is-named
/// What brings the service back. Only the user can do it.
fn next_step(missing: Missing, patience: &Patience) -> String {
    if runner() != Runner::User {
        return "The user has to run `agents-army doctor service`, which names the command that \
                starts the service."
            .to_owned();
    }
    let has_the_unit = folders::service_unit().is_some_and(|unit| unit.exists());
    let next = match (missing, patience.has_systemd()) {
        (Missing::Hangs(listener), false) => return steps_by_hand(listener),
        (Missing::Hangs(_), true) => RESTART,
        (Missing::DoesNotRun, false) => {
            "No systemd of the user answers. Start the service with `agents-army service run`."
        }
        (Missing::DoesNotRun, true) if has_the_unit => {
            "Start the service with `agents-army service restart`."
        }
        (Missing::DoesNotRun, true) => "Install the service with `agents-army setup`.",
    };
    next.to_owned()
}

/// What brings the service back after it lost a request, by a look whether it runs now.
pub fn step_after_a_loss(socket: &Path) -> String {
    // A sandbox can hide the systemd of the user from a soldier.
    if runner() != Runner::User {
        return RESTART.to_owned();
    }
    let missing = match Call::connect(socket, Instant::now()) {
        Ok(call) => Missing::Hangs(call.listener()),
        Err(error) if error.kind() == ErrorKind::TimedOut => Missing::Hangs(None),
        Err(_) => Missing::DoesNotRun,
    };
    next_step(missing, &Patience::for_all(LIMIT_OF_SYSTEMD))
}

/// How the user ends a service that hangs, where no systemd can do it, and starts it again.
fn steps_by_hand(listener: Listener) -> String {
    let (id, whose) = listener.map_or_else(
        || ("<id>".to_owned(), ", with the id of its process"),
        |pid| (pid.to_string(), ""),
    );
    format!(
        "No systemd of the user answers. End the service with `kill {id}`{whose}. If it runs on, \
         use `kill -KILL {id}`. Then start it with `agents-army service run`. Each running \
         script ends as `interrupted`."
    )
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::UnixListener;

    use super::*;

    // VERIFIES service:missing-service-is-named
    #[test]
    fn a_slow_answer_is_no_service_that_hangs() {
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let limit = Duration::from_millis(200);
        let ask = || {
            ask(&socket, &Request::Health, limit, "")
                .unwrap()
                .unwrap_err()
        };
        // The queue takes the call, and nobody confirms it.
        assert_eq!(&*ask().code, HANGS);
        drop(listener.accept().unwrap());
        let slow = std::thread::scope(|scope| {
            let _ = scope.spawn(|| {
                let mut call = BufReader::new(listener.accept().unwrap().0);
                let _ = call.read_line(&mut String::new()).unwrap();
                let confirms = encode(&Answer::Ok(Reply::Confirms)).unwrap();
                call.get_mut().write_all(&confirms).unwrap();
                // The command says that the service can act, and goes away at its limit.
                for _ in 0..2 {
                    let _ = call.read_line(&mut String::new()).unwrap();
                }
            });
            ask()
        });
        assert_eq!(&*slow.code, SLOW);
    }

    // VERIFIES service:missing-service-is-named
    #[test]
    fn a_long_look_has_a_short_confirmation() {
        let start = Instant::now();
        let patience = Patience::for_all(Duration::from_secs(150));
        assert!(patience.confirmation - start < Duration::from_secs(11));
        assert!(patience.answer.unwrap() - start >= Duration::from_secs(150));
    }

    // VERIFIES service:missing-service-is-named
    #[test]
    fn the_steps_by_hand_name_the_process_where_it_is_known() {
        let steps = steps_by_hand(Some(43));
        assert!(steps.contains("`kill 43`") && steps.contains("`kill -KILL 43`"));
        assert!(steps_by_hand(None).contains("`kill <id>`, with the id of its process"));
    }
}
