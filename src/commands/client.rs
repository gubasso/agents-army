//! One request to the service.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use super::runtime_folder;
use crate::adapters::{folders, socket};
use crate::protocol::{Answer, Exit, Failure, Reply, Request, decode, encode};
use crate::service::{is_inside_a_session, too_large};
use crate::ui;

/// The code of a service that runs and gives no answer.
pub const NO_ANSWER: &str = "service/no-answer";

/// The code of a service that does not run.
const NOT_RUNNING: &str = "service/not-running";

const NOT_ARRIVED: &str = "The answer did not arrive.";

/// How long the command of a session waits for a service that ended and starts
/// again.
const RESTART: Duration = Duration::from_secs(10);

/// The pause between two tries.
const PAUSE: Duration = Duration::from_millis(100);

/// After this time, a command says what it waits for.
const SILENCE: Duration = Duration::from_secs(1);

/// The end of one try.
enum Tried {
    Answered(Answer),
    /// Nobody listens on the socket.
    NoListener,
    /// The connection ended before the service had the whole request.
    Cut(Failure),
    /// The service took the request, and ended before its answer was whole.
    Lost(Failure),
}

fn try_once(socket: &Path, request: &Request, limit: Option<Duration>, what: &str) -> Tried {
    let failed = |why: String| {
        Failure::new(Exit::Failed, NO_ANSWER, what, why)
            .next("Stop the service, and start it again with `agents-army service run`.")
    };
    let line = match encode(request) {
        Ok(line) => line,
        Err(error) => return Tried::Answered(Err(failed(error.to_string()))),
    };
    let size = line.len() - 1;
    if u64::try_from(size).is_ok_and(|size| size > socket::LARGEST_REQUEST) {
        return Tried::Answered(Err(too_large(Some(size))));
    }
    let answer = match socket::ask(socket, &line, limit) {
        Ok(answer) => answer,
        Err(error) => {
            return match error.kind() {
                ErrorKind::NotFound | ErrorKind::ConnectionRefused => Tried::NoListener,
                ErrorKind::UnexpectedEof => {
                    let why = "the service closed the connection before its whole answer arrived";
                    let failure = Failure::new(Exit::Failed, NO_ANSWER, NOT_ARRIVED, why);
                    Tried::Lost(failure.next(
                        "The request arrived whole. It runs to its end, unless the service itself \
                         ended. Look at the result before you run the command again.",
                    ))
                }
                _ if socket::is_cut(&error) => {
                    let why = "the service closed the connection before the whole request arrived";
                    let failure = Failure::new(Exit::Failed, NO_ANSWER, what, why);
                    Tried::Cut(failure.next("Nothing changed. Run the command again."))
                }
                _ => Tried::Answered(Err(failed(format!("the service did not answer: {error}")))),
            };
        }
    };
    Tried::Answered(decode::<Answer>(&answer).unwrap_or_else(|error| {
        Err(failed(format!(
            "the answer of the service cannot be read: {error}"
        )))
    }))
}

/// Ask the service once. The result is `None` where no service runs.
pub fn ask(
    socket: &Path,
    request: &Request,
    limit: Option<Duration>,
    what: &str,
) -> Option<Answer> {
    match try_once(socket, request, limit, what) {
        Tried::Answered(answer) => Some(answer),
        Tried::NoListener => None,
        Tried::Cut(failure) | Tried::Lost(failure) => Some(Err(failure)),
    }
}

/// The variable that names the socket of a session.
pub const SOCKET: &str = "AGENTS_ARMY_SOCKET";

/// The socket of the session that runs this command, or `None` for the user.
pub fn own_socket() -> Option<PathBuf> {
    let socket = std::env::var_os(SOCKET)?;
    (!socket.is_empty()).then(|| socket.into())
}

/// Whether a session runs this command, also where no service answers.
pub fn is_a_session() -> bool {
    is_inside_a_session(own_socket().is_some())
}

/// The socket of the caller. A session names its own one, so only the user needs
/// the folder of the sockets.
pub fn socket_of_the_caller(what: &str) -> Result<PathBuf, Failure> {
    own_socket().map_or_else(
        || runtime_folder(what).map(|runtime| folders::user_socket(&runtime)),
        Ok,
    )
}

