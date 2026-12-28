//! The command line of `pending`.

use clap::Args;

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the items were shown
  1  the command failed
  2  wrong use")]
pub struct PendingArgs {
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
}
