//! The start of a session.

mod failed;
mod first_tab;
mod home;
mod place;
mod plan;

use std::path::Path;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::sleep;

use super::config::missing;
use super::focus;
use super::list::scope_line;
use super::messages::Messages;
use super::messages::{caller_of, known};
use super::people::{NoCaller, People, of_a_session as party_of};
use super::sessions::{Sessions, failed};
use super::{Caller, Service, agents, messages, questions, started};
use crate::adapters::environment::{self, Variables};
use crate::adapters::files;
use crate::adapters::processes::{self, Process};
use crate::adapters::project::wrong_pointer;
use crate::adapters::systemd;
use crate::config::{Configuration, Context, Problem};
use crate::domain::brief::{Facts, first_message};
use crate::domain::message::{Delivery, Form};
use crate::domain::name::USER;
use crate::domain::party::Party;
use crate::domain::process::ProcessId;
use crate::domain::rank::Rank;
use crate::domain::rule::as_one_text;
use crate::domain::run::Run;
use crate::domain::session::{Instructions, KeptBrief, Session, SessionId, Superior, Tab};
use crate::domain::template::{fill, with_options};
use crate::protocol::{Answer, Exit, Failure, Opened, Order, Reply, Start};
use place::Screen;
use plan::{Draft, New, Plan};

pub use failed::watch as watch_the_failed;
pub use place::{FILE as REMEMBERED, Openings, Remembered};

const NOT_OPENED: &str = "No session opened.";
const NOT_STARTED: &str = "No agent started in this tab.";

/// The most bytes of one argument that Linux gives to a program.
pub const LONGEST_ARGUMENT: usize = 131_071;

/// A refusal or a failure of an opening.
fn refused(code: &str, why: impl Into<String>) -> Failure {
    Failure::new(Exit::Failed, code, NOT_OPENED, why)
}

/// Only one call at a time opens the general. The value is the failure of the last
/// opening.
#[derive(Debug, Default)]
pub struct OpeningOfTheGeneral(Mutex<Option<Failure>>);

/// How long the systemd of the user can take for its answer.
const LIMIT_OF_SYSTEMD: Duration = Duration::from_secs(10);

/// How often the service looks whether a caller that waits is still there.
const LOOK: Duration = Duration::from_millis(500);

/// Open a session, or name the one that can take the order. For the general of the
/// user, wait for another call that opens it.
pub async fn open(
    service: &Service,
    caller: &Caller,
    caller_pid: Option<u32>,
    order: &Order,
) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_OPENED, &error))?;
    let caller = people.caller(service, caller, caller_pid);
    let is_the_user = caller == Ok(Party::user());
    let is_nobody = matches!(caller, Err(NoCaller::Unclear(_)));
    if order.is_bare && !is_the_user && !is_nobody {
        return Ok(Reply::Help);
    }
    let caller = known(caller, NOT_OPENED)?;
    let draft = Draft::check(service, &people, &caller, order)?;
    if !is_the_user || order.rank != Some(Rank::General) {
        let ended = open_one(service, &draft, caller_pid).await?;
        return answer(service, &draft, ended).await;
    }
    let first = caller_pid.and_then(processes::read);
    let is_gone = || {
        first.as_ref().map_or_else(
            || caller_pid.is_some_and(processes::has_ended),
            |first| !processes::runs(first.id()),
        )
    };
    let general = &service.general.0;
    let must_wait = general.try_lock().is_err();
    let mut last = tokio::select! {
        last = general.lock() => last,
        () = until(is_gone) => return Ok(Reply::Nothing),
    };
    // Nobody would see what happens now.
    if is_gone() {
        return Ok(Reply::Nothing);
    }
    if order.is_bare {
        if let Some(general) = general_that_runs(service)? {
            drop(last);
            return show_the_general(service, &general).await;
        }
        if must_wait && let Some(failure) = last.clone() {
            return Err(Failure {
                exit: Exit::Failed,
                ..failure
            });
        }
    }
    let ended = open_one(service, &draft, caller_pid).await;
    *last = ended.as_ref().err().cloned();
    // The opening ended here. To show a session that fits can take long, and no other
    // call waits for that.
    drop(last);
    answer(service, &draft, ended?).await
}

/// How an opening ended without a failure.
enum Ended {
    Opened(Box<Opened>),
    /// This session can take the order, and nothing opened.
    Fits(Box<Session>),
}

