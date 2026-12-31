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

    /// The ranks that a soldier of this rank can stand under.
    pub const fn superiors(self) -> &'static [Self] {
        match self {
            Self::General => &[],
            Self::Colonel => &[Self::General],
            Self::Captain => &[Self::General, Self::Colonel],
            Self::Lieutenant => &[Self::Captain],
            Self::Aide => &[Self::General, Self::Captain],
            Self::Worker => &[Self::Captain, Self::Lieutenant, Self::General],
        }
    }

    /// Whether a soldier of this rank can stand under one of another rank, or
    /// with `None` directly under the user.
    pub fn stands_under(self, superior: Option<Self>) -> bool {
        superior.map_or(self != Self::Colonel, |rank| {
            self.superiors().contains(&rank)
        })
    }

    /// Whether the soldier of this rank stands for one scope.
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

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES chain:rank-has-allowed-superiors
    #[test]
    fn superiors_follow_the_table() {
        let table = [
            (Rank::General, "user"),
            (Rank::Colonel, "general"),
            (Rank::Captain, "general colonel user"),
            (Rank::Lieutenant, "captain user"),
            (Rank::Aide, "general captain user"),
            (Rank::Worker, "captain lieutenant general user"),
        ];
        for (rank, allowed) in table {
            let has = |name: &str| allowed.split(' ').any(|one| one == name);
            assert_eq!(rank.stands_under(None), has("user"), "{rank:?}");
            for superior in Rank::ALL {
                let stands = rank.stands_under(Some(superior));
                assert_eq!(stands, has(superior.name()), "{rank:?} {superior:?}");
            }
        }
    }
}
