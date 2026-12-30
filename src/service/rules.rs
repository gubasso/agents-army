//! The rules of a rank as they are now.

use std::path::Path;

use crate::adapters::folders::Folders;
use crate::adapters::project::wrong_pointer;
use crate::config::{Configuration, Context, Problem};
use crate::domain::rank::Rank;
use crate::protocol::{Answer, Exit, Failure, Reply, ShownRules};

/// The rules that a new session of this rank would get, without each table that
/// has a mistake.
pub fn show(folders: &Folders, rank: Rank, context: &Context) -> Answer {
    let configuration = Configuration::load(folders, context).map_err(|error| {
        let (what, why) = ("The rules were not shown.", error.to_string());
        Failure::new(Exit::Failed, "config/no-project", what, why)
            .next("Give `--project` a folder of a git repository, or leave it out.")
    })?;
    let pointer = wrong_pointer(configuration.project.as_deref().map(Path::new));
    let problems = configuration.problems.iter().map(Problem::text);
    Ok(Reply::Rules(ShownRules {
        rules: configuration.rules(rank),
        warnings: problems.chain(pointer).collect(),
    }))
}