async fn answer(service: &Service, draft: &Draft<'_>, ended: Ended) -> Answer {
    match ended {
        Ended::Opened(opened) => Ok(Reply::Opened(*opened)),
        Ended::Fits(session) => fits(service, draft, &session).await,
    }
}

async fn until(is_so: impl Fn() -> bool) {
    while !is_so() {
        sleep(LOOK).await;
    }
}

async fn open_one(
    service: &Service,
    draft: &Draft<'_>,
    caller_pid: Option<u32>,
) -> Result<Ended, Failure> {
    let new = match plan::plan(service, draft)? {
        Plan::Fits(session) => return Ok(Ended::Fits(session)),
        Plan::New(new) => new,
    };
    // The first message of the session needs an id.
    let numbers = service.messages.numbers();
    numbers.must_find(service, NOT_OPENED).await?;
    let variables = environment::of_a_login().await.map_err(|error| {
        refused("sessions/no-environment", error.to_string())
            .next("Start a login shell of your own, and correct what it reports.")
    })?;
    if draft.order.is_here {
        open_here(service, draft, caller_pid, variables)
    } else {
        open_in_a_tab(service, draft, &new, variables).await
    }
}

fn general_that_runs(service: &Service) -> Result<Option<Session>, Failure> {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed(NOT_OPENED, &error))?;
    let mut live = sessions.into_iter().filter(Session::is_live);
    Ok(live.find(|session| session.rank == Rank::General))
}

/// Nothing opens, so only a mistake that hides the general stops this.
async fn show_the_general(service: &Service, general: &Session) -> Answer {
    let configuration = Configuration::load(&service.folders, &Context::General);
    let mut problems = Vec::new();
    if let Ok(mut configuration) = configuration {
        problems.append(&mut configuration.problems);
        problems.extend(missing(&service.folders, &configuration));
    }
    let warnings = problems.iter().map(Problem::text);
    match focus::show(service, general).await {
        Ok(()) => Ok(there_already(general, warnings.collect())),
        Err(failure) => Err(Failure {
            warnings: warnings.collect(),
            ..failure
        }),
    }
}

fn there_already(session: &Session, warnings: Vec<String>) -> Reply {
    Reply::Opened(Opened {
        name: session.name.to_string(),
        dir: session.dir.display().to_string(),
        instead_of: None,
        was_there: true,
        start: None,
        conversation: None,
        desktop: None,
        warnings,
    })
}

/// Make the session, and let the caller become its agent.
fn open_here(
    service: &Service,
    draft: &Draft<'_>,
    caller_pid: Option<u32>,
    mut variables: Variables,
) -> Result<Ended, Failure> {
    // Other requests ran during the waits, and nothing waits from here to the
    // record of the session.
    let new = match plan::plan(service, draft)? {
        Plan::Fits(session) => return Ok(Ended::Fits(session)),
        Plan::New(new) => new,
    };
    environment::remove_the_marks_of_a_wrapper(&mut variables);
    // The caller keeps its process when it becomes the agent.
    let first = process_of(caller_pid, NOT_OPENED)?;
    let (session, mut start) = create(service, draft, &new, variables, Some(first))?;
    // The caller reads their values itself, so no other variable leaves its terminal.
    let mut names = wanted_variables(&new);
    let places = agents::places_of(service, &session);
    names.retain(|name| places.iter().all(|(place, _)| place != name));
    start.of_the_terminal = names;
    Ok(Ended::Opened(Box::new(Opened {
        start: Some(start),
        ..opened(&session, &new)
    })))
}

/// Each new tab runs in a scope of the systemd of the user, so that it goes on after the
/// end of the service. Without this systemd, nothing opens.
async fn systemd_must_answer() -> Result<(), Failure> {
    let answer = systemd::environment(LIMIT_OF_SYSTEMD).await;
    answer.map(drop).map_err(|error| {
        let why = format!("the systemd of the user does not answer: {error}");
        refused("sessions/no-systemd", why)
            .next("Start the systemd of the user, or let the user open the session with `--here`.")
    })
}

