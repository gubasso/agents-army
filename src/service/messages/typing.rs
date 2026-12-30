//! The way through the terminal: a look at the screen, and then one paste.

use std::collections::BTreeSet;
use std::time::Duration;

use super::delivery::Step;
use super::{End, texts};
use crate::adapters::action::ActionError;
use crate::adapters::clock;
use crate::adapters::terminal::{self, Part};
use crate::config::profile;
use crate::config::profile::agent::Agent;
use crate::config::profile::terminal::Terminal;
use crate::domain::party::PartyId;
use crate::domain::text::to_type;
use crate::domain::wait::Draft;
use crate::service::focus::{self, Target};
use crate::service::people::{People, Receiver};
use crate::service::places::{self, Named};
use crate::service::{Service, waits};

const NOT_TYPED: &str = "The message was not typed.";

/// How long the agent can take to report the turn of a typed text. Until then,
/// nobody knows whether that turn opened a prompt.
const AFTER_THE_KEYS: Duration = Duration::from_secs(5);

/// Whether the program can see when to type for this agent, and can type.
pub async fn can_type(service: &Service, receiver: Receiver<'_>, profile: &Agent) -> bool {
    if !receiver.has_events || !profile.shows_when_to_type() {
        return false;
    }
    let terminal = terminal_of(service, receiver.target).await;
    terminal.is_some_and(|terminal| {
        let actions = &terminal.profile.actions;
        actions.screen.is_some() && actions.r#type.is_some()
    })
}

async fn terminal_of(service: &Service, target: Target<'_>) -> Option<Named<Terminal>> {
    let kept = match target {
        Target::Session(session) => session.tab.as_ref(),
        Target::ByHand(_) => None,
    };
    let own = kept.map(|tab| places::load(&service.folders, &tab.terminal, NOT_TYPED));
    if let Some(own) = own.transpose().ok()?.flatten() {
        return Some(own);
    }
    let configuration = focus::configuration_of(service, target).ok()?;
    let found = places::terminal(&service.folders, &configuration, NOT_TYPED);
    found.await.ok()?
}

/// Type each waiting message as one text. `events` is the count of the events
/// before the look at the state of the agent.
pub async fn give(service: &Service, people: &People, to: &PartyId, events: u64) -> Step {
    let Some(receiver) = people.receiver(to) else {
        return Step::Pause(None);
    };
    let look = match Look::at(service, receiver).await {
        Ok(look) => look,
        Err(why) => {
            tracing::warn!("{NOT_TYPED} {why}");
            return Step::Pause(None);
        }
    };
    match look.unsent {
        Some(text) if text.is_empty() => change_draft(service, to, None),
        Some(text) => {
            change_draft(service, to, Some(&text));
            return Step::Pause(None);
        }
        // Nobody knows what the input line holds.
        None => return Step::Pause(None),
    }
    // Nothing waits from here to the start of the action. An event since the look at
    // the state can mean a prompt.
    let messages = &service.messages;
    if messages.stops.get() || messages.events_of(to) != events {
        return Step::GoOn;
    }
    let numbers = messages.waiting(to);
    if numbers.is_empty() {
        return Step::GoOn;
    }
    let text = to_type(&texts(service, people, to, &numbers).join("\n\n"));
    let Some(handed) = messages.start(&service.sessions, &numbers) else {
        return Step::Pause(None);
    };
    let end = match terminal::enter(&look.enter, &look.at, &text).await {
        Ok(()) => End::Arrived,
        Err(error @ ActionError::Missing(_)) => {
            tracing::warn!("a message waits: {error}");
            End::Not
        }
        // A part of the keys can be there.
        Err(error) => {
            tracing::warn!("a message is in doubt: {error}");
            End::Unknown
        }
    };
    messages.end(&service.sessions, &handed, end);
    Step::Pause((end == End::Arrived).then_some(AFTER_THE_KEYS))
}

/// Forget the unsent text that stopped a message once the user cleared the line.
/// The screen costs an action of the terminal, so only such a text brings a look.
pub async fn look_at_the_draft(service: &Service, people: &People, to: &PartyId) {
    let Some(receiver) = people.receiver(to) else {
        return;
    };
    let has_a_draft = match receiver.target {
        Target::Session(session) => session.draft.is_some(),
        Target::ByHand(agent) => agent.draft.is_some(),
    };
    if !has_a_draft {
        return;
    }
    match Look::at(service, receiver).await {
        Ok(look) if look.unsent.as_deref() == Some("") => change_draft(service, to, None),
        // The next look that can type keeps the new text.
        Ok(_) => {}
        Err(why) => tracing::warn!("The input line was not read. {why}"),
    }
}

/// What stands on the screen of an agent.
struct Look {
    at: Part,
    /// The text of the input line, or `None` where no line shows it.
    unsent: Option<String>,
    /// The action that types.
    enter: Vec<String>,
}

impl Look {
    async fn at(service: &Service, receiver: Receiver<'_>) -> Result<Self, String> {
        let process = receiver.process.ok_or("Nobody knows its process.")?;
        let configuration = focus::configuration_of(service, receiver.target);
        let configuration = configuration.map_err(|failure| failure.why)?;
        let found = focus::find(service, receiver.target, &configuration).await;
        let found = found.map_err(|failure| failure.why)?;
        let actions = found.terminal.profile.actions;
        let (Some(screen), Some(enter)) = (actions.screen, actions.r#type) else {
            return Err("The terminal has no action for it.".to_owned());
        };
        let at = Part {
            window: found.place.window,
            tab: found.place.tab,
            pid: process.pid,
        };
        let screen = terminal::screen(&screen, &at).await;
        let screen = screen.map_err(|error| error.to_string())?;
        let profile = receiver.profile;
        let profile = profile.and_then(|own| profile::load::<Agent>(&service.folders, own));
        let profile = profile.and_then(|loaded| loaded.content.ok());
        let unsent = profile.and_then(|profile| profile.unsent_text(&screen));
        Ok(Self { at, unsent, enter })
    }
}

/// Keep the unsent text that stops a message, or forget it.
fn change_draft(service: &Service, to: &PartyId, text: Option<&str>) {
    let new = |old: Option<&Draft>| {
        let text = text?.to_owned();
        let fresh = || Draft {
            number: None,
            since: clock::now(),
            text: String::new(),
        };
        let draft = old.cloned().unwrap_or_else(fresh);
        Some(Draft { text, ..draft })
    };
    match to {
        PartyId::Session(id) => {
            let sessions = &service.sessions;
            let changed = sessions.change(id, |own| own.draft = new(own.draft.as_ref()));
            if let Err(failure) = changed {
                tracing::error!("{}", failure.why);
            }
        }
        PartyId::ByHand(process) => service.by_hand.change_draft(*process, new),
        PartyId::User | PartyId::Program => {}
    }
    waits::number_each(service);
}

/// Forget each unsent text that stops no message now.
pub fn forget_the_drafts(service: &Service, waiting: &BTreeSet<PartyId>) {
    let sessions = service.sessions.all().unwrap_or_default().into_iter();
    let sessions = sessions.filter(|session| session.draft.is_some());
    let sessions = sessions.map(|session| PartyId::Session(session.id));
    let agents = service.by_hand.with_a_draft().into_iter();
    for id in sessions.chain(agents.map(PartyId::ByHand)) {
        if !waiting.contains(&id) {
            change_draft(service, &id, None);
        }
    }
}
