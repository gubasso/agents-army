//! The command line of `config`.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Show each value in use with its level and its place.
    #[command(after_help = "\
Exit codes:
  0   the values were shown
  1   the command failed
  2   wrong use
  78  the configuration holds a mistake")]
    List {
        #[command(flatten)]
        context: ContextArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show the value of one key.
    #[command(after_help = "\
Exit codes:
  0   the value was shown
  1   the command failed
  2   wrong use, or an unknown key
  78  the configuration holds a mistake")]
    Get {
        /// The key, such as `run.jobs`.
        key: String,
        /// Show the value of each level that sets the key, with the one in use first.
        #[arg(long)]
        all_levels: bool,
        #[command(flatten)]
        context: ContextArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show each key with its type, its accepted values, its default, and its meaning.
    #[command(after_help = "\
Exit codes:
  0  the keys were shown
  1  the command failed
  2  wrong use, or an unknown key")]
    Options {
        /// A key, or the start of one.
        key: Option<String>,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}

/// The project whose values count. Without an option, it is the one of the
/// current folder.
#[derive(Debug, Args)]
pub struct ContextArgs {
    /// Use no value of a project.
    #[arg(long, conflicts_with = "project")]
    pub general: bool,
    /// Use the values of the project that holds this folder.
    #[arg(long, value_name = "FOLDER")]
    pub project: Option<PathBuf>,
}
