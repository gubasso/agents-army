//! The start of a program in a tab with exactly the environment that it needs.
//! kitty gives its own environment to a program, so a private file carries the right one.

use super::Answer;
use crate::adapters::starts::{self, Content, Prepared};
use crate::adapters::terminal::Open;

/// The start of a program in a new tab. A file that it wrote goes away with this value,
/// unless its tab can still come.
pub struct Start {
    /// `None` where the service wrote the file.
    prepared: Option<Prepared>,
    /// The command that kitty starts.
    pub command: Vec<String>,
}

impl Start {
    pub fn write(command: &[String], input: &Open) -> Answer<Self> {
        if let Some(command) = starts::for_kitty(command) {
            return Ok(Self {
                prepared: None,
                command,
            });
        }
        let failed = |error| format!("the start of the tab cannot be written: {error}");
        let content = Content {
            command: command.to_vec(),
            dir: input.dir.clone(),
            env: input.env.clone(),
        };
        let prepared = Prepared::write(&content).map_err(failed)?;
        let command = prepared.command().map_err(failed)?;
        let command = starts::for_kitty(&command).unwrap_or(command);
        Ok(Self {
            prepared: Some(prepared),
            command,
        })
    }

    /// The tab is there or can still come, and it takes the file.
    pub fn leave(self) {
        if let Some(prepared) = self.prepared {
            prepared.leave();
        }
    }
}
