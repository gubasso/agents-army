//! The command line of `doctor`.

use clap::Subcommand;

use super::config::ContextArgs;

#[derive(Debug, Subcommand)]
pub enum DoctorCommand {
    /// Check each key and each value of the configuration.
    Config {
        #[command(flatten)]
        context: ContextArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}
