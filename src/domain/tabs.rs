//! The order of the tabs in a session.

use super::rank::Rank;
use super::soldier::Soldier;

/// The place of a rank in a session.
const fn place(rank: Rank) -> u8 {
    match rank {
        Rank::General => 0,
        Rank::Colonel => 1,
        Rank::Aide => 2,
        Rank::Captain => 3,
        Rank::Lieutenant => 4,
        Rank::Worker => 5,
    }
}

/// The place of the tab of a new soldier, counted from 0, or `None` for the end.
/// `tabs` holds the soldier of each tab, or `None` for a tab of the user.
pub fn position(tabs: &[Option<&Soldier>], rank: Rank) -> Option<usize> {
    let is_later = |soldier: &Soldier| place(soldier.rank) > place(rank);
    tabs.iter().position(|tab| tab.is_some_and(is_later))
}

#[cfg(test)]
mod tests {
    use super::super::name::SoldierName;
    use super::super::run::Run;
    use super::super::soldier::{Instructions, SoldierId, State, Superior};
    use super::*;

    fn soldier(id: &str, rank: Rank) -> Soldier {
        Soldier {
            id: SoldierId(id.to_owned()),
            name: SoldierName::parse(id).unwrap(),
            rank,
            superior: Superior::User,
            agent: "robin".to_owned(),
            profile: "robin".to_owned(),
            run: Run::in_the_state(State::Idle),
            dir: "/shop".into(),
            project: None,
            scope: None,
            generation: 1,
            conversation: None,
            conversations: Vec::new(),
            stray: None,
            tab: None,
            process: None,
            wait: None,
            instructions: Instructions::default(),
            desktop: None,
            first: None,
            is_given_up: false,
            last_missed: None,
            missed_up_to: std::collections::BTreeMap::new(),
            last_heard: None,
        }
    }

    // VERIFIES places:tabs-follow-the-ranks
    #[test]
    fn each_soldier_opens_at_the_place_of_its_rank() {
        // A tab of the user is first.
        let mut tabs: Vec<Option<Soldier>> = vec![None];
        for (id, rank) in [
            ("w1", Rank::Worker),
            ("l1", Rank::Lieutenant),
            ("c1", Rank::Captain),
            ("w2", Rank::Worker),
            ("a1", Rank::Aide),
            ("c2", Rank::Captain),
            ("a2", Rank::Aide),
            ("g1", Rank::General),
            ("o1", Rank::Colonel),
            ("l2", Rank::Lieutenant),
            ("o2", Rank::Colonel),
        ] {
            let shown: Vec<_> = tabs.iter().map(Option::as_ref).collect();
            let place = position(&shown, rank).unwrap_or(tabs.len());
            tabs.insert(place, Some(soldier(id, rank)));
        }
        let ids = tabs.iter().map(|tab| {
            let id = tab.as_ref().map(|soldier| soldier.id.0.as_str());
            id.unwrap_or("-")
        });
        let expected = "- g1 o1 o2 a1 a2 c1 c2 l1 l2 w1 w2";
        assert_eq!(ids.collect::<Vec<_>>().join(" "), expected);
    }

    // VERIFIES places:tabs-follow-the-ranks
    #[test]
    fn a_tab_of_the_user_keeps_its_place() {
        let captain = soldier("c1", Rank::Captain);
        let worker = soldier("w1", Rank::Worker);
        let tabs = [None, Some(&captain), None, Some(&worker), None];
        assert_eq!(position(&tabs, Rank::Aide), Some(1));
        assert_eq!(position(&tabs, Rank::Captain), Some(3));
        assert_eq!(position(&tabs, Rank::Worker), None);
        assert_eq!(position(&[None], Rank::General), None);
    }
}
