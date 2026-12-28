//! The background service. It works on one thread, and it is the only writer of
//! the state.
//!
//! Each request is a task of its own. Between two waits, nothing else runs, so a
//! use case reads and changes the state with no wait between them.

mod agents;
mod by_hand;
mod config;
mod doctor;
mod event;
mod focus;
mod list;
mod open;
mod pending;
mod places;
mod rules;
mod sessions;
mod stuck;

use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::runtime::Runtime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::{JoinSet, LocalSet, spawn_local};
use tokio::time::{sleep, timeout};

use crate::adapters::folders::{self, Folders};
use crate::adapters::state::{State, StateError};
use crate::adapters::{files, log, socket};
use crate::config::Context;
use crate::domain::check::Check;
use crate::domain::session::SessionId;
use crate::protocol::{Answer, Ask, Exit, Failure, Reply, Request, decode, encode};
use by_hand::AllByHand;
use open::{OpeningOfTheGeneral, Openings};
use sessions::Sessions;

/// How long an answer can take to reach its caller after a stop.
const LAST_ANSWERS: Duration = Duration::from_secs(1);

/// The pause after a caller that could not connect.
const AFTER_A_FAILURE: Duration = Duration::from_millis(100);

/// Who sent a request. Only the socket says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caller {
    User,
    Session(SessionId),
}

/// A connection, with the caller that its socket belongs to.
type Connection = (Caller, UnixStream);

/// What each request can use.
struct Service {
    folders: Folders,
    sessions: Sessions,
    by_hand: AllByHand,
    openings: Openings,
    general: OpeningOfTheGeneral,
}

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
    let tasks = tasks().map_err(|error| not_started("service/runtime", error.to_string()))?;
    let result = LocalSet::new().block_on(&tasks, serve(folders, runtime, state));
    match &result {
        Ok(()) => tracing::info!("the service stopped"),
        Err(failure) => tracing::error!("{}", failure.why),
    }
    result
}

fn tasks() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

/// Check the configuration with no service, for a host where none runs.
pub fn check_configuration(folders: &Folders, context: &Context) -> Answer {
    let tasks = tasks().map_err(|error| {
        let what = "The configuration was not checked.";
        Failure::new(Exit::Failed, "service/runtime", what, error.to_string())
    })?;
    tasks.block_on(config::check(folders, context))
}

/// Check each agent in use. `of_the_sessions` holds the agent of each live
/// session, or why nobody knows them.
pub fn check_agents(
    folders: &Folders,
    of_the_sessions: Result<BTreeSet<String>, String>,
) -> Result<Vec<Check>, Failure> {
    let what = "The agents were not checked.";
    let failed = |why: String| Failure::new(Exit::Failed, "service/runtime", what, why);
    let tasks = tasks().map_err(|error| failed(error.to_string()))?;
    let checks = tasks.block_on(doctor::agents(folders, of_the_sessions));
    checks.map_err(|error| failed(error.to_string()))
}

fn not_started(code: &str, why: String) -> Failure {
    Failure::new(Exit::Failed, code, "The service did not start.", why)
}

async fn serve(folders: &Folders, runtime: &Path, state: State) -> Result<(), Failure> {
    let socket = &folders::user_socket(runtime);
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
    let (sender, mut of_sessions) = mpsc::channel(16);
    let service = Rc::new(Service {
        folders: folders.clone(),
        sessions: Sessions::new(state, runtime, sender),
        by_hand: AllByHand::default(),
        openings: Openings::default(),
        general: OpeningOfTheGeneral::default(),
    });
    service.sessions.listen_for_each();
    spawn_local(stuck::watch_the_ends(service.clone()));
    spawn_local(stuck::watch_the_silent(service.clone()));
    tracing::info!("the service listens on {}", socket.display());
    let mut callers = JoinSet::new();
    loop {
        tokio::select! {
            caller = listener.accept() => match caller {
                Ok((stream, _)) => {
                    callers.spawn_local(answer((Caller::User, stream), service.clone()));
                }
                Err(error) => {
                    tracing::warn!("a caller did not connect: {error}");
                    // The cause, such as too many open files, needs time to go.
                    sleep(AFTER_A_FAILURE).await;
                }
            },
            Some(connection) = of_sessions.recv() => {
                callers.spawn_local(answer(connection, service.clone()));
            }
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

async fn answer((caller, stream): Connection, service: Rc<Service>) {
    // The caller waits for the answer, so its process is there during the request.
    let caller_pid = stream.peer_cred().ok().and_then(|peer| peer.pid());
    let caller_pid = caller_pid.and_then(|pid| u32::try_from(pid).ok());
    let mut stream = BufReader::new(stream);
    let mut line = Vec::new();
    match stream.read_until(b'\n', &mut line).await {
        Ok(_) if line.ends_with(b"\n") => {}
        // The caller went away before its request was whole.
        _ => return,
    }
    let answer = match decode::<Request>(&line) {
        Ok(request) => handle(&service, &caller, caller_pid, request).await,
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

async fn handle(
    service: &Service,
    caller: &Caller,
    caller_pid: Option<u32>,
    request: Request,
) -> Answer {
    let folders = &service.folders;
    match request {
        Request::Config { context, ask } => match ask {
            Ask::List => config::list(folders, &context).await,
            Ask::Get { key, all_levels } => config::get(folders, &context, &key, all_levels).await,
            Ask::Check => config::check(folders, &context).await,
        },
        Request::Open(order) => open::open(service, caller, caller_pid, &order).await,
        Request::Focus { name } => focus::focus(service, caller, &name).await,
        Request::NotStarted { id } => open::not_started(service, caller, &id),
        Request::List { live, dir } => list::list(service, live, dir.as_deref()),
        Request::Agents => agents::list(service),
        Request::Settings { agent } => agents::settings(folders, &agent),
        Request::Me => list::me(service, caller),
        Request::Pending => pending::list(service),
        Request::Rules { rank, context } => rules::show(folders, rank, &context),
        Request::Event { kind, text } => {
            match (caller, caller_pid) {
                (Caller::Session(id), pid) => event::take(service, id, pid, kind, &text)?,
                (Caller::User, Some(pid)) => event::take_by_hand(service, pid, kind, &text)?,
                (Caller::User, None) => {}
            }
            Ok(Reply::Nothing)
        }
    }
}
