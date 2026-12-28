//! The command line of `service`.

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum ServiceCommand {
    /// Run the service until a signal stops it.
    #[command(after_help = "\
Exit codes:
  0  a signal stopped the service
  1  the service did not start, or it failed
  2  wrong use")]
    Run,
}
