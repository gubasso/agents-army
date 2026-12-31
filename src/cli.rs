//! The command line.

pub mod adapter;
pub mod agent;
pub mod config;
pub mod doctor;
pub mod domains;
pub mod messages;
pub mod pending;
pub mod rules;
pub mod service;
pub mod soldiers;
pub mod tasks;
pub mod tracks;

use clap::{Parser, Subcommand};

/// Lead many coding agents on one computer.
///
/// With no command, it shows the general, or opens one.
#[derive(Debug, Parser)]
#[command(
    name = "agents-army",
    version,
    propagate_version = false,
    after_help = "\
Exit codes:
  0   the general is in front, or it opened. For a soldier, the help was shown
  1   the command refused or failed
  2   wrong use
  78  the configuration or a profile holds a mistake"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Open a soldier, or show the one that can take the order.
    Open(soldiers::OpenArgs),
    /// Become the agent of a soldier, where its opening still counts. A new tab of a
    /// soldier runs it.
    #[command(hide = true)]
    Start(soldiers::StartArgs),
    /// Bring the tab of a soldier to the front. For a soldier, only print its place.
    Focus(soldiers::FocusArgs),
    /// Show the soldiers.
    List(soldiers::ListArgs),
    /// Show the soldier that runs this command.
    Whoami(soldiers::WhoamiArgs),
    /// Show each item that waits for the user.
    Pending(pending::PendingArgs),
    /// Send a message to a soldier, or show the messages.
    Message(messages::MessageArgs),
    /// Ask the user a question, or for an authorization.
    Ask(messages::AskArgs),
    /// Answer a question. Only the user can use it.
    Answer(messages::AnswerArgs),
    /// Give a question to an aide.
    Assign(messages::AssignArgs),
    /// Change the domains of a task file: the parts of the project and what belongs to
    /// each one.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0  the command did its work
  1  the command refused or failed, or the task file holds a problem
  2  wrong use"
    )]
    Domain(domains::DomainCommand),
    /// Change the tracks of a task file: the units of work with their worktrees.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0  the command did its work
  1  the command refused or failed, or the task file holds a problem
  2  wrong use"
    )]
    Track(tracks::TrackCommand),
    /// Show and change the tasks of a captain or a lieutenant.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0  the command did its work
  1  the command refused or failed, or the task file holds a problem
  2  wrong use"
    )]
    Task(tasks::TaskCommand),
    /// Show the coding agents that a soldier can use.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0  the command did its work
  1  the command failed
  2  wrong use"
    )]
    Agent(agent::AgentCommand),
    /// Take an event of an agent. The settings of the agent call it.
    Event(agent::EventArgs),
    /// Run one action of a shipped terminal or desktop profile.
    #[command(subcommand, hide = true)]
    Adapter(adapter::AdapterCommand),
    /// Show the configuration.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0   the command did its work
  1   the command failed
  2   wrong use
  78  the configuration holds a mistake"
    )]
    Config(config::ConfigCommand),
    /// Show the rules that tell a soldier how to work.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0  the command did its work
  1  the command failed
  2  wrong use"
    )]
    Rules(rules::RulesCommand),
    /// Check whether the program can work on this host.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0   the check found no problem
  1   a check failed or did not run
  2   wrong use
  78  the configuration or a profile holds a mistake"
    )]
    Doctor(doctor::DoctorCommand),
    /// Control the background service.
    #[command(
        subcommand,
        after_help = "\
Exit codes:
  0  the command did its work
  1  the command failed
  2  wrong use"
    )]
    Service(service::ServiceCommand),
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    use super::*;

    // VERIFIES program:exit-code-says-what-happened
    #[test]
    fn the_help_of_each_command_lists_its_exit_codes() {
        let mut commands = vec![Cli::command()];
        while let Some(command) = commands.pop() {
            let help = command.get_after_help().map(ToString::to_string);
            let has_them = help.is_some_and(|help| help.starts_with("Exit codes:\n  0 "));
            assert!(has_them, "{}", command.get_name());
            let shown = command.get_subcommands().filter(|one| !one.is_hide_set());
            commands.extend(shown.cloned());
        }
    }
}
