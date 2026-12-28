//! The agent profiles that exist now.

use super::Service;
use super::sessions::failed;
use crate::config::profile::{self, agent::Agent};
use crate::protocol::{Answer, ListedAgent, Reply};

/// Every profile. One with a mistake stays in the list.
pub fn list(service: &Service) -> Answer {
    let sessions = service.sessions.all();
    let sessions = sessions.map_err(|error| failed("The agents were not shown.", &error))?;
    let is_used = |name: &str| {
        let mut live = sessions.iter().filter(|session| session.is_live());
        live.any(|session| session.agent == name)
    };
    let names = profile::names::<Agent>(&service.folders);
    let all = names.iter().filter_map(|name| {
        let loaded = profile::load::<Agent>(&service.folders, name)?;
        let (cannot, problems) = match loaded.content {
            Ok(agent) => (agent.cannot, Vec::new()),
            Err(problems) => (Vec::new(), problems),
        };
        Some(ListedAgent {
            in_use: is_used(name),
            name: loaded.name,
            file: loaded.file,
            cannot,
            problems,
        })
    });
    Ok(Reply::Agents(all.collect()))
}
