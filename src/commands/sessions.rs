//! `open`, `focus`, `list`, and `whoami`.

use std::io::{self, IsTerminal as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{client, help};
use crate::adapters::{files, process};
use crate::cli::sessions::{FocusArgs, ListArgs, OpenArgs, StartArgs, WhoamiArgs};
use crate::domain::rank::Rank;
use crate::domain::session::SessionId;
use crate::domain::text::visible;
use crate::protocol::{Exit, Failure, GivenBrief, Me, Opened, Order, Reply, Request, Start};
use crate::ui;

const NOT_OPENED: &str = "No session opened.";
const NOT_STARTED: &str = "No agent started in this tab.";
const NOT_FOCUSED: &str = "Nothing came to the front.";
const NOT_SHOWN: &str = "The sessions were not shown.";
const NOT_KNOWN: &str = "The session was not shown.";

/// How long the process of a new tab waits for the answer of a service that runs.
const TO_ANSWER: Duration = Duration::from_secs(10);

pub fn open(args: OpenArgs) -> Result<Exit, Failure> {
    open_or_show(args, false)
}

fn open_or_show(args: OpenArgs, is_bare: bool) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_OPENED)?;
    let from = current_folder(NOT_OPENED)?;
    let dir = args.dir.map(|dir| text_of(&from.join(dir), NOT_OPENED));
    let dir = dir.transpose()?;
    let has_a_terminal = || io::stdin().is_terminal() && io::stdout().is_terminal();
    let is_here = args.here || (!args.tab && client::own_socket().is_none() && has_a_terminal());
    let order = Order {
        rank: args.rank,
        dir,
        from: text_of(&from, NOT_OPENED)?,
        name: args.name,
        brief: args.brief.as_deref().map(brief).transpose()?,
        scope: args.scope,
        superior: args.superior,
        agent: args.agent,
        desktop: args.desktop,
        is_new: args.new,
        is_here,
        is_bare,
    };
    match client::call(&socket, &Request::Open(order), None, NOT_OPENED)? {
        Reply::Opened(opened) => {
            ui::sessions::opened(&opened)?;
            let start = opened.start.as_ref();
            start.map_or(Ok(Exit::Done), |start| {
                become_the_agent(&socket, &opened, start)
            })
        }
        Reply::Help => help(),
        _ => Err(client::wrong_answer(NOT_OPENED)),
    }
}

/// Show the general that runs, or open one.
pub fn show_the_general() -> Result<Exit, Failure> {
    let general = OpenArgs {
        rank: Some(Rank::General),
        ..OpenArgs::default()
    };
    open_or_show(general, true)
}

pub fn focus(args: FocusArgs) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_FOCUSED)?;
    let request = Request::Focus { name: args.session };
    match client::call(&socket, &request, None, NOT_FOCUSED)? {
        Reply::Place(place) => {
            ui::sessions::place(&place)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_FOCUSED)),
    }
}

/// Read the brief with the access of the caller.
fn brief(file: &Path) -> Result<GivenBrief, Failure> {
    let failure = |why: String| {
        Failure::new(Exit::Failed, "sessions/brief", NOT_OPENED, why)
            .next("Give a text file with the order, or `-` for stdin.")
    };
    let (text, source) = if file == Path::new("-") {
        let text = files::read_up_to(io::stdin().lock(), files::BY_HAND);
        (
            text.map_err(|error| failure(format!("stdin cannot be read: {error}")))?,
            None,
        )
    } else {
        let (text, source) =
            files::read_with_its_source(file, files::BY_HAND).map_err(|error| {
                let name = file.display().to_string();
                failure(format!("`{}` cannot be read: {error}", visible(&name)))
            })?;
        (text, Some(source))
    };
    let text = String::from_utf8(text);
    let text = text.map_err(|_| failure("the brief is no UTF-8".to_owned()))?;
    Ok(GivenBrief { text, file: source })
}

/// Become the agent in a new tab, where the opening of its session still counts.
pub fn start(args: StartArgs) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_STARTED)?;
    let id = SessionId(args.id);
    let request = Request::Start { id };
    match client::call(&socket, &request, Some(TO_ANSWER), NOT_STARTED)? {
        Reply::Nothing => {
            let (program, error) = process::become_in_place(&args.agent);
            let program = visible(&program);
            let why = format!("`{program}` does not start: {error}");
            let failure = Failure::new(Exit::Failed, "sessions/not-started", NOT_STARTED, why);
            Err(failure.next("Correct the program of the agent, and open the session again."))
        }
        _ => Err(client::wrong_answer(NOT_STARTED)),
    }
}