/// One try on the socket of the caller. An agent can outlive its session, and then its
/// call goes the way of each other agent.
fn try_as_the_caller(
    socket: &Path,
    request: &Request,
    limit: Option<Duration>,
    what: &str,
) -> Tried {
    let of_the_user = own_socket().and_then(|_| folders::runtime());
    let of_the_user = of_the_user.map(|runtime| folders::user_socket(&runtime));
    // A service opens the socket of the user last. So a session whose socket is closed
    // after this look is gone, and not only early.
    let of_a_service = of_the_user.filter(|socket| socket::has_a_listener(socket));
    match (try_once(socket, request, limit, what), of_a_service) {
        (Tried::NoListener, Some(of_the_user)) => try_once(&of_the_user, request, limit, what),
        (tried, _) => tried,
    }
}

/// Ask the service, which must run, on the socket of the caller. The command of a
/// session waits for one that starts again, and the user gets the error at once.
pub fn call(
    socket: &Path,
    request: &Request,
    limit: Option<Duration>,
    what: &str,
) -> Result<Reply, Failure> {
    if !request.needs_an_id() {
        return call_with_patience(socket, request, limit, what);
    }
    after_the_silence(
        || tell_a_look_for_a_number(socket),
        || call_with_patience(socket, request, limit, what),
    )
}

/// Say that the service looks for the last number of a letter, where it does so now.
fn tell_a_look_for_a_number(socket: &Path) {
    let health = try_as_the_caller(socket, &Request::Health, Some(SILENCE), "");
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

fn call_with_patience(
    socket: &Path,
    request: &Request,
    limit: Option<Duration>,
    what: &str,
) -> Result<Reply, Failure> {
    if own_socket().is_none() {
        return call_once(socket, request, limit, what);
    }
    let start = Instant::now();
    let mut is_told = false;
    loop {
        let failure = match try_as_the_caller(socket, request, limit, what) {
            Tried::Answered(answer) => return answer,
            Tried::NoListener => None,
            // The request can be done, and a second one does its work twice.
            Tried::Lost(failure) if !request.can_run_twice() => return Err(failure),
            Tried::Cut(failure) | Tried::Lost(failure) => Some(failure),
        };
        if start.elapsed() >= RESTART {
            return Err(failure.unwrap_or_else(|| no_service(socket, what)));
        }
        if !is_told && start.elapsed() >= SILENCE {
            is_told = true;
            let seconds = RESTART.as_secs();
            ui::message(&format!(
                "The command waits up to {seconds} seconds for the service to start again.\n"
            ));
        }
        thread::sleep(PAUSE);
    }
}

/// As [`call`], and with no wait for a service that does not run.
pub fn call_once(
    socket: &Path,
    request: &Request,
    limit: Option<Duration>,
    what: &str,
) -> Result<Reply, Failure> {
    match try_as_the_caller(socket, request, limit, what) {
        Tried::Answered(answer) => answer,
        Tried::NoListener => Err(no_service(socket, what)),
        Tried::Cut(failure) | Tried::Lost(failure) => Err(failure),
    }
}

/// The failure of an answer that belongs to another request.
pub fn wrong_answer(what: &str) -> Failure {
    let why = "the service gave the answer to another request";
    Failure::new(Exit::Failed, NO_ANSWER, what, why)
        .next("Restart the service, so that it has the version of the command.")
}

/// The failure of a command whose socket has no listener.
fn no_service(own: &Path, what: &str) -> Failure {
    let own = own.display();
    let why = if folders::runtime().is_none() {
        // Without the folder of the sockets, nobody can look for the service.
        format!("nothing listens on `{own}`: the service does not run, or it knows no such session")
    } else {
        format!("the service does not run: nothing listens on `{own}`")
    };
    let next = if folders::service_unit().is_some_and(|unit| unit.exists()) {
        "Repair and start the service with `agents-army setup`."
    } else {
        "Install the service with `agents-army setup`."
    };
    Failure::new(Exit::Failed, NOT_RUNNING, what, why).next(next)
}
