//! Whose task file a caller reads.

use super::has_a_file;
use crate::domain::party::{Party, PartyId};
use crate::domain::rank::Rank;
use crate::domain::session::{Session, is_below};
use crate::protocol::{Exit, Failure};
use crate::service::messages::caller_of;
use crate::service::people::People;
use crate::service::sessions::{failed, unknown};
use crate::service::{Caller, Service};

/// The owner of the file that a caller wants, where the caller can read it.
pub fn find<'a>(
    service: &Service,
    people: &'a People,
    (caller, pid): (&Caller, Option<u32>),
    owner: Option<&str>,
    what: &str,
) -> Result<&'a Session, Failure> {
    let caller = caller_of(service, people, caller, pid, what)?;
    owner.map_or_else(
        || own(service, people, &caller, what),
        |name| named(people, &caller, name, what),
    )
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
    name: &str,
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
    if can_read(people, caller, owner) {
        return Ok(owner);
    }
    let why = format!(
        "the task file belongs to `{name}`, and only the user, `{name}`, and each session above it \
         can read it"
    );
    Err(Failure::new(Exit::Failed, "tasks/other-owner", what, why)
        .next(format!("Ask `{name}` with `agents-army message`.")))
}

/// Whether the file of this session is open for the caller.
fn can_read(people: &People, caller: &Party, owner: &Session) -> bool {
    match &caller.id {
        PartyId::User => true,
        PartyId::Session(id) => owner.id == *id || is_below(&people.sessions, owner, id),
        PartyId::Program | PartyId::ByHand(_) => false,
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
