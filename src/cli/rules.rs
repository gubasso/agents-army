//! The command line of `rules`.

use std::path::PathBuf;

use clap::Subcommand;

use super::sessions::rank;
use crate::domain::rank::Rank;

#[derive(Debug, Subcommand)]
pub enum RulesCommand {
    /// Show the rules of a rank, each one with its source.
    #[command(after_help = "\
Exit codes:
  0  the rules were shown
  1  the command failed
  2  wrong use")]
    Show {
        /// The rank that gets the rules.
        #[arg(value_parser = rank())]
        rank: Rank,
        /// Show the rules in the project that holds this folder. Without it, the
        /// project of the current folder counts.
        #[arg(long, value_name = "FOLDER")]
        project: Option<PathBuf>,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}
