//! The command line of `service`.

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum ServiceCommand {
    /// Run the service until a signal stops it.
    Run,
}
