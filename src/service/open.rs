//! The start of a session.

mod home;
mod plan;

use std::path::Path;

use super::places;
use super::sessions::{Sessions, failed};
use super::{Caller, Service};
use crate::adapters::environment::{self, Variables};
use crate::adapters::{files, process, terminal};
use crate::domain::brief::{Facts, first_message};
use crate::domain::name::USER;
use crate::domain::session::{Session, SessionId, State, Tab};
use crate::domain::template::{fill, with_options};
use crate::protocol::{Answer, Exit, Failure, Opened, Order, Reply, Start};
use plan::{Draft, New, Plan};

const NOT_OPENED: &str = "No session opened.";

/// The most bytes of one argument that Linux gives to a program.
const LONGEST_ARGUMENT: usize = 131_071;

/// A refusal or a failure of an opening.
fn refused(code: &str, why: impl Into<String>) -> Failure {
    Failure::new(Exit::Failed, code, NOT_OPENED, why)
}

/// Open a session, or name the one that can take the order.
pub async fn open(service: &Service, caller: &Caller, order: &Order) -> Answer {
    let draft = Draft::check(service, caller, order)?;
    let new = match plan::plan(service, &draft)? {
        Plan::Fits(session) => return fits(service, &draft, &session).await,
        Plan::New(new) => new,
    };
    let tab = if order.is_here {
        None
    } else {
        Some(places::for_a_tab(&service.folders, &new.configuration, NOT_OPENED).await?)
    };
    let variables = environment::of_a_login().await.map_err(|error| {
        refused("sessions/no-environment", error.to_string())
            .next("Start a login shell of your own, and correct what it reports.")
    })?;
    // Other requests ran during the waits, and nothing waits from here to the
    // record of the session.
    let new = match plan::plan(service, &draft)? {
        Plan::Fits(session) => return fits(service, &draft, &session).await,
        Plan::New(new) => new,
    };
    let (session, start) = create(service, &draft, &new, variables)?;
    let opened = Opened {
        name: session.name.to_string(),
        dir: session.dir.display().to_string(),
        instead_of: new.home.instead_of.clone(),
        was_there: false,
        start: None,
    };
    let Some((terminal, open)) = tab else {
        return Ok(Reply::Opened(Opened {
            start: Some(start),
            ..opened
        }));
    };
    if let Err(failure) = open_the_tab(service, &session, &start, terminal, &open).await {
        forget(service, &session);
        return Err(failure);
    }
    Ok(Reply::Opened(opened))
}

/// A live session can take the order.
async fn fits(service: &Service, draft: &Draft<'_>, session: &Session) -> Answer {
    let name = &session.name;
    // Only a call of the user moves the focus, whatever its result is.
    if draft.caller.is_none()
        && let Some(tab) = &session.tab
        && let Err(error) = places::show(&service.folders, tab).await
    {
        tracing::warn!("the tab of `{name}` did not come to the front: {error}");
    }
    // A brief that reaches nobody is a lost order.
    if draft.caller.is_some() || draft.brief.is_some() {
        let why = format!("`{name}` runs already and can take the order");
        let failure = refused("sessions/one-fits", why);
        return Err(failure.next(if draft.order.is_new {
            format!("Use `{name}`. Only one runs at a time.")
        } else {
            format!("Use `{name}`, or open a new session with `--new`.")
        }));
    }
    Ok(Reply::Opened(Opened {
        name: name.to_string(),
        dir: session.dir.display().to_string(),
        instead_of: None,
        was_there: true,
        start: None,
    }))
}

