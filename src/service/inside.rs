//! Who runs a command. It asks no service, so it can answer also
//! where none runs.

use std::path::Path;

use super::{by_hand, seen};
use crate::adapters::folders::Folders;
use crate::adapters::processes::{self, Line, Process};
use crate::domain::process::{Known, ProcessId, agents_with};
use crate::protocol::{Exit, Failure};

/// What a process above a command tells about its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    /// The service itself runs the command.
    Service,
    /// An agent of a session, or one that the user started by hand.
    Agent,
}

/// Who runs a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runner {
    User,
    /// A session, or another agent.
    Session,
    /// A look at a process above the command failed for this cause.
    Nobody(String),
}

/// Who runs this process: the nearest sign above it says so. With none, `names_a_socket`
/// counts, which tells whether its own environment names the socket of a session. It
/// opens no other environment.
pub fn who_runs_this(names_a_socket: bool) -> Runner {
    let agents = Agents::load();
    let above = processes::above(std::process::id());
    let sign_of = |process: &Process| {
        // A session can start the service, whose own actions stay the ones of the user.
        if processes::is_the_service(process) {
            return Some(Sign::Service);
        }
        agents.has(process).then_some(Sign::Agent)
    };
    runner(above, sign_of, names_a_socket)
}

fn runner(above: Line, sign_of: impl Fn(&Process) -> Option<Sign>, names_a_socket: bool) -> Runner {
    match (above.all.iter().find_map(sign_of), above.cut) {
        (Some(Sign::Agent), _) => Runner::Session,
        (None, _) if names_a_socket => Runner::Session,
        (None, Some(cause)) => Runner::Nobody(cause),
        (Some(Sign::Service), _) | (None, None) => Runner::User,
    }
}

/// The agent of the session with this socket that runs this process, where it can see one.
/// It opens only the environment of a process that is an agent by its command, or by the
/// records.
pub fn own_agent(socket: &Path) -> Option<ProcessId> {
    let agents = Agents::load();
    let above = processes::above(std::process::id());
    let is_own = |process: &&Process| {
        agents.has(process) && by_hand::leads_to(process, socket).unwrap_or(false)
    };
    // An agent can run another one inside the session.
    above.all.iter().rfind(is_own).map(Process::id)
}

/// The code of a command that nobody runs.
pub const UNCLEAR_CALLER: &str = "service/unclear-caller";

/// The failure of a command that nobody runs. The command line puts the command itself into
/// the next step.
pub fn run_by_nobody(cause: &str, what: &str) -> Failure {
    let why = format!("agents-army could not look at a process above the command: {cause}");
    Failure::new(Exit::Failed, UNCLEAR_CALLER, what, why)
        .next("Run the same command again. If that fails too, run `agents-army doctor service`.")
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

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES chain:caller-is-session-or-user
    #[test]
    fn a_failed_look_with_no_sign_below_it_gives_nobody() {
        let find = |signs: &[Option<Sign>], cut: Option<&str>, names_a_socket| {
            let line = (0..).zip(signs).map(|(started, _)| Process {
                pid: 7,
                parent: 1,
                started,
                command: Vec::new(),
            });
            let above = Line {
                all: line.collect(),
                cut: cut.map(str::to_owned),
            };
            let sign_of = |one: &Process| signs[usize::try_from(one.started).unwrap()];
            runner(above, sign_of, names_a_socket)
        };
        let cut = Some("Too many open files");
        let nobody = Runner::Nobody("Too many open files".to_owned());
        assert_eq!(find(&[None, None], cut, false), nobody);
        assert_eq!(find(&[], cut, false), nobody);
        // The socket of a session tells enough.
        assert_eq!(find(&[None], cut, true), Runner::Session);
        // So does a nearer sign.
        for cut in [cut, None] {
            for (sign, who) in [
                (Sign::Service, Runner::User),
                (Sign::Agent, Runner::Session),
            ] {
                assert_eq!(find(&[None, Some(sign)], cut, true), who);
            }
        }
        assert_eq!(find(&[None], None, false), Runner::User);
        assert_eq!(find(&[None], None, true), Runner::Session);
    }
}
