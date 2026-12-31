//! The background service. It works on one thread, and it is the only writer of
//! the state.
//!
//! Each request is a task of its own. Between two waits, nothing else runs, so a
//! use case reads and changes the state with no wait between them.

mod agents;
mod at_prompt;
mod by_hand;
mod config;
mod connections;
mod doctor;
mod event;
mod failures;
mod focus;
mod health;
mod host;
mod inside;
mod items;
mod list;
mod messages;
mod numbers;
mod open;
mod own_conversation;
mod owners_by_hand;
mod pending;
mod people;
mod places;
mod questions;
mod records;
mod rules;
mod runs_by_hand;
mod seen;
mod soldiers;
mod started;
mod stuck;
mod tasks;
mod waits;

pub use host::LIMIT_OF_A_LOOK;
pub use inside::{Runner, UNCLEAR_CALLER, own_agent, run_by_nobody, who_runs_this};

use std::fs;
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::runtime::Runtime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::{JoinSet, LocalSet, spawn_local};
use tokio::time::{Instant, sleep, timeout};

use crate::adapters::folders::{self, Folders};
use crate::adapters::patience::Patience;
use crate::adapters::project::checkout_of;
use crate::adapters::socket::{Arrived, Waiting};
use crate::adapters::state::{self, State, StateError};
use crate::adapters::{files, log, signals, socket, starts};
use crate::config::Context;
use crate::domain::check::{HostCheck, HostLook};
use crate::domain::question::Question;
use crate::domain::soldier::SoldierId;
use crate::protocol::{
    Answer, Ask, Exit, Failure, Host, Release, Reply, Request, StateFiles, decode, encode,
    encode_into,
};
use by_hand::{AllByHand, LastPrograms, Profiles};
use connections::Connections;
use failures::Failures;
use items::Items;
use messages::{End, Handed, Messages};
use open::{OpeningOfTheGeneral, Openings};
use owners_by_hand::OwnersByHand;
use records::Records;
use seen::SeenAgents;
use soldiers::Soldiers;
use waits::Waits;

/// How long an answer can take to reach its caller after a stop.
const LAST_ANSWERS: Duration = Duration::from_secs(1);

/// How often the end looks whether each message has a known end.
const LOOK_AT_THE_MESSAGES: Duration = Duration::from_millis(10);

/// The pause after a caller that could not connect.
const AFTER_A_FAILURE: Duration = Duration::from_millis(100);

/// Who sent a request. Only the socket says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caller {
    User,
    Soldier(SoldierId),
}

/// A connection, with the caller that its socket belongs to.
type Connection = (Caller, UnixStream);

/// An answer, and the messages that reach the caller with it.
struct Given {
    reply: Reply,
    handed: Handed,
}

impl From<Reply> for Given {
    fn from(reply: Reply) -> Self {
        Self {
            reply,
            handed: Handed::new(),
        }
    }
}

/// What each request can use.
struct Service {
    folders: Folders,
    soldiers: Soldiers,
    by_hand: AllByHand,
    owners_by_hand: OwnersByHand,
    programs: LastPrograms,
    seen: SeenAgents,
    messages: Messages,
    questions: Records<Question>,
    items: Items,
    waits: Waits,
    failures: Failures,
    openings: Openings,
    general: OpeningOfTheGeneral,
}