/// Write the record of the session, and make its socket and its scratch folder.
/// After an error, none of them stays.
fn create(
    service: &Service,
    draft: &Draft<'_>,
    new: &New,
    mut env: Variables,
) -> Result<(Session, Start), Failure> {
    let program = &new.profile.start[0];
    let path = env.get("PATH").map_or("", String::as_str);
    let program = process::find_program(program, path).ok_or_else(|| {
        let where_it_is_not = if program.contains('/') {
            "is no full path of a program that this user can start"
        } else {
            "is not on the `PATH` of a login shell"
        };
        let why = format!(
            "the program `{program}` of the agent `{}` {where_it_is_not}",
            new.agent
        );
        refused("agents/no-program", why)
            .next(format!("Install `{program}`, or choose another agent."))
    })?;
    let session = Session {
        id: Sessions::new_id(&new.sessions),
        name: new.name.clone(),
        rank: draft.rank,
        superior: new.superior.clone(),
        agent: new.agent.clone(),
        state: if new.profile.tells_its_start() {
            State::Starting
        } else {
            State::Unknown
        },
        dir: new.home.dir.clone(),
        project: new.home.project.clone(),
        scope: draft.order.scope.clone(),
        generation: 1,
        conversation: None,
        tab: None,
    };
    let scratch = service.folders.scratch(session.name.as_str());
    let command = command_of(new, draft, &session, &program, &scratch)?;
    let wanted = new.configuration.texts(&["run", "variables"]);
    environment::add_of_the_desktop(&mut env, &wanted);
    environment::remove_the_marks_of_a_wrapper(&mut env);
    for (name, path) in [
        ("AGENTS_ARMY_SOCKET", service.sessions.socket_of(&session)),
        ("AGENTS_ARMY_SCRATCH", scratch.clone()),
    ] {
        env.insert(name.to_owned(), path.display().to_string());
    }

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
    // Only the home of the general can be missing.
    files::create_folder(&session.dir).map_err(at(&session.dir))?;
    let not_kept = |error| failed(NOT_OPENED, &error);
    service.sessions.save(&session).map_err(not_kept)?;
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
    };
    Ok((session, start))
}

/// The command of the agent, with its first message.
fn command_of(
    new: &New,
    draft: &Draft<'_>,
    session: &Session,
    program: &Path,
    scratch: &Path,
) -> Result<Vec<String>, Failure> {
    let (dir, scratch) = (
        session.dir.display().to_string(),
        scratch.display().to_string(),
    );
    let project = new.home.project_folder.as_ref();
    let project = project.map(|(name, folder)| (name.as_str(), folder.display().to_string()));
    let facts = Facts {
        name: session.name.as_str(),
        rank: session.rank.name(),
        superior: new.superior_name.as_deref().filter(|name| *name != USER),
        scope: session.scope.as_deref(),
        project: project
            .as_ref()
            .map(|(name, folder)| (*name, folder.as_str())),
        dir: &dir,
        scratch: &scratch,
    };
    let message = first_message(&facts, draft.brief.as_ref());
    let words = [
        ("name", session.name.as_str()),
        ("rules", ""),
        ("message", &message),
        ("dir", &dir),
    ];
    let template = &new.profile.start;
    let more = new
        .configuration
        .texts(&["ranks", session.rank.name(), "args"]);
    let filled = with_options(template, &fill(template, &words), &more);
    let mut command = filled.ok_or_else(|| {
        let why = format!(
            "`ranks.{}.args` has no safe place in `start` of the agent `{}`, because such an \
             option can take the message as its value",
            session.rank.name(),
            new.agent
        );
        Failure::new(Exit::Configuration, "agents/mistake", NOT_OPENED, why).next(
            "Put `--` or an option of the form `--option=value` before `{message}` in the \
             profile, as the agent allows it.",
        )
    })?;
    // The files of the login shell can change the `PATH` of the terminal.
    command[0] = program.display().to_string();
    if command.iter().any(|part| part.len() > LONGEST_ARGUMENT) {
        let why = format!("the first message has more than {LONGEST_ARGUMENT} bytes");
        let failure = refused("sessions/too-long", why);
        return Err(failure.next("Put the details into a file, and name it in the brief."));
    }
    Ok(command)
}

async fn open_the_tab(
    service: &Service,
    session: &Session,
    start: &Start,
    terminal: String,
    open: &[String],
) -> Result<(), Failure> {
    let name = session.name.as_str();
    let input = terminal::Open {
        window: None,
        position: None,
        title: name,
        session: name,
        dir: &session.dir.display().to_string(),
        commands: std::slice::from_ref(&start.command),
        env: &start.env,
    };
    let opened = terminal::open(open, &input).await.map_err(|error| {
        refused("places/terminal", format!("`{terminal}`: {error}")).next(format!(
            "Correct the terminal or its profile, `terminals/{terminal}.toml`, and open the \
             session again."
        ))
    })?;
    service.sessions.change(&session.id, |session| {
        session.tab = Some(Tab {
            terminal,
            window: opened.window,
            id: opened.tab,
        });
    })
}

/// The caller did not become the agent, so the session never ran.
pub fn not_started(service: &Service, caller: &Caller, id: &SessionId) -> Answer {
    if *caller != Caller::User {
        return Err(refused(
            "service/only-the-user",
            "only the user can do this",
        ));
    }
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The session stays.", &error))?;
    let never_ran = |session: &&Session| {
        session.id == *id && session.tab.is_none() && session.conversation.is_none()
    };
    if let Some(session) = sessions.iter().find(never_ran) {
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
}
