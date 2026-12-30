//! Whether a command runs inside a session. It asks no service, so it can answer also
//! where none runs.

use super::{by_hand, seen};
use crate::adapters::folders::Folders;
use crate::adapters::processes::{self, Process};
use crate::domain::process::{Known, ProcessId, agents_with};

/// What a process above a command tells about its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    /// The service itself runs the command.
    Service,
    /// An agent of a session, or one that the user started by hand.
    Agent,
}

/// Whether this process runs inside a session: the nearest sign above it says so. With
/// none, `names_a_socket` counts, which tells whether its own environment names the
/// socket of a session. It opens no other environment.
pub fn is_inside_a_session(names_a_socket: bool) -> bool {
    let agents = Agents::load();
    let above = processes::above(std::process::id());
    let nearest = above.iter().find_map(|process| {
        // A session can start the service, whose own actions stay the ones of the user.
        if processes::is_the_service(process) {
            return Some(Sign::Service);
        }
        agents.has(process).then_some(Sign::Agent)
    });
    nearest.map_or(names_a_socket, |sign| sign == Sign::Agent)
}

/// What tells that a process is an agent. A file that nobody can read tells nothing.
#[derive(Default)]
struct Agents {
    known: Vec<Known>,
    seen: Vec<ProcessId>,
    home: String,
}

impl Agents {
    fn load() -> Self {
        Folders::find().map_or_else(
            |_| Self::default(),
            |folders| Self {
                known: by_hand::readable_programs(&folders),
                seen: seen::kept_in(&folders),
                home: folders.home.display().to_string(),
            },
        )
    }

    fn has(&self, process: &Process) -> bool {
        self.seen.contains(&process.id())
            || !agents_with(&process.command, &self.known, &self.home).is_empty()
    }
}
