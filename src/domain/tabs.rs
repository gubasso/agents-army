//! The order of the tabs in a window.

use super::rank::Rank;
use super::session::{Session, SessionId, Superior};

/// The place of a rank in a window. An aide has the place of its superior.
const fn place(rank: Rank) -> u8 {
    match rank {
        Rank::General => 0,
        Rank::Colonel => 1,
        Rank::Captain => 2,
        Rank::Lieutenant => 3,
        Rank::Worker => 4,
        // Only where its superior has no tab in this window.
        Rank::Aide => 5,
    }
}

/// The place of the tab of a new session, counted from 0, or `None` for the end.
/// `tabs` holds the session of each tab, or `None` for a tab of the user.
pub fn position(tabs: &[Option<&Session>], rank: Rank, superior: &Superior) -> Option<usize> {
    let tab_of = |id: &SessionId| {
        let mut tabs = tabs.iter();
        tabs.position(|tab| tab.is_some_and(|session| session.id == *id))
    };
    let position = match superior {
        Superior::Session(id) if rank == Rank::Aide && tab_of(id).is_some() => {
            let after = tab_of(id).map_or(0, |tab| tab + 1);
            let beside = tabs[after..].iter().take_while(|tab| {
                tab.is_some_and(|one| one.rank == Rank::Aide && one.superior == *superior)
            });
            after + beside.count()
        }
        _ => {
            let place_of = |session: &Session| match &session.superior {
                Superior::Session(id) if session.rank == Rank::Aide => {
                    let above = tab_of(id).and_then(|tab| tabs[tab]);
                    place(above.map_or(Rank::Aide, |above| above.rank))
                }
                _ => place(session.rank),
            };
            let is_later = |session: &Session| place_of(session) > place(rank);
            tabs.iter().position(|tab| tab.is_some_and(is_later))?
        }
    };
    (position < tabs.len()).then_some(position)
}

#[cfg(test)]
mod tests {
    use super::super::name::SessionName;
    use super::super::session::State;
    use super::*;

    fn session(id: &str, rank: Rank, superior: Option<&str>) -> Session {
        Session {
            id: SessionId(id.to_owned()),
            name: SessionName::parse(id).unwrap(),
            rank,
            superior: under(superior),
            agent: "robin".to_owned(),
            profile: None,
            state: State::Idle,
            dir: "/shop".into(),
            project: None,
            scope: None,
            generation: 1,
            conversation: None,
            tab: None,
            has_events: false,
            process: None,
            wait: None,
            draft: None,
            instructions: None,
            desktop: None,
            first: None,
            is_given_up: false,
        }
    }

    fn under(superior: Option<&str>) -> Superior {
        superior.map_or(Superior::User, |id| {
            Superior::Session(SessionId(id.to_owned()))
        })
    }

    // VERIFIES places:tabs-follow-the-ranks
    #[test]
    fn each_session_opens_at_the_place_of_its_rank() {
        // A tab of the user is first, and another one stands between.
        let mut tabs: Vec<Option<Session>> = vec![None];
        let steps = [
            ("w1", Rank::Worker, None),
            ("l1", Rank::Lieutenant, None),
            ("a0", Rank::Aide, Some("c9")),
            ("c1", Rank::Captain, None),
            ("w2", Rank::Worker, None),
            ("a1", Rank::Aide, Some("c1")),
            ("a2", Rank::Aide, Some("c1")),
            ("c2", Rank::Captain, None),
            ("g1", Rank::General, None),
            ("a3", Rank::Aide, Some("g1")),
            ("o1", Rank::Colonel, Some("g1")),
        ];
        for (id, rank, superior) in steps {
            let shown: Vec<_> = tabs.iter().map(Option::as_ref).collect();
            let place = position(&shown, rank, &under(superior));
            let place = place.unwrap_or(tabs.len());
            tabs.insert(place, Some(session(id, rank, superior)));
        }
        let ids = tabs.iter().map(|tab| {
            let id = tab.as_ref().map(|session| session.id.0.as_str());
            id.unwrap_or("-")
        });
        let expected = "- g1 a3 o1 c1 a1 a2 c2 l1 w1 w2 a0";
        assert_eq!(ids.collect::<Vec<_>>().join(" "), expected);
    }

    #[test]
    fn a_tab_of_the_user_keeps_its_place() {
        let captain = session("c1", Rank::Captain, None);
        let worker = session("w1", Rank::Worker, None);
        let tabs = [None, Some(&captain), None, Some(&worker), None];
        let of = |rank, superior| position(&tabs, rank, &under(superior));
        assert_eq!(of(Rank::Captain, None), Some(3));
        assert_eq!(of(Rank::Aide, Some("c1")), Some(2));
        assert_eq!(of(Rank::Worker, None), None);
        assert_eq!(position(&[None], Rank::General, &Superior::User), None);
    }
}
