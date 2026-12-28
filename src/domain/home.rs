//! The folder where a session of each rank works.

use super::rank::Rank;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    /// The folder in `general.home`.
    OfTheGeneral,
    /// The main checkout of the project.
    MainCheckout,
    /// The worktree that the session is given, else the main checkout.
    WorktreeOrMain,
    /// The checkout or worktree that the session is given.
    Given,
}

impl Home {
    /// The home of a rank. `superior` is `None` for the user.
    pub const fn of(rank: Rank, superior: Option<Rank>) -> Self {
        match (rank, superior) {
            (Rank::Captain, _) | (Rank::Aide, Some(Rank::Captain)) => Self::MainCheckout,
            (Rank::General | Rank::Colonel | Rank::Aide, _) => Self::OfTheGeneral,
            (Rank::Lieutenant, _) => Self::WorktreeOrMain,
            (Rank::Worker, _) => Self::Given,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_aide_works_where_its_superior_works() {
        assert_eq!(
            Home::of(Rank::Aide, Some(Rank::Captain)),
            Home::MainCheckout
        );
        for superior in [None, Some(Rank::General)] {
            assert_eq!(Home::of(Rank::Aide, superior), Home::OfTheGeneral);
        }
    }
}
