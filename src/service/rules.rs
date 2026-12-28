//! The rules of a rank as they are now.

use crate::adapters::folders::Folders;
use crate::config::{Configuration, Context, Problem};
use crate::domain::rank::Rank;
use crate::protocol::{Answer, Exit, Failure, Reply, ShownRules};

/// The rules that a new session of this rank would get, without each table that
/// has a mistake.
pub fn show(folders: &Folders, rank: Rank, context: &Context) -> Answer {
    let rules = of_the_rank(folders, rank, context, "The rules were not shown.")?;
    Ok(Reply::Rules(rules))
}

pub fn of_the_rank(
    folders: &Folders,
    rank: Rank,
    context: &Context,
    what: &str,
) -> Result<ShownRules, Failure> {
    let configuration = Configuration::load(folders, context).map_err(|error| {
        let why = error.to_string();
        Failure::new(Exit::Failed, "config/no-project", what, why)
            .next("Give `--project` a folder of a git repository, or leave it out.")
    })?;
    Ok(ShownRules {
        rules: configuration.rules(rank),
        warnings: configuration.problems.iter().map(Problem::text).collect(),
    })
}