/// Start the agent in the place of this process. It returns only after an error.
fn become_the_agent(socket: &Path, opened: &Opened, start: &Start) -> Result<Exit, Failure> {
    let error = process::become_program(&start.command, &start.env, Path::new(&opened.dir));
    let id = start.id.clone();
    let request = Request::NotStarted { id };
    let gone = client::call(socket, &request, None, NOT_OPENED);
    let why = format!("`{}` does not start: {error}", start.command[0]);
    let failure = Failure::new(Exit::Failed, "sessions/not-started", NOT_OPENED, why);
    Err(failure.next(if gone.is_ok() {
        "Correct the program of the agent, and open the session again.".to_owned()
    } else {
        format!("Correct the program. `{}` stays in the list.", opened.name)
    }))
}

pub fn list(args: ListArgs) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_SHOWN)?;
    let dir = args.dir.map(|dir| {
        // A full path counts also where the current folder is gone.
        if dir.is_absolute() {
            text_of(&dir, NOT_SHOWN)
        } else {
            text_of(&current_folder(NOT_SHOWN)?.join(dir), NOT_SHOWN)
        }
    });
    let request = Request::List {
        live: args.live,
        dir: dir.transpose()?,
    };
    match client::call(&socket, &request, None, NOT_SHOWN)? {
        Reply::Sessions(sessions) => {
            ui::sessions::list(&sessions, args.json)?;
            Ok(Exit::Done)
        }
        _ => Err(client::wrong_answer(NOT_SHOWN)),
    }
}

pub fn whoami(args: &WhoamiArgs) -> Result<Exit, Failure> {
    let socket = client::socket_of_the_caller(NOT_KNOWN)?;
    match client::call(&socket, &Request::Me, None, NOT_KNOWN)? {
        Reply::Me(me) => show_me(&me, args),
        _ => Err(client::wrong_answer(NOT_KNOWN)),
    }
}

fn show_me(me: &Me, args: &WhoamiArgs) -> Result<Exit, Failure> {
    let (session, kept) = (&me.session, me.instructions.as_ref());
    if session.rank.is_none() {
        if args.rules {
            let why = format!(
                "`{}` has no rank, and the program knows no rules that it got",
                session.name
            );
            return Err(
                Failure::new(Exit::Failed, "sessions/no-rank", NOT_KNOWN, why)
                    .next("Run `agents-army whoami` with no `--rules`."),
            );
        }
    } else if kept.is_none() {
        let why = format!(
            "an older version of the program opened `{}`, and kept neither its order nor its rules",
            session.name
        );
        if args.rules {
            let rank = session.rank.map_or("<rank>", Rank::name);
            let failure = Failure::new(Exit::Failed, "sessions/not-kept", NOT_KNOWN, why);
            return Err(failure.next(format!(
                "Run `agents-army rules show {rank}`, which shows the rules of a new session."
            )));
        }
        ui::warn(&[format!("The order is not known: {why}.")]);
    }
    let order = kept.and_then(|kept| kept.order.as_deref());
    let rules = kept.filter(|_| args.rules).map(|kept| &kept.rules[..]);
    if args.json {
        ui::sessions::me_as_json(session, order, rules)?;
    } else {
        ui::sessions::me(session, order, rules)?;
    }
    Ok(Exit::Done)
}

fn no_folder(what: &str, why: String) -> Failure {
    Failure::new(Exit::Failed, "sessions/no-folder", what, why)
}

pub fn current_folder(what: &str) -> Result<PathBuf, Failure> {
    std::env::current_dir().map_err(|error| {
        let why = format!("the current folder cannot be read: {error}");
        no_folder(what, why).next("Go to a folder that exists.")
    })
}

pub fn text_of(folder: &Path, what: &str) -> Result<String, Failure> {
    folder.to_str().map(str::to_owned).ok_or_else(|| {
        let why = format!("the name of the folder is no UTF-8: {}", folder.display());
        no_folder(what, why).next("Give the folder another name.")
    })
}
