//! One request to the service.

use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use crate::adapters::{folders, socket};
use crate::protocol::{Answer, Exit, Failure, Request, decode, encode};

/// The code of a service that runs and gives no answer.
pub const NO_ANSWER: &str = "service/no-answer";

/// Ask the service. The result is `None` where no service runs.
pub fn ask(
    runtime: &Path,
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
    let answer = match socket::ask(&folders::user_socket(runtime), &line, limit) {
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

/// The failure of a command that needs the service.
pub fn no_service(runtime: &Path, what: &str) -> Failure {
    let socket = folders::user_socket(runtime);
    let why = format!(
        "the service does not run: nothing listens on `{}`",
        socket.display()
    );
    Failure::new(Exit::Failed, "service/not-running", what, why)
        .next("Start the service with `agents-army service run`.")
}
