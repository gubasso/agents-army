//! The failures that nobody reads on a screen: each one is a line in the log, and the
//! ones that no agent reads are items too.
//!
//! A line of a session leaves its folder in three steps: the move of the file, the
//! items, and the removal of the file. The last two are one change of the state, so a
//! crash at any point makes no second item and loses none. With a damaged list of
//! failures, each line waits where it is, and only the state of its session counts.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::time::sleep;

use super::people::People;
use super::records::write;
use super::sessions::{Sessions, failed};
use super::waits::{self, Holder, Numbered};
use super::{Caller, Service};
use crate::adapters::state::{Change, StateError};
use crate::adapters::{clock, failure_files, files};
use crate::domain::failure::{
    self, EVENT, Failed, Group, Line, New, OneFailure, Taken, in_one_line, is_an_event,
    is_of_the_settings, needs_an_item,
};
use crate::domain::item::Item;
use crate::domain::party::PartyId;
use crate::domain::session::{Session, SessionId};
use crate::protocol::{Answer, Reply};

/// The file of the state with each failure that waits.
pub const FILE: &str = "failures.json";

/// The folder of the state with the files that left the folders of their sessions.
const MOVED: &str = "failures";

/// How often a running service looks for lines that it did not get as a request.
const LOOK: Duration = Duration::from_secs(10);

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
    /// When the last event of each session arrived, since the start of this service.
    heard: RefCell<BTreeMap<SessionId, String>>,
    /// Whether the file keeps them. A damaged one stays as it is, and then no line
    /// leaves its place.
    is_kept: bool,
    /// What went wrong at the last look at the lines, so that the log tells it once.
    problems: RefCell<BTreeSet<String>>,
}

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
            heard: RefCell::default(),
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
        failure::add(&mut waiting, new);
        let kept = Kept { waiting, log };
        if self.is_kept {
            changes.push(write(FILE.into(), &kept)?);
        }
        service.sessions.commit(&changes)?;
        self.waiting.replace(kept.waiting);
        self.log.set(log);
        waits::number_each(service);
        Ok(())
    }

    /// An event of this session arrived.
    pub fn heard(&self, id: &SessionId) {
        self.heard.borrow_mut().insert(id.clone(), clock::now());
    }

    /// The first item with no number as it is with this one. It counts after
    /// [`Self::take_the_number`].
    pub fn numbered(&self, number: u64) -> Result<Option<Numbered>, StateError> {
        let with_it = self.with(|one| one.number.is_none(), |one| one.number = Some(number))?;
        Ok(with_it.map(|(item, changes)| Numbered {
            item,
            holder: Holder::Failures,
            changes,
        }))
    }

    /// The first item whose file has an earlier title, and what else changes with a new
    /// file. It counts after [`Self::take_the_title`].
    pub fn retitled(&self) -> Result<Option<(Item, Vec<Change>)>, StateError> {
        self.with(|one| one.has_a_new_title, |one| one.has_a_new_title = false)
    }

    /// The first item that `counts` accepts as it is after a change, with the change of the
    /// file that holds it.
    fn with(
        &self,
        counts: impl Fn(&Failed) -> bool,
        change: impl FnOnce(&mut Failed),
    ) -> Result<Option<(Item, Vec<Change>)>, StateError> {
        let mut waiting = self.all();
        let Some(one) = waiting.iter_mut().find(|one| counts(one)) else {
            return Ok(None);
        };
        change(one);
        let item = Item::failure(None, one);
        let log = self.log.get();
        let mut changes = Vec::new();
        if self.is_kept {
            changes.push(write(FILE.into(), &Kept { waiting, log })?);
        }
        Ok(item.map(|item| (item, changes)))
    }

    /// The file of the first item with a new title has it now.
    pub fn take_the_title(&self) {
        let mut waiting = self.waiting.borrow_mut();
        if let Some(one) = waiting.iter_mut().find(|one| one.has_a_new_title) {
            one.has_a_new_title = false;
        }
    }

    /// Give this number to an item where the state has it.
    pub fn take_the_number(&self, number: u64) {
        let mut waiting = self.waiting.borrow_mut();
        if let Some(one) = waiting.iter_mut().find(|one| one.number.is_none()) {
            one.number = Some(number);
        }
    }

    /// The number of each item.
    pub fn numbers(&self) -> Vec<u64> {
        let waiting = self.waiting.borrow();
        waiting.iter().filter_map(|one| one.number).collect()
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
    let of = session.or_else(|| people.caller(service, caller, pid).ok());
    let (command, error) = (in_one_line(command), in_one_line(error));
    let group = group_of(of.as_ref().map(|of| &of.id), &command, &error);
    let line = Line {
        at: clock::now(),
        taken: if group.is_some() && !service.failures.is_kept {
            Taken::NotKept
        } else {
            Taken::ByTheService
        },
        caller: of.as_ref().map_or("unknown", |of| &of.name).to_owned(),
        command,
        error,
    };
    add_to_the_log(service, &line.written());
    if let Some(group) = group {
        let new = vec![new_of(group, line)];
        let log = service.failures.log.get();
        let kept = service.failures.keep(service, new, log, Vec::new());
        kept.map_err(not_kept)?;
    }
    Ok(Reply::Nothing)
}

