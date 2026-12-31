//! `message wait`, which stays in the background until a text is there.

use std::io::{Error, ErrorKind};
use std::path::PathBuf;
use std::time::Duration;

use tokio::time::{Instant, sleep, timeout_at};

use super::client;
use crate::adapters::folders;
use crate::adapters::processes::EndOf;
use crate::adapters::socket::LongCall;
use crate::protocol::{Answer, Exit, Failure, Receipt, Reply, Request, decode, encode};
use crate::service::own_agent;
use crate::ui;

/// The pause between two tries to reach the service.
const PAUSE: Duration = Duration::from_secs(1);

/// How long a command that cannot see its agent goes on with no answer of the service.
/// Without both, it never learns that nobody needs it. The clock stands still while the
/// host sleeps.
const LONGEST_SILENCE: Duration = Duration::from_hours(24);

/// Wait for a text, print it, and end with this code.
pub fn run(code: u8) -> Result<Exit, Failure> {
    let Some(socket) = client::own_socket() else {
        return Ok(Exit::Done);
    };
    let agent = match own_agent(&socket).map(EndOf::process) {
        // It ended after the look.
        Some(None) => return Ok(Exit::Done),
        Some(agent) => agent,
        // A sandbox can hide it, or it ended before. The service can tell.
        None => None,
    };
    let wait = Wait {
        socket,
        of_the_user: folders::runtime().map(|runtime| folders::user_socket(&runtime)),
        request: encode(&Request::Wait).map_err(|error| not_printed(&error.into()))?,
        agent,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| not_printed(&error))?
        .block_on(wait.run(code))
}

/// One `message wait` of a soldier.
struct Wait {
    socket: PathBuf,
    /// `None` where nobody knows the folder of the sockets.
    of_the_user: Option<PathBuf>,
    request: Vec<u8>,
    /// `None` where this command cannot see it.
    agent: Option<EndOf>,
}

/// What one try to reach the service gives.
enum Try {
    /// The command has nothing to do.
    Over,
    Text(LongCall, String),
    /// The service waits for a text.
    Waits(LongCall),
    /// The service answered, and the next try can give more.
    Later,
    NoAnswer,
}

impl Wait {
    async fn run(&self, code: u8) -> Result<Exit, Failure> {
        let end = async {
            match &self.agent {
                Some(agent) => agent.comes().await,
                None => std::future::pending().await,
            }
        };
        let text = tokio::select! {
            biased;
            () = end => None,
            text = self.text() => text?,
        };
        match text {
            Some((mut call, text)) => self.print(&mut call, &text, code).await,
            None => Ok(Exit::Done),
        }
    }

    /// The text of the service, or `None` where the command is over. Each failure of the
    /// service can go away, for example with a restart.
    async fn text(&self) -> Result<Option<(LongCall, String)>, Failure> {
        let mut last = Instant::now();
        loop {
            let end = last + LONGEST_SILENCE;
            let tried = match &self.agent {
                Some(_) => self.reach().await,
                None => timeout_at(end, self.reach()).await.unwrap_or(Try::NoAnswer),
            };
            match tried {
                Try::Over => return Ok(None),
                Try::Text(call, text) => return Ok(Some((call, text))),
                Try::Waits(mut call) => {
                    match answer(&mut call).await {
                        Some(Ok(Reply::Nothing)) => return Ok(None),
                        Some(Ok(Reply::ForTheAgent(text))) => return Ok(Some((call, text))),
                        _ => {}
                    }
                    last = Instant::now();
                }
                Try::Later => last = Instant::now(),
                Try::NoAnswer if self.agent.is_none() && Instant::now() >= end => {
                    return Err(no_answer());
                }
                Try::NoAnswer => {}
            }
            sleep(PAUSE).await;
        }
    }

