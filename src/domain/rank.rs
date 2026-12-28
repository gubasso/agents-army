//! The ranks of the chain, from the top to the bottom.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rank {
    General,
    Colonel,
    Captain,
    Lieutenant,
    Aide,
    Worker,
}

impl Rank {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Colonel,
        Self::Captain,
        Self::Lieutenant,
        Self::Aide,
        Self::Worker,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Colonel => "colonel",
            Self::Captain => "captain",
            Self::Lieutenant => "lieutenant",
            Self::Aide => "aide",
            Self::Worker => "worker",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rank| rank.name() == text)
    }

    /// Whether the session of this rank stands for one scope.
    pub const fn needs_a_scope(self) -> bool {
        matches!(self, Self::Aide | Self::Colonel)
    }

    /// Whether the agent of this rank shows no notifications by default.
    pub const fn is_quiet(self) -> bool {
        matches!(self, Self::Captain | Self::Lieutenant | Self::Worker)
    }

    /// Whether this rank leaves the edits to its workers.
    pub const fn is_coordinator(self) -> bool {
        matches!(self, Self::Captain | Self::Lieutenant)
    }
}
