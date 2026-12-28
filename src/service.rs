//! The background service. It handles one request after the other, on one
//! thread, and it is the only writer of the state.

pub mod config;

use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{SignalKind, signal};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use crate::adapters::folders::{self, Folders};
use crate::adapters::state::{State, StateError};
use crate::adapters::{files, log, socket};
use crate::protocol::{Answer, Ask, Exit, Failure, Request, decode, encode};

/// How long an answer can take to reach its caller after a stop.
const LAST_ANSWERS: Duration = Duration::from_secs(1);

/// The pause after a caller that could not connect.
const AFTER_A_FAILURE: Duration = Duration::from_millis(100);

/// Run until a signal stops it.
pub fn run(folders: &Folders, runtime: &Path) -> Result<(), Failure> {
    let state = State::open(&folders.state).map_err(|error| {
        let failure = not_started("service/state", error.to_string());
        match error {
            StateError::InUse(_) => failure.next("Stop the other service first."),
            StateError::File(..) | StateError::Overlap(..) => failure.next(
                "Make sure that this user can read and write there, and start the service again.",
            ),
            StateError::Damaged(..) => failure.next(
                "Put the file back from a backup, or remove it, and start the service again. \
                 Without the file, a part of the last change can stay.",
            ),
        }
    })?;
    let file = folders.log_file();
    log::start(&file).map_err(|error| {
        let why = format!("`{}` cannot be written: {error}", file.display());
        not_started("service/log", why)
            .next("Make sure that this user can write the file, and start the service again.")
    })?;
    let tasks = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| not_started("service/runtime", error.to_string()))?;
    let result = tasks.block_on(serve(folders, &folders::user_socket(runtime)));
    match &result {
        Ok(()) => tracing::info!("the service stopped"),
        Err(failure) => tracing::error!("{}", failure.why),
    }
    // The next service can use the state only now.
    drop(state);
    result
}

fn not_started(code: &str, why: String) -> Failure {
    Failure::new(Exit::Failed, code, "The service did not start.", why)
}

async fn serve(folders: &Folders, socket: &Path) -> Result<(), Failure> {
    let no_socket = |error: std::io::Error| {
        let why = format!("the socket `{}` does not open: {error}", socket.display());
        let next = if error.kind() == std::io::ErrorKind::AddrInUse {
            "Stop the other service first."
        } else {
            "Make sure that this user can write in that folder, and start the service again."
        };
        not_started("service/socket", why).next(next)
    };
    let mut stops = [SignalKind::terminate(), SignalKind::interrupt()]
        .map(signal)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| not_started("service/signal", error.to_string()))?;
    let (interrupt, terminate) = (stops.pop(), stops.pop());
    let (Some(mut interrupt), Some(mut terminate)) = (interrupt, terminate) else {
        return Ok(());
    };
    let listener = socket::listen(socket).map_err(no_socket)?;
    tracing::info!("the service listens on {}", socket.display());
    let mut callers = JoinSet::new();
    loop {
        tokio::select! {
            caller = listener.accept() => match caller {
                Ok((stream, _)) => {
                    callers.spawn(answer(stream, folders.clone()));
                }
                Err(error) => {
                    tracing::warn!("a caller did not connect: {error}");
                    // The cause, such as too many open files, needs time to go.
                    sleep(AFTER_A_FAILURE).await;
                }
            },
            Some(_) = callers.join_next() => {}
            _ = terminate.recv() => break,
            _ = interrupt.recv() => break,
        }
    }
    close(listener, socket, callers).await;
    Ok(())
}

/// Take no other caller, and give the last answers.
async fn close(listener: UnixListener, socket: &Path, mut callers: JoinSet<()>) {
    drop(listener);
    if let Err(error) = files::remove_if_any(socket) {
        tracing::warn!("the socket stays: {error}");
    }
    let answers = async { while callers.join_next().await.is_some() {} };
    // A caller that sent no whole request gets no answer.
    let _ = timeout(LAST_ANSWERS, answers).await;
}

async fn answer(stream: UnixStream, folders: Folders) {
    let mut stream = BufReader::new(stream);
    let mut line = Vec::new();
    match stream.read_until(b'\n', &mut line).await {
        Ok(_) if line.ends_with(b"\n") => {}
        // The caller went away before its request was whole.
        _ => return,
    }
    // Nothing waits in here, so no other request runs at the same time.
    let answer = match decode::<Request>(&line) {
        Ok(request) => handle(&folders, &request),
        Err(error) => Err(Failure::new(
            Exit::Failed,
            "service/unknown-request",
            "The service did nothing.",
            format!("it cannot read the request: {error}"),
        )
        .next("Restart the service, so that it has the version of the command.")),
    };
    let sent = match encode(&answer) {
        Ok(line) => stream.write_all(&line).await,
        Err(error) => Err(error.into()),
    };
    if let Err(error) = sent {
        tracing::warn!("an answer did not reach its caller: {error}");
    }
}

fn handle(folders: &Folders, request: &Request) -> Answer {
    let Request::Config { context, ask } = request;
    match ask {
        Ask::List => config::list(folders, context),
        Ask::Get { key, all_levels } => config::get(folders, context, key, *all_levels),
        Ask::Check => config::check(folders, context),
    }
}
