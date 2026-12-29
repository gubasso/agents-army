//! One request to the service.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::runtime_folder;
use crate::adapters::{folders, socket};
use crate::protocol::{Answer, Exit, Failure, Reply, Request, decode, encode};

/// The code of a service that runs and gives no answer.
pub const NO_ANSWER: &str = "service/no-answer";

/// Ask the service. The result is `None` where no service runs.
pub fn ask(
    socket: &Path,
    request: &Request,
    limit: Option<Duration>,
    what: &str,
) -> Option<Answer> {
    let failed = |why: String| {
        Failure::new(Exit::Failed, NO_ANSWER, what, why)
            .next("Stop the service, and start it again with `agents-army service run`.")
    };
    let line = match encode(request) {
        Ok(line) => line,
        Err(error) => return Some(Err(failed(error.to_string()))),
    };
    let answer = match socket::ask(socket, &line, limit) {
        Ok(answer) => answer,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::ConnectionRefused
            ) =>
        {
            return None;
        }
        Err(error) => return Some(Err(failed(format!("the service did not answer: {error}")))),
    };
    Some(decode::<Answer>(&answer).unwrap_or_else(|error| {
        Err(failed(format!(
            "the answer of the service cannot be read: {error}"
        )))
    }))
}

/// The variable that names the socket of a session.
pub const SOCKET: &str = "AGENTS_ARMY_SOCKET";

/// The socket of the session that runs this command, or `None` for the user.
pub fn own_socket() -> Option<PathBuf> {
    let socket = std::env::var_os(SOCKET)?;
    (!socket.is_empty()).then(|| socket.into())
}

/// The socket of the caller. A session names its own one, so only the user needs
/// the folder of the sockets.
pub fn socket_of_the_caller(what: &str) -> Result<PathBuf, Failure> {
    own_socket().map_or_else(
        || runtime_folder(what).map(|runtime| folders::user_socket(&runtime)),
        Ok,
    )
}

/// Ask the service, which must run, on the socket of the caller.
pub fn call(
    socket: &Path,
    request: &Request,
    limit: Option<Duration>,
    what: &str,
) -> Result<Reply, Failure> {
    ask(socket, request, limit, what).unwrap_or_else(|| Err(no_service(socket, what)))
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
    let is_a_session = own_socket().is_some();
    let runtime = folders::runtime();
    let of_the_user = runtime.map(|runtime| folders::user_socket(&runtime));
    let runs = of_the_user.map(|socket| socket::has_a_listener(&socket));
    if is_a_session && runs == Some(true) {
        let why = format!("the service knows no session with the socket `{own}`");
        return Failure::new(Exit::Failed, "service/unknown-session", what, why)
            .next("Open a new session with `agents-army open`.");
    }
    let why = if runs.is_none() {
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
    Failure::new(Exit::Failed, "service/not-running", what, why).next(next)
}
