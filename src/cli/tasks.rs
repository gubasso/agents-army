//! The command line of `task`.

use clap::builder::{NonEmptyStringValueParser, PossibleValuesParser, TypedValueParser};
use clap::{Args, Subcommand};

use crate::domain::task::{Status, is_slug};

fn status() -> impl TypedValueParser<Value = Status> {
    PossibleValuesParser::new(Status::ALL.map(Status::name))
        .try_map(|text| Status::parse(&text).ok_or("no status"))
}

fn id(text: &str) -> Result<String, &'static str> {
    if is_slug(text) {
        Ok(text.to_owned())
    } else {
        Err("an id has lowercase words with dashes")
    }
}

#[derive(Debug, Args)]
pub struct OwnerArgs {
    /// The session whose task file it is. By default, it is the caller. A session can
    /// read only its own file and the one of a session below it.
    #[arg(long, value_name = "SESSION", value_parser = NonEmptyStringValueParser::new())]
    pub owner: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// Show each domain with the number of its open tasks, and then the tasks by
    /// status.
    #[command(after_help = "\
Exit codes:
  0  the tasks were shown
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    List {
        /// Show only the tasks with this status. Give it once or more.
        #[arg(long = "status", value_name = "STATUS", value_parser = status())]
        statuses: Vec<Status>,
        /// Show only the tasks of this track.
        #[arg(long, value_name = "ID", value_parser = id)]
        track: Option<String>,
        /// Show only the tasks of this domain.
        #[arg(long, value_name = "ID", value_parser = id)]
        domain: Option<String>,
        #[command(flatten)]
        owner: OwnerArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show the tasks that can start by track, and what each blocked one waits for.
    #[command(after_help = "\
Exit codes:
  0  the tasks were shown
  1  the command was refused or failed, or the task file holds a problem
  2  wrong use, or the caller owns no task file and named no owner")]
    Ready {
        #[command(flatten)]
        owner: OwnerArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print each problem of the task file with its line.
    #[command(after_help = "\
Exit codes:
  0  the task file holds no problem
  1  the task file or its history holds a problem, or the command was refused or
     failed
  2  wrong use, or the caller owns no task file and named no owner")]
    Validate {
        #[command(flatten)]
        owner: OwnerArgs,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
}
