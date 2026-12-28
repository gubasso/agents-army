//! The command line of `doctor`.

use clap::Subcommand;

use super::config::ContextArgs;

#[derive(Debug, Subcommand)]
pub enum DoctorCommand {
    /// Check each key and each value of the configuration.
    #[command(after_help = "\
Exit codes:
  0   the check found no mistake
  1   the check failed
  2   wrong use
  78  the configuration or a profile holds a mistake")]
    Config {
        #[command(flatten)]
        context: ContextArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}