/// Run until a signal stops it.
pub fn run(folders: &Folders, runtime: &Path) -> Result<(), Failure> {
    let is_in_use = |error: &StateError| matches!(error, StateError::InUse(_));
    let state = Patience::start().with(|| State::open(&folders.state), is_in_use);
    let state = state.map_err(|error| {
        let failure = not_started("service/state", error.to_string());
        match error {
            StateError::InUse(_) => failure.next("Stop the other service first."),
            StateError::File(..)
            | StateError::Overlap(..)
            | StateError::Damaged(..)
            | StateError::NoNumber(..)
            | StateError::Changed(..) => failure.next(
                "Make sure that this user can read and write there, and start the service again.",
            ),
        }
    })?;
    let file = folders.log_file();
    if let Err(error) = log::start(&file) {
        tracing::error!("`{}` cannot be written: {error}", file.display());
    }
    for journal in state::damaged_journals(&folders.state) {
        tracing::error!(
            "`{}` is damaged, so a part of the last change can stay",
            journal.display()
        );
    }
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

/// Look at the host with no answer of a service, for the cause `why`.
pub fn check_the_host(
    folders: &Folders,
    what: HostLook,
    why: String,
    is_inside: bool,
) -> Result<Vec<HostCheck>, Failure> {
    let tasks = tasks().map_err(|error| doctor::not_checked(&error))?;
    let checks = tasks.block_on(doctor::of_the_command(folders, what, why, is_inside));
    checks.map_err(|error| doctor::not_checked(&error))
}

/// Each damaged file of the state, for a host where no service runs.
pub fn check_files(folders: &Folders) -> Result<StateFiles, String> {
    let tasks = tasks().map_err(|error| error.to_string())?;
    Ok(tasks.block_on(health::look_at_the_files(folders)))
}

/// Whether the user wants notifications, for a host where no service runs.
pub fn wants_notifications(folders: &Folders) -> Result<bool, String> {
    health::notifies(folders)
}

/// What the command sees on the host, where no service answers.
pub fn look_at_the_host() -> Result<Host, String> {
    let tasks = tasks().map_err(|error| error.to_string())?;
    Ok(tasks.block_on(host::look()))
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
    signals::catch_the_ignored()
        .map_err(|error| not_started("service/signal", error.to_string()))?;
    let (interrupt, terminate) = (stops.pop(), stops.pop());
    let (Some(mut interrupt), Some(mut terminate)) = (interrupt, terminate) else {
        return Ok(());
    };
    let folder = socket.parent().unwrap_or(runtime);
    files::create_folder(folder).map_err(no_socket)?;
    // A sandbox opens these folders by their paths, so no path holds a link.
    let real = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    let runtime = &real(runtime);
    let mut folders = folders.clone();
    folders.state = real(&folders.state);
    let (sender, mut of_soldiers) = mpsc::channel(16);
    let soldiers = Soldiers::new(state, runtime, sender);
    let not_read = |error: StateError| not_started("service/state", error.to_string());
    let service = Rc::new(Service {
        folders,
        messages: Messages::load(&soldiers).map_err(not_read)?,
        questions: Records::of_a_letter(&soldiers, "questions", 'd').map_err(not_read)?,
        items: Items::load(&soldiers).map_err(not_read)?,
        waits: Waits::load(&soldiers).map_err(not_read)?,
        failures: Failures::load(&soldiers),
        seen: SeenAgents::load(&soldiers),
        owners_by_hand: OwnersByHand::load(&soldiers),
        by_hand: AllByHand::load(&soldiers),
        soldiers,
        programs: LastPrograms::default(),
        openings: Openings::default(),
        general: OpeningOfTheGeneral::default(),
    });
    // The last service can end between an answer and this message.
    tasks::tell_the_owners(&service);
    // A mistake that comes later finds the programs of each profile.
    let _ = Profiles::load(&service);
    failures::take_the_lines(&service);
    starts::remove_each();
    let patience = Patience::start();
    service.soldiers.listen_for_each(patience);
    // It comes last, so who reaches it finds the socket of each soldier too.
    let listener = patience.with(|| socket::listen(socket), socket::is_in_use);
    let listener = listener.map_err(no_socket)?;
    let interrupted = started::Interrupted::go_on(&service);
    spawn_local(stuck::watch_the_ends(service.clone(), interrupted));
    spawn_local(stuck::watch_the_silent(service.clone()));
    spawn_local(at_prompt::watch(service.clone()));
    spawn_local(started::watch(service.clone()));
    spawn_local(failures::watch(service.clone()));
    spawn_local(open::watch_the_failed(service.clone()));
    spawn_local(each_minute(starts::remove_the_late));
    spawn_local(messages::watch(service.clone()));
    spawn_local(messages::find_the_numbers(service.clone()));
    spawn_local(waits::find_the_number(service.clone()));
    spawn_local(waits::watch_the_ends(service.clone()));
    spawn_local(find_the_last_question(service.clone()));
    spawn_local(items::keep_the_history(service.clone()));
    tracing::info!("the service listens on {}", socket.display());
    let mut callers = JoinSet::new();
    let held = Connections::default();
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
            Some(connection) = of_soldiers.recv() => {
                let own = answer_a_soldier(connection, service.clone(), held.clone());
                callers.spawn_local(own);
            }
            Some(_) = callers.join_next() => {}
            _ = terminate.recv() => break,
            _ = interrupt.recv() => break,
        }
    }
    close(&service, listener, socket, callers).await;
    Ok(())
}

async fn each_minute(act: impl Fn()) {
    loop {
        sleep(Duration::from_secs(60)).await;
        act();
    }
}

/// Look at the start for the last number of the questions, where it is lost.
async fn find_the_last_question(service: Rc<Service>) {
    service.questions.numbers.find(&service).await;
}

/// Take no other caller, and give the last answers and the last messages.
async fn close(service: &Service, listener: UnixListener, socket: &Path, mut callers: JoinSet<()>) {
    drop(listener);
    if let Err(error) = files::remove_if_any(socket) {
        tracing::warn!("the socket stays: {error}");
    }
    service.messages.stop(&service.soldiers);
    let answers = async {
        while callers.join_next().await.is_some() {}
        while service.messages.moves() {
            sleep(LOOK_AT_THE_MESSAGES).await;
        }
    };
    // A caller that sent no whole request gets no answer.
    let _ = timeout(LAST_ANSWERS, answers).await;
}