/// The item of a failure. It is `None` where the caller reads the error itself. `id` is
/// `None` for a call of nobody, and for an agent that the service does not know.
fn group_of(id: Option<&PartyId>, command: &str, error: &str) -> Option<Group> {
    match id {
        id if is_of_the_settings(command) => Some(of_an_agent(id)),
        Some(PartyId::User) => Some(the_same(command, error)),
        // The agent that runs a command reads its error.
        _ => None,
    }
}

/// The item of a command that the settings of an agent run.
fn of_an_agent(id: Option<&PartyId>) -> Group {
    match id {
        Some(PartyId::Session(id)) => Group::OfASession(id.clone()),
        _ => Group::OfNoSession,
    }
}

fn the_same(command: &str, error: &str) -> Group {
    Group::Same {
        command: command.to_owned(),
        error: error.to_owned(),
    }
}

fn new_of(group: Group, line: Line) -> New {
    New {
        group,
        failure: OneFailure {
            at: line.at,
            caller: line.caller,
            command: line.command,
            error: line.error,
        },
        is_a_gap: false,
    }
}

/// The line of a failure that the service takes from a file.
fn written_of(failure: &OneFailure) -> String {
    let line = Line {
        at: failure.at.clone(),
        taken: Taken::ByTheService,
        caller: failure.caller.clone(),
        command: failure.command.clone(),
        error: failure.error.clone(),
    };
    line.written()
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
    let now = if own.is_kept {
        problems_of_a_look(service)
    } else {
        // The items would go away with the service, and their lines are gone then.
        problems_in_place(service)
    };
    for problem in now.difference(&own.problems.borrow()) {
        tracing::warn!("{problem}");
    }
    own.problems.replace(now);
}

/// The lines of one look, from the log and from each file. They count together, because the
/// earliest one of them all is the first failure of its item.
struct Found {
    new: Vec<New>,
    /// How far this look read the log.
    log: u64,
    /// The removal of each file.
    changes: Vec<Change>,
    /// The places of these lines, for an error.
    places: Vec<String>,
    /// Whether a file that an earlier service moved goes away, so that the present one of
    /// its session has a place.
    makes_room: bool,
    /// The last failed event of each session from the time with no service.
    missed: BTreeMap<SessionId, String>,
}

impl Found {
    /// A look that starts after this place in the log.
    const fn after(log: u64) -> Self {
        Self {
            new: Vec::new(),
            log,
            changes: Vec::new(),
            places: Vec::new(),
            makes_room: false,
            missed: BTreeMap::new(),
        }
    }

    /// Take a failure. `by_nobody` says whether no service took its command.
    fn take(&mut self, new: New, by_nobody: bool) {
        if by_nobody
            && let Group::OfASession(id) = &new.group
            && (new.is_a_gap || is_an_event(&new.failure.command))
        {
            let last = self.missed.entry(id.clone()).or_default();
            *last = new.failure.at.clone().max(std::mem::take(last));
        }
        self.new.push(new);
    }
}

/// Mark the state of each session whose last event did not arrive. A look can find a line
/// again, because it stays in its place or the list of failures is another one now. A line
/// that counted before counts no more.
fn mark_the_old(
    service: &Service,
    missed: &BTreeMap<SessionId, String>,
) -> Result<Vec<Change>, StateError> {
    let mut changes = Vec::new();
    let heard = service.failures.heard.borrow();
    let now = clock::now();
    for mut session in service.sessions.all()? {
        // Both times have whole seconds. In the same one, nobody knows the order. With no
        // event yet, each line comes from the time before this service.
        let last = heard.get(&session.id);
        let Some(at) = missed.get(&session.id) else {
            continue;
        };
        // A time after now comes from before a change of the clock, and it orders nothing.
        let counted = session.last_missed.as_ref();
        if counted.is_some_and(|counted| at <= counted && *counted <= now) {
            continue;
        }
        let before = session.clone();
        session.run.is_old |= last.is_none_or(|last| at >= last);
        session.last_missed = Some(at.clone());
        if session != before {
            changes.push(Sessions::change_of(&session)?);
        }
    }
    Ok(changes)
}