/// Make the session, and start its agent in a tab. `planned` tells which programs
/// show it.
async fn open_in_a_tab(
    service: &Service,
    draft: &Draft<'_>,
    planned: &New,
    mut variables: Variables,
) -> Result<Ended, Failure> {
    systemd_must_answer().await?;
    let screen = Screen::look(service, draft, planned).await?;
    // As in a terminal, nothing waits from here to the record of the session.
    let new = match plan::plan(service, draft)? {
        Plan::Fits(session) => return Ok(Ended::Fits(session)),
        Plan::New(new) => new,
    };
    let target = screen.target(service, draft, &new)?;
    give_the_desktop(&mut variables, &new);
    let (session, start) = create(service, draft, &new, variables.clone(), None)?;
    // The file of the tab goes away where the opening fails or ends with the service.
    let (prepared, shown) = match place::prepare(&session, start) {
        Ok((prepared, start)) => {
            let tab = screen.open(service, &new, &session, start, &target, &variables);
            (Some(prepared), tab.await)
        }
        Err(failure) => (None, Err(failure)),
    };
    let kept = shown.and_then(|(tab, warnings)| {
        service.sessions.change(&session.id, |session| {
            session.tab = Some(Tab {
                terminal: screen.terminal().to_owned(),
                window: tab.window.clone(),
                id: tab.tab.clone(),
            });
        })?;
        Ok((tab, warnings))
    });
    match kept {
        Ok((tab, warnings)) => {
            if let Some(prepared) = prepared {
                prepared.leave();
            }
            let mut opened = opened(&session, &new);
            match screen.desktop_of(&tab, &target).await {
                Ok(desktop) => opened.desktop = desktop,
                Err(warning) => opened.warnings.push(warning),
            }
            // Another opening in this project can go on.
            drop(screen);
            started::wait(service, &session.id).await;
            let now = service.sessions.one(&session.id).ok().flatten();
            opened.conversation = now.and_then(|now| now.conversation);
            opened.warnings.extend(warnings);
            Ok(Ended::Opened(Box::new(opened)))
        }
        Err(failure) => {
            drop(screen);
            drop(prepared);
            failed::give_up(service, &session).await;
            Err(failure)
        }
    }
}

/// Add what a program needs to show itself on this desktop.
fn give_the_desktop(variables: &mut Variables, new: &New) {
    environment::add_own(variables, &wanted_variables(new));
    environment::remove_the_marks_of_a_wrapper(variables);
}

fn wanted_variables(new: &New) -> Vec<String> {
    new.configuration.texts(&["run", "variables"])
}

fn opened(session: &Session, new: &New) -> Opened {
    let pointer = wrong_pointer(new.home.project.as_deref());
    Opened {
        name: session.name.to_string(),
        dir: session.dir.display().to_string(),
        instead_of: new.home.instead_of.clone(),
        was_there: false,
        start: None,
        conversation: None,
        desktop: None,
        warnings: new.warnings.iter().cloned().chain(pointer).collect(),
    }
}

/// A live session can take the order.
async fn fits(service: &Service, draft: &Draft<'_>, session: &Session) -> Answer {
    let name = &session.name;
    let mut warnings = Vec::new();
    // Only a call of the user moves the focus, whatever its result is.
    if draft.caller.is_none()
        && let Err(failure) = focus::show(service, session).await
    {
        let why = if failure.what == focus::POSSIBLY_SHOWN {
            format!("`{name}` is possibly in front: {}", failure.why)
        } else {
            format!("`{name}` did not come to the front: {}", failure.why)
        };
        if draft.brief.is_none() {
            return Err(Failure {
                exit: Exit::Failed,
                why,
                ..failure
            });
        }
        warnings.push(why);
    }
    // A brief that reaches nobody is a lost order.
    if draft.caller.is_some() || draft.brief.is_some() {
        let why = if draft.caller.is_none() {
            format!("`{name}` runs already, and nobody got the brief")
        } else {
            format!("`{name}` runs already and can take the order")
        };
        let mut failure = refused("sessions/one-fits", why);
        failure.warnings = warnings.into();
        return Err(failure.next(if draft.order.is_new {
            format!("Use `{name}`. Only one runs at a time.")
        } else {
            format!("Use `{name}`, or open a new session with `--new`.")
        }));
    }
    Ok(there_already(session, warnings))
}

