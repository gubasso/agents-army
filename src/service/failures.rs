//! The failures that nobody reads on a screen: each one is a line in the log, and the
//! ones that no agent reads are items too.
//!
//! A line of a session leaves its folder in three steps: the move of the file, the
//! items, and the removal of the file. The last two are one change of the state, so a
//! crash at any point makes no second item and loses none. With a damaged list of
//! failures, each line waits where it is.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::sleep;

use super::people::People;
use super::records::write;
use super::sessions::{Sessions, failed};
use super::{Caller, Service, stuck};
use crate::adapters::state::{Change, StateError};
use crate::adapters::{clock, failure_files, files};
use crate::domain::failure::{
    self, Failed, Line, Taken, What, in_one_line, is_an_event, needs_an_item,
};
use crate::domain::party::{Party, PartyId};
use crate::domain::session::{Session, SessionId};
use crate::protocol::{Answer, Reply};

/// The file of the state with each failure that waits.
pub const FILE: &str = "failures.json";

/// The folder of the state with the files that left the folders of their sessions.
const MOVED: &str = "failures";

/// How often a running service looks for lines that it did not get as a request.
const LOOK: Duration = Duration::from_secs(10);

/// What a line of another form counts as.
const EVENT: &str = "agents-army event";

const NOT_KEPT: &str = "The failure was not kept.";

/// What the file holds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Kept {
    waiting: Vec<Failed>,
    /// How far the service read its log.
    log: u64,
}

pub struct Failures {
    waiting: RefCell<Vec<Failed>>,
    log: Cell<u64>,
    /// Whether the file keeps them. A damaged one stays as it is, and then no line
    /// leaves its place.
    is_kept: bool,
    /// What went wrong at the last look at the lines, so that the log tells it once.
    problems: RefCell<BTreeSet<String>>,
}

/// A failure and its time.
type New = (What, String);

impl Failures {
    pub fn load(sessions: &Sessions) -> Self {
        let (kept, is_kept) = match sessions.read::<Kept>(FILE) {
            Ok(kept) => (kept.unwrap_or_default(), true),
            Err(error) => {
                tracing::error!("{error}");
                (Kept::default(), false)
            }
        };
        Self {
            waiting: RefCell::new(kept.waiting),
            log: Cell::new(kept.log),
            is_kept,
            problems: RefCell::default(),
        }
    }

    /// Every failure that waits for the user.
    pub fn all(&self) -> Vec<Failed> {
        self.waiting.borrow().clone()
    }

    /// Make the items of new failures in one change with others.
    fn keep(
        &self,
        service: &Service,
        new: Vec<New>,
        log: u64,
        mut changes: Vec<Change>,
    ) -> Result<(), StateError> {
        let mut waiting = self.all();
        let (first, numbered) = stuck::new_numbers(service);
        let count = failure::add(&mut waiting, new, first);
        if count > 0 {
            changes.extend(numbered(first + count - 1)?);
        }
        let kept = Kept { waiting, log };
        if self.is_kept {
            changes.push(write(FILE.into(), &kept)?);
        }
        service.sessions.commit(&changes)?;
        self.waiting.replace(kept.waiting);
        self.log.set(log);
        Ok(())
    }
}

/// Take the failure of a command that has no terminal.
pub fn take(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    command: &str,
    error: &str,
) -> Answer {
    let not_kept = |error| failed(NOT_KEPT, &error);
    let people = People::look(service).map_err(not_kept)?;
    let session = match caller {
        // Its agent can be another one inside the session, and the settings are the same.
        Caller::Session(id) => people.now_of(id),
        Caller::User => None,
    };
    let of = session.or_else(|| people.caller(service, caller, pid));
    let (command, error) = (in_one_line(command), in_one_line(error));
    let is_the_user = of.as_ref().is_some_and(|of| of.id == PartyId::User);
    let makes_an_item = is_the_user || is_an_event(&command);
    let line = Line {
        at: clock::now(),
        taken: if makes_an_item && !service.failures.is_kept {
            Taken::NotKept
        } else {
            Taken::ByTheService
        },
        caller: of.as_ref().map_or("unknown", |of| &of.name).to_owned(),
        command,
        error,
    };
    add_to_the_log(service, &line.written());
    if makes_an_item {
        let of = of.filter(|_| !is_the_user);
        let new = vec![(what(of.as_ref(), line.command, line.error), line.at)];
        let log = service.failures.log.get();
        let kept = service.failures.keep(service, new, log, Vec::new());
        kept.map_err(not_kept)?;
    }
    Ok(Reply::Nothing)
}

fn what(of: Option<&Party>, command: String, error: String) -> What {
    What {
        of: of.map(|of| of.id.clone()),
        name: of.map(|of| of.name.clone()),
        command,
        error,
    }
}

/// An error here has no other place.
fn add_to_the_log(service: &Service, lines: &str) {
    let file = service.folders.log_file();
    if let Err(error) = failure_files::append(&file, lines) {
        tracing::error!("a failure is not in the log: {error}");
    }
}

/// Take the lines that wait, again and again.
pub async fn watch(service: Rc<Service>) {
    loop {
        sleep(LOOK).await;
        take_the_lines(&service);
    }
}

/// Take each line that a command wrote itself, because no service took it.
pub fn take_the_lines(service: &Service) {
    let own = &service.failures;
    // The items would go away with the service, and their lines are gone then.
    if !own.is_kept {
        return;
    }
    let now = problems_of_a_look(service);
    for problem in now.difference(&own.problems.borrow()) {
        tracing::warn!("{problem}");
    }
    own.problems.replace(now);
}