fn problems_of_a_look(service: &Service) -> BTreeSet<String> {
    let mut problems = BTreeSet::new();
    let mut found = Found::after(service.failures.log.get());
    if let Err(error) = read_the_log(service, &mut found) {
        problems.insert(format!("the failures in the log wait: {error}"));
    }
    problems.extend(read_the_files(service, &mut found));
    let Found {
        new,
        log,
        mut changes,
        places,
        makes_room,
        missed,
    } = found;
    match mark_the_old(service, &missed) {
        Ok(marks) => changes.extend(marks),
        Err(error) => {
            problems.insert(format!("the state of a session stays: {error}"));
        }
    }
    if places.is_empty() {
        // A second look at these lines finds nothing too, so the state can stay.
        service.failures.log.set(log);
    } else if let Err(error) = service.failures.keep(service, new, log, changes) {
        let places = places.join(", ");
        problems.insert(format!("the failures in {places} wait: {error}"));
        return problems;
    }
    if makes_room {
        return problems_of_a_look(service);
    }
    problems
}

/// Look at the lines where they are, for the state of each session. No line moves.
fn problems_in_place(service: &Service) -> BTreeSet<String> {
    let mut problems = BTreeSet::new();
    let mut found = Found::after(service.failures.log.get());
    if let Err(error) = read_the_log(service, &mut found) {
        problems.insert(format!("nobody can read the failures in the log: {error}"));
    }
    let marks = service.sessions.all().and_then(|sessions| {
        let moved = service.sessions.names_in(MOVED).unwrap_or_else(|error| {
            problems.insert(error.to_string());
            Vec::new()
        });
        let state = &service.folders.state;
        let moved = moved
            .into_iter()
            .map(|name| (state.join(MOVED), name.clone(), name));
        let own = sessions.iter().map(|session| {
            let folder = state.join("scratch").join(session.name.as_str());
            (folder, failure_files::NAME.to_owned(), name_of(session))
        });
        for (folder, file, name) in moved.chain(own) {
            match failure_files::read_in_place(&folder, &file) {
                Ok(Some((start, changed))) => {
                    for new in lines_of_a_file(&sessions, &name, &start, &past(changed)) {
                        found.take(new, true);
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    let file = folder.join(file);
                    let file = file.display();
                    problems.insert(format!("nobody can read the failures in `{file}`: {error}"));
                }
            }
        }
        let marks = mark_the_old(service, &found.missed)?;
        service.sessions.commit(&marks)
    });
    match marks {
        Ok(()) => service.failures.log.set(found.log),
        Err(error) => {
            problems.insert(format!("the state of a session stays: {error}"));
        }
    }
    problems
}

/// The name that the file of a session gets outside its folder.
fn name_of(session: &Session) -> String {
    format!("{}.{}", session.id.0, session.name)
}

/// Move the file of each session out of its folder, and read it.
fn read_the_files(service: &Service, found: &mut Found) -> BTreeSet<String> {
    let mut problems = BTreeSet::new();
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
    let mut read = |name: &str| read_a_file(service, &sessions, name, found).err();
    let waiting: Vec<String> = moved.iter().filter_map(|name| read(name)).collect();
    let makes_room = waiting.len() < moved.len();
    problems.extend(waiting);
    for session in &sessions {
        let name = name_of(session);
        match move_out(service, session, &name) {
            Ok(true) => problems.extend(read(&name)),
            Ok(false) => {}
            Err(error) => {
                problems.insert(format!("the failures of `{}` stay: {error}", session.name));
            }
        }
    }
    found.makes_room = makes_room;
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

/// Read the lines of a file that a service moved.
fn read_a_file(
    service: &Service,
    sessions: &[Session],
    name: &str,
    found: &mut Found,
) -> Result<(), String> {
    let place = Path::new(MOVED).join(name);
    let file = service.folders.state.join(&place);
    let taken = match failure_files::read_moved(&file) {
        Ok(Some((start, changed))) => {
            let new = lines_of_a_file(sessions, name, &start, &past(changed));
            let written: String = new.iter().map(|new| written_of(&new.failure)).collect();
            add_to_the_log(service, &written);
            for new in new {
                found.take(new, true);
            }
            found.places.push(format!("`{}`", place.display()));
            found.changes.push(Change::Remove(place.clone()));
            Ok(())
        }
        Ok(None) => {
            tracing::warn!("`{}` is no plain file", place.display());
            failure_files::remove_moved(&file)
        }
        Err(error) => Err(error),
    };
    taken.map_err(|error| format!("the failures in `{}` wait: {error}", place.display()))
}

/// The time of the last change of a file, or now for one that is not past. A line with no
/// time of its own takes it, so that the line is not newer at a second look.
fn past(changed: SystemTime) -> String {
    let now = clock::now();
    match clock::of(changed) {
        Some(time) if time < now => time,
        _ => now,
    }
}

/// The failures in the start of the file of a session. `other` is the time of a line that
/// tells none of the past.
fn lines_of_a_file(sessions: &[Session], name: &str, start: &[u8], other: &str) -> Vec<New> {
    let (id, old_name) = name.split_once('.').unwrap_or((name, name));
    let session = sessions.iter().find(|session| session.id.0 == id);
    // The name of a session can change, and its item goes with it.
    let caller = session.map_or(old_name, |one| one.name.as_str());
    let limit = usize::try_from(failure_files::LARGEST).unwrap_or(usize::MAX);
    let (lines, is_cut) = failure::lines_up_to(start, limit);
    let lines = lines.iter().map(|one| of_a_session(one, caller, other));
    let mut lines: Vec<Line> = lines.collect();
    let known = lines.len();
    if is_cut {
        lines.push(Line {
            at: other.to_owned(),
            taken: Taken::ByTheService,
            caller: caller.to_owned(),
            command: String::new(),
            error: format!(
                "`{}` of `{caller}` is larger than 64 KiB, so later failures are missing",
                failure_files::NAME,
            ),
        });
    }
    let group = Group::OfASession(SessionId(id.to_owned()));
    let new = lines.into_iter().enumerate().map(|(place, line)| New {
        is_a_gap: place == known,
        ..new_of(group.clone(), line)
    });
    new.collect()
}

/// A line that a session wrote, whatever it says.
fn of_a_session(line: &str, caller: &str, other: &str) -> Line {
    let read = Line::parse(line);
    let (at, command, error) = read.map_or_else(
        || (String::new(), EVENT.to_owned(), line.to_owned()),
        |read| (read.at, read.command, read.error),
    );
    Line {
        at: time_of(&at, other),
        taken: Taken::ByTheService,
        caller: caller.to_owned(),
        command: in_one_line(&command),
        error: in_one_line(&error),
    }
}

/// The time that a line tells, or the other one where it tells none of the past.
fn time_of(at: &str, other: &str) -> String {
    let is_past = clock::is_a_time(at) && *at <= *clock::now();
    if is_past { at } else { other }.to_owned()
}

/// Read the failures of events that a command wrote into the log.
fn read_the_log(service: &Service, found: &mut Found) -> Result<(), String> {
    let file: PathBuf = service.folders.log_file();
    let counts = |line: &str| Line::parse(line).is_some_and(|line| needs_an_item(&line));
    let (lines, log) =
        failure_files::read_log(&file, found.log, counts).map_err(|error| error.to_string())?;
    if lines.is_empty() {
        found.log = log;
        return Ok(());
    }
    let people = People::look(service).map_err(|error| error.to_string())?;
    let new = lines.iter().filter_map(|line| Line::parse(line));
    let new = new.map(|line| {
        let line = Line {
            at: time_of(&line.at, &clock::now()),
            command: in_one_line(&line.command),
            error: in_one_line(&line.error),
            ..line
        };
        let by_nobody = line.taken == Taken::ByNobody;
        let group = if is_of_the_settings(&line.command) {
            of_an_agent(people.find(&line.caller).map(|of| of.id).as_ref())
        } else {
            the_same(&line.command, &line.error)
        };
        (new_of(group, line), by_nobody)
    });
    let new: Vec<(New, bool)> = new.collect();
    for (new, by_nobody) in new {
        found.take(new, by_nobody);
    }
    found.log = log;
    found.places.push("the log".to_owned());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::failure::{Failed, add};

    // VERIFIES program:failure-without-a-screen-is-seen
    // VERIFIES chain:caller-is-session-or-user
    #[test]
    fn the_events_of_nobody_share_one_item() {
        let failed = |command: &str, error: &str| {
            let line = Line {
                at: "2026-01-01T00:00:00Z".to_owned(),
                taken: Taken::ByTheService,
                caller: "unknown".to_owned(),
                command: command.to_owned(),
                error: error.to_owned(),
            };
            group_of(None, command, error).map(|group| new_of(group, line))
        };
        let mut waiting: Vec<Failed> = Vec::new();
        for (command, error) in [
            ("agents-army event prompt", "Too many open files"),
            ("agents-army event turn_ended", "Permission denied"),
            ("agents-army list", "Too many open files"),
        ] {
            add(&mut waiting, failed(command, error).into_iter().collect());
        }
        let [item] = &waiting[..] else {
            panic!("not one item: {waiting:?}");
        };
        assert_eq!((&item.group, item.count), (&Group::OfNoSession, 2));
    }
}