/// Write the record of the session, and make its socket and its scratch folder.
/// After an error, none of them stays.
fn create(
    service: &Service,
    draft: &Draft<'_>,
    new: &New,
    mut env: Variables,
    first: Option<ProcessId>,
) -> Result<(Session, Start), Failure> {
    let superior = match &new.superior {
        Superior::User => None,
        Superior::Session(id) => Some(id),
    };
    let author = draft.caller.as_ref();
    let instructions = Instructions {
        order: draft.brief.as_ref().map(|brief| KeptBrief {
            text: brief.as_str().to_owned(),
            author: author.map_or_else(Party::user, party_of),
            is_from_the_superior: author.map(|author| &author.id) == superior,
        }),
        rules: new.configuration.rules(draft.rank),
    };
    let rules = as_one_text(&instructions.rules);
    let session = Session {
        id: Sessions::new_id(&new.sessions),
        name: new.name.clone(),
        rank: draft.rank,
        superior: new.superior.clone(),
        agent: new.agent.id.clone(),
        profile: new.agent.profile().to_owned(),
        // The command holds the first message.
        run: Run::start(new.profile.sight(), true),
        dir: new.home.dir.clone(),
        project: new.home.project.clone(),
        scope: draft.order.scope.clone(),
        generation: 1,
        conversation: None,
        conversations: Vec::new(),
        stray: None,
        tab: None,
        process: None,
        wait: None,
        instructions,
        desktop: draft.order.desktop.clone(),
        first,
        is_given_up: false,
        last_missed: None,
    };
    let scratch = service.folders.scratch(session.name.as_str());
    let mut command = agents::command_of(service, &new.agent, Some(&session), NOT_OPENED)?;
    // The files of the login shell can change the `PATH` of the terminal.
    let program = agents::find_program(&new.agent.id, &command[0], &env, NOT_OPENED)?;
    command[0] = program.display().to_string();
    let mut first = Messages::draw_up(
        Party::program(),
        party_of(&session),
        Form::Whole,
        message_of(service, new, draft, &session, &scratch)
            .trim_end()
            .to_owned(),
    );
    // Nothing waits from here to the record of the message, so it gets this number.
    first.number = service.messages.next_number();
    let given = first.as_it_arrives(&first.from, false, 0);
    let args = agents::arguments_of(service, &new.agent, &session, NOT_OPENED)?;
    command.extend(arguments_of(new, &session, args, (&rules, &given))?);
    env.extend(agents::places_of(service, &session));

    let at = |path: &Path| {
        let path = path.display().to_string();
        move |error: std::io::Error| {
            refused(
                "sessions/folder",
                format!("`{path}` cannot be made: {error}"),
            )
            .next("Make sure that this user can write there.")
        }
    };
    if session.project.is_none() {
        // The home of the general can be missing.
        files::create_folder(&session.dir).map_err(at(&session.dir))?;
    } else if !session.dir.is_dir() {
        let why = format!("the folder `{}` is gone", session.dir.display());
        return Err(refused("sessions/no-folder", why).next("Give the folder of a checkout."));
    }
    let not_kept = |error| failed(NOT_OPENED, &error);
    let own = Sessions::change_of(&session).map_err(not_kept)?;
    // It is an argument of the agent, so it is there from the start.
    first.delivery = Delivery::Arrived;
    let kept = service
        .messages
        .send_now(&service.sessions, first, vec![own]);
    kept.map_err(not_kept)?;
    let made = files::create_empty_folder(&scratch)
        .map_err(at(&scratch))
        .and_then(|()| {
            let socket = service.sessions.socket_of(&session);
            service.sessions.listen(&session).map_err(at(&socket))
        });
    if let Err(failure) = made {
        forget(service, &session);
        return Err(failure);
    }
    let start = Start {
        id: session.id.clone(),
        command,
        env,
        of_the_terminal: Vec::new(),
    };
    Ok((session, start))
}

/// The first message of a session.
fn message_of(
    service: &Service,
    new: &New,
    draft: &Draft<'_>,
    session: &Session,
    scratch: &Path,
) -> String {
    let (dir, scratch) = (
        session.dir.display().to_string(),
        scratch.display().to_string(),
    );
    let facts = Facts {
        name: session.name.as_str(),
        rank: session.rank,
        superior: new.superior_name.as_deref().filter(|name| *name != USER),
        scope: &scope_line(service, session),
        dir: &dir,
        scratch: &scratch,
        opener: draft.caller.as_ref().map(|caller| caller.name.as_str()),
    };
    first_message(&facts, draft.brief.as_ref())
}

