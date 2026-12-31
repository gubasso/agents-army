//! The command line of `domain`.

use clap::Subcommand;
use clap::builder::NonEmptyStringValueParser;

use super::tasks::{ChangedOwnerArgs, id};

#[derive(Debug, Subcommand)]
pub enum DomainCommand {
    /// Add a domain at the end of the list.
    #[command(after_help = "\
Exit codes:
  0  the domain is in the file
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Add {
        /// The new id, in lowercase words with dashes.
        #[arg(value_parser = id)]
        id: String,
        /// What belongs to the domain. Other soldiers can see it while the command
        /// runs.
        #[arg(
            long,
            value_name = "TEXT",
            value_parser = NonEmptyStringValueParser::new(),
            allow_hyphen_values = true
        )]
        summary: String,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
    /// Change the text of a domain.
    #[command(after_help = "\
Exit codes:
  0  the domain has the new text
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Edit {
        /// The id of the domain.
        #[arg(value_parser = id)]
        id: String,
        /// What belongs to the domain. Other soldiers can see it while the command
        /// runs.
        #[arg(
            long,
            value_name = "TEXT",
            value_parser = NonEmptyStringValueParser::new(),
            allow_hyphen_values = true
        )]
        summary: Option<String>,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
    /// Remove a domain that no track and no task names.
    #[command(after_help = "\
Exit codes:
  0  the domain is gone
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Remove {
        /// The id of the domain.
        #[arg(value_parser = id)]
        id: String,
        #[command(flatten)]
        owner: ChangedOwnerArgs,
    },
}
