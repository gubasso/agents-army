//! The command line of `doctor`.

use clap::Subcommand;

use super::config::ContextArgs;

#[derive(Debug, Subcommand)]
pub enum DoctorCommand {
    /// Check each agent in use: its program, its version, its settings, and what
    /// it cannot do.
    #[command(after_help = "\
Exit codes:
  0   no check failed, and each one ran
  1   a check failed or did not run
  2   wrong use
  78  only a mistake in the configuration or a profile kept a check from its work")]
    Agents {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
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
    /// Check the background service: its unit, its sockets, its version, the files of
    /// its state, and the service of the desktop notification.
    #[command(after_help = "\
Exit codes:
  0  no check failed, and each one ran
  1  a check failed or did not run
  2  wrong use")]
    Service {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}
