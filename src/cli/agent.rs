//! The command lines of `agent` and `event`.

use clap::builder::{PossibleValuesParser, TypedValueParser as _};
use clap::{Args, Subcommand};

use crate::domain::session::Event;

#[derive(Debug, Subcommand)]
pub enum AgentCommand {
    /// Show each agent that a session can use, and each profile that no agent has.
    #[command(after_help = "\
Exit codes:
  0  the list was shown
  1  the command failed
  2  wrong use")]
    List {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print the settings that an agent needs, with their file. It changes no file.
    #[command(after_help = "\
Exit codes:
  0  the settings were shown
  1  the command failed, or the agent needs no settings
  2  wrong use")]
    Settings {
        /// The id of an agent, or the name of an agent profile.
        agent: String,
    },
}

fn event() -> impl clap::builder::TypedValueParser<Value = Event> {
    PossibleValuesParser::new(Event::ALL.map(Event::name))
        .try_map(|text| Event::parse(&text).ok_or("no event"))
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  in each case, so that no agent stops")]
pub struct EventArgs {
    /// What the agent reports.
    #[arg(value_parser = event())]
    pub kind: Event,
}
