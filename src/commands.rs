//! The commands. Each one reads what the caller gave, asks the service, and
//! shows the answer.

mod adapter;
mod agent;
mod client;
mod config;
mod doctor;
mod failure;
mod messages;
mod pending;
mod rules;
mod service;
mod soldiers;
mod tasks;
mod usage;
pub mod wait;

use std::ffi::OsString;
use std::io::{self, IsTerminal as _};
use std::path::PathBuf;

use clap::{CommandFactory as _, Parser};

use crate::adapters::folders;
use crate::cli::adapter::AdapterCommand;
use crate::cli::service::ServiceCommand;
use crate::cli::{Cli, Command};
use crate::domain::failure::command_of;
use crate::protocol::{Exit, Failure};
use crate::service::{Runner, UNCLEAR_CALLER, run_by_nobody};
use crate::ui;

/// Run one command line, and tell each failure.
pub fn run(args: Vec<OsString>) -> Exit {
    let as_json = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--json");
    // Another code can stop the agent that reports the event.
    let is_event = args.get(1).is_some_and(|word| word == "event");
    let words: Vec<String> = args
        .iter()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let result = match Cli::try_parse_from(args) {
        // The words of an agent that starts here are no part of a request.
        Ok(_) if words.len() > MOST_WORDS && !is_a_start(&words) => {
            Err(too_many_words(words.len()))
        }
        Ok(cli) => cli.command.map_or_else(alone, dispatch),
        Err(error) => usage::explain(&error),
    };
    let exit = result.unwrap_or_else(|mut failure| {
        if *failure.code == *UNCLEAR_CALLER {
            failure = failure.next(format!(
                "Run `{}` again. If that fails too, run `agents-army doctor service`.",
                command_of(&words)
            ));
        }
        ui::failure(&failure, as_json);
        // The agent does not show the error of an event.
        if is_event || !io::stderr().is_terminal() {
            failure::report(&words, &failure);
        }
        failure.exit
    });
    if is_event { Exit::Done } else { exit }
}

/// The most words of a command with its own name.
const MOST_WORDS: usize = 256;

fn is_a_start(words: &[String]) -> bool {
    words.first().is_some_and(|word| word == "start")
}

fn too_many_words(count: usize) -> Failure {
    let why =
        format!("the command has {count} arguments with its name, and the limit is {MOST_WORDS}");
    let what = "The request changed nothing.";
    Failure::new(Exit::WrongUse, "program/too-many-arguments", what, why)
        .next("Give fewer arguments.")
}

/// The name of the program with no command.
fn alone() -> Result<Exit, Failure> {
    if client::own_socket().is_none() {
        return soldiers::show_the_general();
    }
    help()
}

/// A soldier finds here what it can do.
fn help() -> Result<Exit, Failure> {
    ui::text(&Cli::command().render_help().to_string())?;
    Ok(Exit::Done)
}

/// What a command that only the user can call did not do. It is `None` for each other one.
/// This is the whole list of these commands that ask no service. The service refuses each
/// other one itself, because it knows its callers best.
const fn left_undone_by_a_soldier(command: &Command) -> Option<&'static str> {
    match command {
        // A new tab can stand in a terminal that a soldier started.
        Command::Adapter(AdapterCommand::Start { .. }) => None,
        Command::Adapter(_) => Some("The action did not run."),
        Command::Service(ServiceCommand::Run) => Some("The service did not start."),
        _ => None,
    }
}

/// Refuse a command that only the user can call to each other caller, before it touches
/// anything.
fn look_at_the_caller(command: &Command) -> Result<(), Failure> {
    let Some(what) = left_undone_by_a_soldier(command) else {
        return Ok(());
    };
    match client::runner() {
        Runner::User => Ok(()),
        Runner::Nobody(cause) => Err(run_by_nobody(&cause, what)),
        Runner::Soldier => {
            let why = "only the user can do this";
            Err(Failure::new(
                Exit::Failed,
                "service/only-the-user",
                what,
                why,
            ))
        }
    }
}

fn dispatch(command: Command) -> Result<Exit, Failure> {
    look_at_the_caller(&command)?;
    match command {
        Command::Open(args) => soldiers::open(args),
        Command::Start(args) => soldiers::start(args),
        Command::Focus(args) => soldiers::focus(args),
        Command::List(args) => soldiers::list(args),
        Command::Whoami(args) => soldiers::whoami(&args),
        Command::Pending(args) => pending::run(&args),
        Command::Message(args) => messages::message(args),
        Command::Ask(args) => messages::ask(args),
        Command::Answer(args) => messages::answer(args),
        Command::Assign(args) => messages::assign(args),
        Command::Domain(command) => tasks::domain(command),
        Command::Track(command) => tasks::track(command),
        Command::Task(command) => tasks::run(command),
        Command::Agent(command) => agent::run(command),
        Command::Event(args) => agent::event(&args),
        Command::Adapter(command) => Ok(adapter::run(command)),
        Command::Config(command) => config::run(command),
        Command::Rules(command) => rules::run(command),
        Command::Doctor(command) => doctor::run(command),
        Command::Service(command) => service::run(&command),
    }
}

/// The folder of the sockets, which the user and the service need.
fn runtime_folder(what: &str) -> Result<PathBuf, Failure> {
    folders::runtime().ok_or_else(|| {
        let why = "`XDG_RUNTIME_DIR` names no full path, and the sockets are there";
        Failure::new(Exit::Failed, "program/no-runtime-folder", what, why)
            .next("Log in again, or set `XDG_RUNTIME_DIR`, such as `/run/user/1000`.")
    })
}