fn problems_of_a_look(service: &Service) -> BTreeSet<String> {
    let mut problems = BTreeSet::new();
    if let Err(error) = take_from_the_log(service) {
        problems.insert(format!("the failures in the log wait: {error}"));
    }
    let sessions = match service.sessions.all() {
        Ok(sessions) => sessions,
        Err(error) => {
            problems.insert(error.to_string());
            return problems;
        }
    };
    // The files that an earlier service moved come first.
    let moved = service.sessions.names_in(MOVED).unwrap_or_else(|error| {
        problems.insert(error.to_string());
        Vec::new()
    });
    let take = |name: &str| take_a_file(service, &sessions, name).err();
    problems.extend(moved.iter().filter_map(|name| take(name)));
    for session in &sessions {
        let name = format!("{}.{}", session.id.0, session.name);
        match move_out(service, session, &name) {
            Ok(true) => problems.extend(take(&name)),
            Ok(false) => {}
            Err(error) => {
                problems.insert(format!("the failures of `{}` stay: {error}", session.name));
            }
        }
    }
    problems
}

fn move_out(service: &Service, session: &Session, name: &str) -> io::Result<bool> {
    let folder = service.folders.state.join(MOVED);
    let to = folder.join(name);
    // Its lines are not taken yet, and no other file takes its place.
    if to.symlink_metadata().is_ok() {
        return Ok(false);
    }
    files::create_folder(&folder)?;
    let scratch = service.folders.state.join("scratch");
    failure_files::move_out(&scratch, session.name.as_str(), &to)
}

/// Take the lines of a file that a service moved, and remove it.
fn take_a_file(service: &Service, sessions: &[Session], name: &str) -> Result<(), String> {
    let place = Path::new(MOVED).join(name);
    let file = service.folders.state.join(&place);
    let taken = match failure_files::read_moved(&file) {
        Ok(Some(start)) => take_the_start(service, sessions, name, &place, &start),
        Ok(None) => {
            tracing::warn!("`{}` is no plain file", place.display());
            failure_files::remove_moved(&file).map_err(|error| error.to_string())
        }
        Err(error) => Err(error.to_string()),
    };
    taken.map_err(|why| format!("the failures in `{}` wait: {why}", place.display()))
}

fn take_the_start(
    service: &Service,
    sessions: &[Session],
    name: &str,
    place: &Path,
    start: &[u8],
) -> Result<(), String> {
    let (id, old_name) = name.split_once('.').unwrap_or((name, name));
    let session = sessions.iter().find(|session| session.id.0 == id);
    // The name of a session can change, and its item goes with it.
    let of = Party {
        id: PartyId::Session(SessionId(id.to_owned())),
        name: session.map_or(old_name, |one| one.name.as_str()).to_owned(),
        rank: None,
    };
    let limit = usize::try_from(failure_files::LARGEST).unwrap_or(usize::MAX);
    let (lines, is_cut) = failure::lines_up_to(start, limit);
    let mut new: Vec<Line> = lines.iter().map(|line| of_a_session(line, &of)).collect();
    if is_cut {
        new.push(Line {
            at: clock::now(),
            taken: Taken::ByTheService,
            caller: of.name.clone(),
            command: String::new(),
            error: format!(
                "`{}` of `{}` is larger than 64 KiB, so later failures are missing",
                failure_files::NAME,
                of.name
            ),
        });
    }
    let lines: String = new.iter().map(Line::written).collect();
    add_to_the_log(service, &lines);
    let new = new
        .into_iter()
        .map(|line| (what(Some(&of), line.command, line.error), line.at));
    let (log, removal) = (service.failures.log.get(), Change::Remove(place.to_owned()));
    let kept = (service.failures).keep(service, new.collect(), log, vec![removal]);
    kept.map_err(|error| error.to_string())
}

/// A line that a session wrote, whatever it says.
fn of_a_session(line: &str, of: &Party) -> Line {
    let read = Line::parse(line);
    let (at, command, error) = read.map_or_else(
        || (String::new(), EVENT.to_owned(), line.to_owned()),
        |read| (read.at, read.command, read.error),
    );
    Line {
        at: time_of(&at),
        taken: Taken::ByTheService,
        caller: of.name.clone(),
        command: in_one_line(&command),
        error: in_one_line(&error),
    }
}

/// The time that a line tells, or now where it tells none of the past.
fn time_of(at: &str) -> String {
    let now = clock::now();
    if clock::is_a_time(at) && *at <= *now {
        at.to_owned()
    } else {
        now
    }
}

/// Take the failures of events that a command wrote into the log.
fn take_from_the_log(service: &Service) -> Result<(), String> {
    let file: PathBuf = service.folders.log_file();
    let counts = |line: &str| Line::parse(line).is_some_and(|line| needs_an_item(&line));
    let own = &service.failures;
    let (lines, log) =
        failure_files::read_log(&file, own.log.get(), counts).map_err(|error| error.to_string())?;
    if lines.is_empty() {
        // A second look at these lines finds nothing too, so the state can stay.
        own.log.set(log);
        return Ok(());
    }
    let people = People::look(service).map_err(|error| error.to_string())?;
    let new = lines.iter().filter_map(|line| Line::parse(line));
    let new = new.map(|line| {
        // An agent that the user started by hand has no session.
        let of = people.find(&line.caller);
        let of = of.filter(|of| matches!(of.id, PartyId::Session(_)));
        let what = what(
            of.as_ref(),
            in_one_line(&line.command),
            in_one_line(&line.error),
        );
        (what, time_of(&line.at))
    });
    let kept = own.keep(service, new.collect(), log, Vec::new());
    kept.map_err(|error| error.to_string())
}