async fn answer((caller, stream): Connection, service: Rc<Service>) {
    // The caller waits for the answer, so its process is there during the request.
    let caller_pid = stream.peer_cred().ok().and_then(|peer| peer.pid());
    let caller_pid = caller_pid.and_then(|pid| u32::try_from(pid).ok());
    let mut stream = BufReader::new(stream);
    let end = socket::end_of_a_request();
    let line = match socket::arrive(&mut stream, &service.folders.state, end).await {
        Ok(Arrived::Whole(line)) => line,
        Ok(Arrived::Cut) => return,
        Ok(Arrived::TooSlow) => return tracing::warn!("a request did not arrive in time"),
        Ok(Arrived::TooLarge) => return refuse(&service, &mut stream, too_large(None)).await,
        Err(error) => {
            let why = format!("the request has no place in the folder of the state: {error}");
            let failure = Failure::new(Exit::Failed, "service/request", UNCHANGED, why)
                .next("Make sure that the disk has space.");
            return refuse(&service, &mut stream, failure).await;
        }
    };
    let request = match decode::<Request>(&line) {
        Ok(request) => request,
        Err(error) => {
            let failure = Failure::new(
                Exit::Failed,
                "service/unknown-request",
                "The service did nothing.",
                format!("it cannot read the request: {error}"),
            )
            .next("Restart the service, so that it has the version of the command.");
            return refuse(&service, &mut stream, failure).await;
        }
    };
    if !is_released(&mut stream, end).await {
        return tracing::info!("a caller did not wait for its request, which changes nothing");
    }
    let given = match request {
        Request::Wait => return messages::wait(&service, &caller, caller_pid, stream).await,
        request => handle(&service, &caller, caller_pid, request).await,
    };
    let (answer, handed): (Answer, Handed) = match given {
        Ok(given) => (Ok(given.reply), given.handed),
        Err(failure) => (Err(failure), Handed::new()),
    };
    let sent = send(&service, &mut stream, answer).await;
    // A command prints nothing of an answer that is not whole.
    let end = if sent.is_ok() { End::Arrived } else { End::Not };
    service.messages.end(&service.soldiers, &handed, end);
    if let Err(error) = sent {
        tracing::warn!("an answer did not reach its caller: {error}");
    }
}

// SATISFIES service:request-runs-to-its-end
/// Whether the caller of a whole request still waits for it. A service that hung finds
/// also the requests whose commands ended in the meantime. Such a request must do
/// nothing: a second message would arrive, and the call of an ended `message wait` would
/// end a newer one.
async fn is_released(stream: &mut BufReader<UnixStream>, end: Instant) -> bool {
    let confirmation: Answer = Ok(Reply::Confirms);
    let (Ok(confirmation), Ok(release)) = (encode(&confirmation), encode(&Release::Go)) else {
        return false;
    };
    socket::is_released(stream, &confirmation, &release, end).await
}

async fn send(
    service: &Service,
    stream: &mut BufReader<UnixStream>,
    answer: Answer,
) -> io::Result<()> {
    let line = Waiting::new(&service.folders.state, |file| encode_into(file, &answer));
    // From here, only the parts on their way are in memory.
    drop(answer);
    match line {
        Ok(line) => line.send(stream).await,
        Err(error) => {
            let why = format!("the answer has no place in the folder of the state: {error}");
            let failure = Failure::new(Exit::Failed, "service/answer", NO_ANSWER, why)
                .next("Make sure that the disk has space. The request itself ran to its end.");
            stream.write_all(&encode(&Answer::Err(failure))?).await
        }
    }
}

const NO_ANSWER: &str = "The answer did not arrive.";
const UNCHANGED: &str = "The request changed nothing.";

/// Give only an error to a caller, whose request changes nothing.
async fn refuse(service: &Service, stream: &mut BufReader<UnixStream>, failure: Failure) {
    if let Err(error) = send(service, stream, Err(failure)).await {
        tracing::warn!("a refusal did not reach its caller: {error}");
    }
}

/// The failure of a request above the limit. The size is known only before it goes out.
pub fn too_large(size: Option<usize>) -> Failure {
    let limit = socket::LARGEST_REQUEST;
    let size = size.map_or_else(|| "more".to_owned(), |size| format!("{size} bytes"));
    let mib = limit / (1024 * 1024);
    let why = format!(
        "the request has {size}, and the service takes at most {mib} MiB, which are {limit} bytes"
    );
    Failure::new(Exit::Failed, "service/too-large", UNCHANGED, why).next("Give a shorter text.")
}