    async fn reach(&self) -> Try {
        let Ok(mut call) = LongCall::start(&self.socket, &self.request).await else {
            return self.look_for_the_soldier().await;
        };
        match answer(&mut call).await {
            Some(Ok(Reply::Nothing)) => Try::Over,
            Some(Ok(Reply::ForTheAgent(text))) => Try::Text(call, text),
            Some(Ok(Reply::Waits)) => Try::Waits(call),
            Some(_) => Try::Later,
            None => Try::NoAnswer,
        }
    }

    /// Whether the service runs and has no socket for this soldier. An agent can outlive
    /// its soldier, and no text comes for it then.
    async fn look_for_the_soldier(&self) -> Try {
        // The service opens the socket of the user as the last one, so its answer there
        // tells that the one of each soldier is open.
        let Some(of_the_user) = &self.of_the_user else {
            return Try::NoAnswer;
        };
        let Ok(mut call) = LongCall::start(of_the_user, &self.request).await else {
            return Try::NoAnswer;
        };
        if answer(&mut call).await.is_none() {
            return Try::NoAnswer;
        }
        // Each other error, such as a full queue, tells nothing about the soldier.
        let has_no_listener = |error: &Error| {
            matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::ConnectionRefused
            )
        };
        let own = LongCall::start(&self.socket, &self.request).await;
        if own.is_err_and(|error| has_no_listener(&error)) {
            Try::Over
        } else {
            Try::Later
        }
    }

    async fn print(&self, call: &mut LongCall, text: &str, code: u8) -> Result<Exit, Failure> {
        let printed = if self.agent.as_ref().is_some_and(EndOf::is_here) {
            Ok(false)
        } else {
            ui::text_for_a_reader(text)
        };
        let receipt = if matches!(printed, Ok(true)) {
            Receipt::Printed
        } else {
            Receipt::NotPrinted
        };
        // Without the receipt, the service names the text to the agent once more.
        if let Ok(line) = encode(&receipt) {
            let _ = call.say(&line).await;
        }
        match printed {
            Ok(true) => Ok(Exit::Chosen(code)),
            Ok(false) => Ok(Exit::Done),
            Err(error) => Err(not_printed(&error)),
        }
    }
}

/// The next answer, or `None` where none came.
async fn answer(call: &mut LongCall) -> Option<Answer> {
    let line = call.answer().await.ok()?;
    decode::<Answer>(&line).ok()
}

fn no_answer() -> Failure {
    let hours = LONGEST_SILENCE.as_secs() / 3600;
    let why = format!(
        "the service gave no answer for {hours} hours, and this command cannot see the agent of \
         its soldier, which a sandbox possibly hides"
    );
    let what = "The command waits no longer for a text.";
    Failure::new(Exit::Failed, client::NO_ANSWER, what, why)
        .next("The user has to run `agents-army doctor service`.")
}

fn not_printed(error: &Error) -> Failure {
    let what = "The text was not printed.";
    Failure::new(Exit::Failed, "program/output", what, error.to_string())
        .next("Read it with `agents-army message list`.")
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES service:missing-service-is-named
    #[tokio::test(start_paused = true)]
    async fn a_hidden_command_ends_after_a_day_with_no_answer() {
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("sock");
        let wait = Wait {
            of_the_user: Some(home.path().join("user.sock")),
            request: Vec::new(),
            agent: None,
            socket: socket.clone(),
        };
        let start = Instant::now();
        let failure = wait.run(2).await.unwrap_err();
        let hours = |start: Instant| start.elapsed().as_secs() / 3600;
        assert_eq!((failure.exit, hours(start)), (Exit::Failed, 24));
        for cause in ["no answer for 24 hours", "cannot see the agent"] {
            assert!(failure.why.contains(cause), "{}", failure.why);
        }

        // A listener that takes the call and says nothing gives no answer either.
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let start = Instant::now();
        assert!(wait.run(2).await.is_err());
        assert_eq!(hours(start), 24);
        drop(listener);
    }
}
