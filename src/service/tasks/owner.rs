//! Whose task file a caller reads or changes.

use super::change::NotDrawn;
use super::{Files, has_a_file};
use crate::domain::party::{Party, PartyId};
use crate::domain::rank::Rank;
use crate::domain::session::{Session, is_below};
use crate::domain::task::{Status, Task};
use crate::domain::text::visible;
use crate::protocol::{Exit, Failure};
use crate::service::Service;
use crate::service::people::People;
use crate::service::sessions::{failed, unknown};

/// What a caller wants to do with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    /// Only the owner and the user can do it.
    Change,
}

/// The owner of the file that a caller wants, where the caller has this access to it.
pub fn find<'a>(
    service: &Service,
    people: &'a People,
    caller: &Party,
    (owner, access): (Option<&str>, Access),
    what: &str,
) -> Result<&'a Session, Failure> {
    owner.map_or_else(
        || own(service, people, caller, what),
        |name| named(people, caller, (name, access), what),
    )
}

const NOT_ASKED: &str = "No question was asked.";

/// The owner of the task that a question of this asker can name: its own file for an
/// owner, and for a worker the file with the task that it works on.
pub fn of_a_named_task<'a>(
    service: &Service,
    people: &'a People,
    asker: &Party,
    task: &str,
) -> Result<&'a Session, NotDrawn> {
    let refused = |why: String| Failure::new(Exit::Failed, "questions/task", NOT_ASKED, why);
    let session = people.session(&asker.id);
    if let Some(session) = session.filter(|one| one.rank.is_coordinator()) {
        return Ok(session);
    }
    let Some(worker) = session.filter(|one| one.rank == Rank::Worker) else {
        let who = with_an_article(asker.rank);
        let why = format!("{who} has no task, so its question names none");
        return Err(refused(why).next("Ask without `--task`.").into());
    };
    let mut own = Vec::new();
    let mut problems = Vec::new();
    let above = people
        .sessions
        .iter()
        .filter(|one| one.rank.is_coordinator() && is_below(&people.sessions, worker, &one.id));
    for owner in above {
        let saved = match Files::of(service, &owner.id).look().file {
            Ok(right) => right.saved,
            Err(faulty) => {
                problems.extend(faulty.problems);
                match faulty.saved {
                    Some(saved) => *saved,
                    None => continue,
                }
            }
        };
        let is_its = |one: &&Task| {
            matches!(one.status, Status::Doing | Status::Review)
                && one.session.as_deref() == Some(worker.name.as_str())
        };
        for one in saved.file.tasks.iter().filter(is_its) {
            if one.id == task {
                return Ok(owner);
            }
            own.push(format!("`{}`", one.id));
        }
    }
    if own.is_empty() && !problems.is_empty() {
        return Err(NotDrawn::Problems(problems));
    }
    let why = format!(
        "`{}` is not the task of `{}`, and a worker names only its own task",
        visible(task),
        asker.name
    );
    Err(refused(why)
        .next(if own.is_empty() {
            "Ask without `--task`.".to_owned()
        } else {
            format!("Name {}, or ask without `--task`.", own.join(" or "))
        })
        .into())
}

/// The caller itself, where its rank owns a file.
fn own<'a>(
    service: &Service,
    people: &'a People,
    caller: &Party,
    what: &str,
) -> Result<&'a Session, Failure> {
    let session = people.session(&caller.id);
    if let Some(session) = session.filter(|one| one.rank.is_coordinator()) {
        return Ok(session);
    }
    let reads_others = matches!(caller.rank, Some(Rank::General | Rank::Colonel));
    if caller.id != PartyId::User && !reads_others {
        return Err(no_file_of_its_own(caller.rank, what));
    }
    let mut owners = Vec::new();
    for one in &people.sessions {
        let has_one = has_a_file(service, &one.id).map_err(|error| failed(what, &error))?;
        if has_one && can_read(people, caller, one) {
            owners.push(format!("`{}`", one.name));
        }
    }
    let failure = |why: String| Failure::new(Exit::WrongUse, "tasks/no-owner", what, why);
    let who = caller.rank.map_or("the user", Rank::name);
    if owners.is_empty() {
        let why = format!("{who} owns no task file, and no task file exists that {who} can read");
        return Err(failure(why).next("Run the command again after a captain added a task."));
    }
    let why = format!(
        "{who} owns no task file, and can read the one of {}",
        owners.join(", ")
    );
    Err(failure(why).next("Name one of them with `--owner <session>`."))
}

/// A session that the caller names.
fn named<'a>(
    people: &'a People,
    caller: &Party,
    (name, access): (&str, Access),
    what: &str,
) -> Result<&'a Session, Failure> {
    let found = people.find(name);
    let found = found.ok_or_else(|| unknown(name, &people.names(), what))?;
    let session = people.session(&found.id);
    let owner = session.filter(|one| one.rank.is_coordinator());
    let Some(owner) = owner else {
        let who = with_an_article(found.rank);
        let why = format!("`{name}` is {who}, which owns no task file");
        return Err(Failure::new(Exit::Failed, "tasks/no-file", what, why)
            .next("Name a captain or a lieutenant."));
    };
    let (is_open, who) = match access {
        Access::Read => (
            can_read(people, caller, owner),
            format!("the user, `{name}`, and each session above it can read it"),
        ),
        Access::Change => (
            caller.id == PartyId::User || caller.id == PartyId::Session(owner.id.clone()),
            format!("the user and `{name}` can change it"),
        ),
    };
    if is_open {
        return Ok(owner);
    }
    let why = format!("the task file belongs to `{name}`, and only {who}");
    Err(Failure::new(Exit::Failed, "tasks/other-owner", what, why)
        .next(format!("Ask `{name}` with `agents-army message`.")))
}

/// Whether the file of this session is open for the caller.
fn can_read(people: &People, caller: &Party, owner: &Session) -> bool {
    match &caller.id {
        PartyId::User => true,
        PartyId::Session(id) => owner.id == *id || is_below(&people.sessions, owner, id),
        PartyId::Program | PartyId::ByHand(_) | PartyId::Nobody => false,
    }
}

fn no_file_of_its_own(rank: Option<Rank>, what: &str) -> Failure {
    let who = with_an_article(rank);
    let why = format!("{who} owns no task file");
    let failure = Failure::new(Exit::Failed, "tasks/no-file", what, why);
    failure.next(if rank == Some(Rank::Worker) {
        "Run `agents-army whoami`, which shows your order."
    } else {
        "Ask a captain or a lieutenant for its tasks."
    })
}

fn with_an_article(rank: Option<Rank>) -> String {
    let Some(rank) = rank else {
        return "an agent with no rank".to_owned();
    };
    let article = if rank == Rank::Aide { "an" } else { "a" };
    format!("{article} {}", rank.name())
}
