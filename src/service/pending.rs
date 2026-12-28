//! What waits for the user now.

use super::Service;
use super::sessions::failed;
use crate::domain::item::{Item, in_order};
use crate::protocol::{Answer, Reply};

/// Every item, the oldest one first. Each kind of work adds its own ones.
pub fn list(service: &Service) -> Answer {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The items were not shown.", &error))?;
    let by_hand = service.by_hand.look(service, &sessions);
    let of_sessions = sessions.iter().filter_map(|session| {
        let wait = session.wait.as_ref()?;
        Some(Item::stuck(session.name.as_str(), &session.agent, wait))
    });
    let of_the_user = by_hand.iter().filter_map(|agent| {
        let wait = agent.wait.as_ref()?;
        Some(Item::stuck(agent.name.as_str(), &agent.agent, wait))
    });
    Ok(Reply::Items(in_order(
        of_sessions.chain(of_the_user).collect(),
    )))
}
