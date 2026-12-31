//! The soldiers as they are now.

use std::path::{Path, PathBuf};

use super::by_hand::ByHand;
use super::messages::caller_of;
use super::people::People;
use super::soldiers::failed;
use super::{Caller, Service, started};
use crate::adapters::project::checkout_of;
use crate::domain::brief::{self, Author, Place};
use crate::domain::name::USER;
use crate::domain::party::PartyId;
use crate::domain::soldier::{KeptBrief, Soldier, State, Superior, top_of_the_chain};
use crate::domain::text::visible;
use crate::protocol::{Answer, Exit, Failure, Listed, Me, Reply};

const NOT_SHOWN: &str = "The soldiers were not shown.";
const NOT_KNOWN: &str = "The soldier was not shown.";

/// Every soldier, or the live ones, or the ones of one project.
pub fn list(service: &Service, caller: &Caller, live: bool, dir: Option<&str>) -> Answer {
    let soldiers = started::soldiers(service);
    let soldiers = soldiers.map_err(|error| failed(NOT_SHOWN, &error))?;
    let known = root_of_the_caller(&soldiers, caller);
    let project = dir.map(|dir| root_for_the_filter(dir, known)).transpose()?;
    let agent_runs = |soldier: &Soldier| match soldier.state() {
        State::Ended => false,
        State::Starting => started::agent_runs(soldier),
        _ => true,
    };
    let shown = soldiers.iter().filter(|soldier| {
        (!live || agent_runs(soldier)) && (project.is_none() || soldier.project == project)
    });
    let shown = shown.map(|soldier| listed(&soldiers, soldier));
    let by_hand = service.by_hand.look(service, &soldiers);
    let by_hand = by_hand
        .iter()
        .filter(|agent| project.is_none() || agent.project == project);
    let shown = shown.chain(by_hand.map(by_the_user)).collect();
    Ok(Reply::Soldiers(chain_by_chain(shown)))
}

/// Put the soldiers of one chain together. The chains and the soldiers in each of
/// them keep their order.
fn chain_by_chain(mut soldiers: Vec<Listed>) -> Vec<Listed> {
    let mut chains: Vec<String> = Vec::new();
    for soldier in &soldiers {
        if !chains.contains(&soldier.chain) {
            chains.push(soldier.chain.clone());
        }
    }
    soldiers.sort_by_key(|soldier| chains.iter().position(|chain| *chain == soldier.chain));
    soldiers
}

/// The root that a calling soldier opened with.
pub fn root_of_the_caller<'a>(soldiers: &'a [Soldier], caller: &Caller) -> Option<&'a Path> {
    let Caller::Soldier(id) = caller else {
        return None;
    };
    let own = soldiers.iter().find(|soldier| soldier.id == *id)?;
    own.project.as_deref()
}

fn root_for_the_filter(dir: &str, known: Option<&Path>) -> Result<PathBuf, Failure> {
    let failure = |why: String| {
        Failure::new(Exit::Failed, "soldiers/no-project", NOT_SHOWN, why)
            .next("Give `--dir` a folder of a git repository with a main checkout.")
    };
    let checkout = checkout_of(Path::new(dir))
        .map_err(|error| failure(format!("`{}` cannot be read: {error}", visible(dir))))?
        .ok_or_else(|| failure(format!("`{}` is in no git repository", visible(dir))))?;
    checkout.root(known.as_slice()).ok_or_else(|| {
        let why = format!(
            "`{}` belongs to a repository with no main checkout there",
            visible(dir)
        );
        failure(why)
    })
}

/// The soldier that calls, with the order and the rules that it got last. The program
/// knows neither for an agent with no rank.
pub fn me(service: &Service, caller: &Caller, pid: Option<u32>) -> Answer {
    let people = People::look(service).map_err(|error| failed(NOT_KNOWN, &error))?;
    let caller = caller_of(service, &people, caller, pid, NOT_KNOWN)?;
    if let Some(soldier) = people.soldier(&caller.id) {
        let order = soldier.instructions.order.as_ref();
        return Ok(Reply::Me(Box::new(Me {
            soldier: listed(&people.soldiers, soldier),
            scope_line: Some(scope_line(service, soldier)),
            author_line: order.and_then(|order| author_line(&people, soldier, order)),
            instructions: Some(soldier.instructions.clone()),
        })));
    }
    let mut by_hand = people.by_hand.iter();
    let agent = by_hand.find(|agent| caller.id == PartyId::ByHand(agent.id));
    let agent = agent.ok_or_else(|| {
        let why = "the user is no soldier";
        let failure = Failure::new(Exit::Failed, "service/only-a-soldier", NOT_KNOWN, why);
        failure.next("Run `agents-army list`, which shows each soldier.")
    })?;
    Ok(Reply::Me(Box::new(Me {
        soldier: by_the_user(agent),
        scope_line: None,
        author_line: None,
        instructions: None,
    })))
}

/// The line that names the author of a brief, with the present name. A brief that the
/// program wrote has none.
fn author_line(people: &People, soldier: &Soldier, order: &KeptBrief) -> Option<String> {
    let id = &order.author.id;
    match id {
        PartyId::Program | PartyId::Nobody => None,
        PartyId::User => Some(brief::author_line(None)),
        PartyId::Soldier(_) | PartyId::ByHand(_) => {
            let own = PartyId::Soldier(soldier.id.clone());
            Some(brief::author_line(Some(&Author {
                name: &people.now(&order.author).name,
                was_the_superior: order.is_from_the_superior,
                is_the_superior: people.is_the_superior(id, &own),
            })))
        }
    }
}

/// The line with the scope of a soldier, as its first message holds it.
pub fn scope_line(service: &Service, soldier: &Soldier) -> String {
    let place = Place {
        project: soldier.project.as_deref(),
        dir: &soldier.dir,
        home: &service.folders.home,
    };
    brief::scope_line(soldier.rank, soldier.scope.as_deref(), &place)
}

fn listed(all: &[Soldier], soldier: &Soldier) -> Listed {
    Listed {
        name: soldier.name.to_string(),
        rank: Some(soldier.rank),
        superior: superior_name(all, &soldier.superior),
        task: None,
        agent: soldier.agent.clone(),
        conversation: soldier.conversation.clone(),
        state: soldier.states().shown,
        dir: soldier.dir.display().to_string(),
        scope: soldier.scope.clone(),
        generation: soldier.generation,
        context_tokens: None,
        chain: top_of_the_chain(all, soldier).name.to_string(),
        older_rules: false,
    }
}

/// An agent that the user started by hand.
fn by_the_user(agent: &ByHand) -> Listed {
    Listed {
        name: agent.name.to_string(),
        rank: None,
        superior: USER.to_owned(),
        task: None,
        agent: agent.agent.clone(),
        conversation: agent.conversation.clone(),
        state: agent.states.shown,
        dir: agent.dir.display().to_string(),
        scope: None,
        generation: 1,
        context_tokens: None,
        chain: agent.name.to_string(),
        older_rules: false,
    }
}

/// The name of a superior. The user takes the place of one that is gone.
fn superior_name(all: &[Soldier], superior: &Superior) -> String {
    let found = match superior {
        Superior::User => None,
        Superior::Soldier(id) => all.iter().find(|soldier| soldier.id == *id),
    };
    found.map_or_else(|| USER.to_owned(), |soldier| soldier.name.to_string())
}
