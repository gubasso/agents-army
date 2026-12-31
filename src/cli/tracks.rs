//! The command line of `track`.

use clap::Subcommand;
use clap::builder::NonEmptyStringValueParser;

use super::tasks::{ChangedOwnerArgs, id, id_or_nothing, one_line};

#[derive(Debug, Subcommand)]
pub enum TrackCommand {
    /// Add a track for the tasks of one unit of work.
    #[command(after_help = "\
Exit codes:
  0  the track is in the file
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Add {
        /// The new id, in lowercase words with dashes.
        #[arg(value_parser = id)]
        id: String,
        /// What the track is, in one line. Other soldiers can see it while the command
        /// runs.
        #[arg(long, value_name = "TEXT", value_parser = one_line, allow_hyphen_values = true)]
        summary: String,
        /// The branch of the track.
        #[arg(long, value_name = "NAME", value_parser = NonEmptyStringValueParser::new())]
        branch: Option<String>,
        /// The worktree of the track.
        #[arg(long, value_name = "FOLDER", value_parser = NonEmptyStringValueParser::new())]
        dir: String,
        /// The domain of the track.
        #[arg(long, value_name = "ID", value_parser = id)]
        domain: Option<String>,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
    /// Change what you name of a track, and nothing else.
    #[command(after_help = "\
Exit codes:
  0  the track has the new values
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Edit {
        /// The id of the track.
        #[arg(value_parser = id)]
        id: String,
        /// What the track is, in one line. Other soldiers can see it while the command
        /// runs.
        #[arg(long, value_name = "TEXT", value_parser = one_line, allow_hyphen_values = true)]
        summary: Option<String>,
        /// The branch of the track. An empty value takes it away.
        #[arg(long, value_name = "NAME")]
        branch: Option<String>,
        /// The worktree of the track.
        #[arg(long, value_name = "FOLDER", value_parser = NonEmptyStringValueParser::new())]
        dir: Option<String>,
        /// The domain of the track. An empty value takes it away.
        #[arg(long, value_name = "ID", value_parser = id_or_nothing)]
        domain: Option<String>,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
    /// Remove a track with no open task. Its closed tasks keep the name.
    #[command(after_help = "\
Exit codes:
  0  the track is gone
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Remove {
        /// The id of the track.
        #[arg(value_parser = id)]
        id: String,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
}