/// Answer the connection of a soldier within its limit.
async fn answer_a_soldier(connection: Connection, service: Rc<Service>, held: Connections) {
    let Caller::Soldier(id) = &connection.0 else {
        return answer(connection, service).await;
    };
    let Some(_held) = held.hold(id) else {
        let why = format!(
            "this soldier has {} open connections, and the service takes no other one",
            connections::MOST
        );
        let failure = Failure::new(Exit::Failed, "service/too-many-connections", UNCHANGED, why);
        let failure = failure.next("Wait until another command of this soldier ends.");
        let mut stream = BufReader::new(connection.1);
        return refuse(&service, &mut stream, failure).await;
    };
    answer(connection, service).await;
}

async fn handle(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    request: Request,
) -> Result<Given, Failure> {
    if request.depends_on_the_caller() {
        let somebody = people::must_be_somebody(service, caller, pid);
        somebody.map_err(|cause| messages::unknown_caller(cause, UNCHANGED))?;
    }
    match request {
        Request::Event { kind, text } => event::take(service, caller, pid, kind, &text).await,
        Request::Message { to, text } => messages::send(service, caller, pid, &to, &text)
            .await
            .map(Given::from),
        Request::Messages => messages::list(service, caller, pid),
        Request::ShowMessage { id } => messages::show(service, caller, pid, &id),
        request => ask(service, caller, pid, request).await.map(Given::from),
    }
}

/// A request whose answer carries no message.
async fn ask(service: &Service, caller: &Caller, pid: Option<u32>, request: Request) -> Answer {
    let folders = &service.folders;
    match request {
        Request::Config { context, ask } => {
            let context = context_of(service, caller, context);
            match ask {
                Ask::List => config::list(folders, &context).await,
                Ask::Get { key, all_levels } => {
                    config::get(folders, &context, &key, all_levels).await
                }
                Ask::Check => config::check(folders, &context).await,
            }
        }
        Request::Open(order) => open::open(service, caller, pid, &order).await,
        Request::Focus { name } => focus::focus(service, caller, pid, &name).await,
        Request::NotStarted { id } => open::not_started(service, caller, pid, &id),
        Request::Start { id } => open::still_counts(service, caller, pid, &id),
        Request::List { live, dir } => list::list(service, caller, live, dir.as_deref()),
        Request::Agents => agents::list(service),
        Request::Look(what) => doctor::of_the_service(service, what).await,
        Request::Settings { agent } => agents::settings(folders, &agent),
        Request::Me => list::me(service, caller, pid),
        Request::Failed { command, error } => {
            failures::take(service, caller, pid, &command, &error)
        }
        Request::Pending => pending::list(service, caller, pid),
        Request::Rules { rank, context } => {
            rules::show(folders, rank, &context_of(service, caller, context))
        }
        Request::Question { asked, task } => {
            questions::ask(service, caller, pid, asked, task.as_deref()).await
        }
        Request::Answer { id, text } => questions::answer(service, caller, pid, &id, &text).await,
        Request::Assign { id, aide } => questions::assign(service, caller, pid, &id, &aide).await,
        Request::Tasks { owner, view } => {
            tasks::show(service, caller, pid, owner.as_deref(), &view)
        }
        Request::ChangeTasks { owner, change } => {
            tasks::change(service, caller, pid, owner.as_deref(), &change)
        }
        Request::Health => health::tell(service),
        Request::Host => Ok(Reply::Host(host::look().await)),
        Request::Files => Ok(Reply::Files(
            health::look_at_the_files(&service.folders).await,
        )),
        // `answer` and `handle` take these.
        Request::Event { .. }
        | Request::Message { .. }
        | Request::Messages
        | Request::ShowMessage { .. }
        | Request::Wait => Ok(Reply::Nothing),
    }
}

/// The context of a call. A soldier tells the root of a linked worktree where its
/// repository does not.
fn context_of(service: &Service, caller: &Caller, context: Context) -> Context {
    let root = || {
        let (Context::Folder(folder) | Context::Project(folder)) = &context else {
            return None;
        };
        let soldiers = service.soldiers.all().ok()?;
        let known = list::root_of_the_caller(&soldiers, caller)?;
        checkout_of(Path::new(folder)).ok()??.root(&[known])
    };
    root().map_or(context, |root| Context::Root(root.display().to_string()))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    // VERIFIES service:state-is-private
    #[tokio::test(start_paused = true)]
    async fn a_look_comes_once_a_minute() {
        let looks = Cell::new(0);
        let each = each_minute(|| looks.set(looks.get() + 1));
        let _ = timeout(Duration::from_secs(605), each).await;
        assert_eq!(looks.get(), 10);
    }
}