/// The arguments of the profile, with those of the user and the first message.
fn arguments_of(
    new: &New,
    session: &Session,
    args: Vec<String>,
    (rules, message): (&str, &str),
) -> Result<Vec<String>, Failure> {
    let dir = session.dir.display().to_string();
    let words = [
        ("name", session.name.as_str()),
        ("rules", rules),
        ("message", message),
        ("dir", &dir),
    ];
    let template = &new.profile.start;
    let quiet = ["ranks", session.rank.name(), "quiet"];
    let mut more = if new.configuration.is_on(&quiet) {
        new.profile.quiet.clone()
    } else {
        Vec::new()
    };
    more.extend(args);
    let filled = with_options(template, &fill(template, &words), &more);
    let arguments = filled.ok_or_else(|| {
        let why = format!(
            "the `args` of `{}` in `agents.list` have no safe place in `start` of the profile \
             `{}`, because such an option can take the message as its value",
            new.agent.id,
            new.agent.profile()
        );
        Failure::new(Exit::Configuration, "agents/mistake", NOT_OPENED, why).next(
            "Put `--` or an option of the form `--option=value` before `{message}` in the \
             profile, as the agent allows it.",
        )
    })?;
    if arguments.iter().any(|part| part.len() > LONGEST_ARGUMENT) {
        let (what, next) = if rules.len() > message.len() {
            (
                "the text of the rules",
                "Shorten the texts in your rule files.",
            )
        } else {
            let next = "Put the details into a file, and name it in the brief.";
            ("the first message", next)
        };
        let why = format!("{what} has more than {LONGEST_ARGUMENT} bytes");
        return Err(refused("sessions/too-long", why).next(next));
    }
    Ok(arguments)
}

/// Whether the process of a new tab can become the agent of this session. A tab can
/// start after its opening failed, and another session can have the name then. The record
/// keeps this process, so that a later failure of the opening ends it.
pub fn still_counts(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    id: &SessionId,
) -> Answer {
    let first = process_of(pid, NOT_STARTED)?;
    // The id is a text of the caller, so it opens no file.
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed(NOT_STARTED, &error))?;
    let counts = |session: &Session| {
        // Another tab of the opening came first, or the session runs already. A tab asks
        // again when the service stopped before its answer.
        let is_own = session.first.is_none_or(|own| own == first);
        // Another session can know the id. The tab itself comes on the socket of the user
        // only where its own one is gone. After a start of the service, that one opens
        // first.
        let is_the_tab = match caller {
            Caller::Session(own) => own == id,
            Caller::User => {
                let own = files::open_the_name(&service.sessions.socket_of(session));
                own.is_ok_and(|own| own.is_none())
            }
        };
        is_the_tab && !session.is_given_up && session.is_live() && is_own
    };
    if sessions
        .iter()
        .any(|session| session.id == *id && counts(session))
    {
        let kept = service
            .sessions
            .change(id, |session| session.first = Some(first));
        return kept.map(|()| Reply::Nothing);
    }
    let why = "the opening of this tab failed before the tab started";
    let failure = Failure::new(Exit::Failed, "sessions/opening-is-over", NOT_STARTED, why);
    Err(failure.next("Open the session again with `agents-army open`."))
}

/// The process of a caller that becomes an agent. Without it, nobody can tell a second
/// one of the same opening.
fn process_of(pid: Option<u32>, what: &str) -> Result<ProcessId, Failure> {
    let process = pid.and_then(processes::read);
    process.as_ref().map(Process::id).ok_or_else(|| {
        let why = "the process of the caller ended, or the service cannot see it";
        let failure = Failure::new(Exit::Failed, "service/unknown-caller", what, why);
        failure.next("Run the command on the same computer as the service, in no container.")
    })
}

/// The caller did not become the agent, so the session never ran.
pub fn not_started(service: &Service, caller: &Caller, pid: Option<u32>, id: &SessionId) -> Answer {
    let people = People::look(service).map_err(|error| failed("The session stays.", &error))?;
    if caller_of(service, &people, caller, pid, NOT_OPENED)? != Party::user() {
        return Err(refused(
            "service/only-the-user",
            "only the user can do this",
        ));
    }
    let never_ran = |session: &&Session| {
        session.id == *id && session.tab.is_none() && session.conversation.is_none()
    };
    if let Some(session) = people.sessions.iter().find(never_ran) {
        forget(service, session);
    }
    Ok(Reply::Nothing)
}

/// Take back all that an opening made.
fn forget(service: &Service, session: &Session) {
    let scratch = service.folders.scratch(session.name.as_str());
    if let Err(error) = files::remove_folder(&scratch) {
        tracing::warn!("`{}` stays: {error}", scratch.display());
    }
    if let Err(error) = service.sessions.remove(session) {
        tracing::error!("`{}` stays in the list: {error}", session.name);
    }
    let party = party_of(session);
    messages::forget(service, &party);
    questions::take_back(service, &party);
}
