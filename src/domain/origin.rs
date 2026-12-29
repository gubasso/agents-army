//! Where an agent that runs comes from, by the variable that leads each process of
//! a session to its socket.

use std::path::{Path, PathBuf};

/// The variable of one process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    Missing,
    /// The computer does not show the variables of the process.
    Unreadable,
    Socket(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin<T> {
    /// A session in the records.
    Session(T),
    /// The user started it by hand, or its session left the records.
    NoSession,
    /// Another service has its session, or nobody can tell.
    Unknown,
}

/// The origin of an agent. `leads` start with the agent, and go on with each process
/// above it. The nearest socket counts, because a program can start the agent of a
/// session without the variable, and keep it itself. Where no process keeps it, nothing
/// here leads to the session. `folder` holds the socket of each session of this service.
pub fn origin_of<T>(
    leads: impl IntoIterator<Item = Lead>,
    session_with: impl Fn(&Path) -> Option<T>,
    folder: &Path,
) -> Origin<T> {
    let mut leads = leads.into_iter().peekable();
    // A process above it can belong to the system, and then says nothing.
    let is_hidden = leads.peek() == Some(&Lead::Unreadable);
    let nearest = leads.find_map(|lead| match lead {
        Lead::Socket(socket) => Some(socket),
        Lead::Missing | Lead::Unreadable => None,
    });
    let session = nearest.as_deref().and_then(session_with);
    let is_of_this_service = nearest.is_none_or(|socket| socket.starts_with(folder));
    match session {
        Some(session) => Origin::Session(session),
        None if is_hidden || !is_of_this_service => Origin::Unknown,
        None => Origin::NoSession,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(leads: &[Lead]) -> Origin<&'static str> {
        let known = |socket: &Path| (socket == Path::new("/run/own/one/sock")).then_some("one");
        origin_of(leads.iter().cloned(), known, Path::new("/run/own"))
    }

    fn socket(path: &str) -> Lead {
        Lead::Socket(path.into())
    }

    // VERIFIES chain:caller-is-session-or-user
    #[test]
    fn a_session_in_the_records_keeps_its_agent() {
        let one = || socket("/run/own/one/sock");
        for leads in [
            vec![one()],
            vec![Lead::Missing, one()],
            vec![Lead::Unreadable, one()],
            vec![Lead::Missing, Lead::Unreadable, one()],
            vec![one(), socket("/run/own/gone/sock")],
        ] {
            assert_eq!(origin(&leads), Origin::Session("one"), "{leads:?}");
        }
    }

    // VERIFIES chain:unknown-session-stands-under-user
    #[test]
    fn an_agent_with_no_session_is_one_of_the_user() {
        for leads in [
            vec![],
            vec![Lead::Missing],
            vec![Lead::Missing, Lead::Unreadable],
            vec![socket("/run/own/gone/sock")],
            vec![socket("/run/own/gone/sock"), socket("/run/own/one/sock")],
        ] {
            assert_eq!(origin(&leads), Origin::NoSession, "{leads:?}");
        }
    }

    // VERIFIES chain:unknown-session-stands-under-user
    #[test]
    fn nobody_guesses_the_origin_of_another_agent() {
        for leads in [
            vec![Lead::Unreadable],
            vec![Lead::Unreadable, socket("/run/own/gone/sock")],
            vec![socket("/run/other/one/sock")],
            vec![socket("/run/own-2/one/sock")],
            vec![Lead::Missing, socket("/run/other/one/sock")],
        ] {
            assert_eq!(origin(&leads), Origin::Unknown, "{leads:?}");
        }
    }
}
