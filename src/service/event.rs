//! What the agent of a session reports.

use std::time::{Duration, UNIX_EPOCH};

use serde_json::Value;

use super::by_hand::{Profiles, leads_to};
use super::people::People;
use super::sessions::failed;
use super::{Caller, Given, Service, messages, pending, waits};
use crate::adapters::clock;
use crate::adapters::files::{self, Birth};
use crate::adapters::json;
use crate::adapters::processes::{self, Process};
use crate::config::profile::{
    self,
    agent::{Agent, Way},
};
use crate::domain::conversation::field as field_of;
use crate::domain::message::BETWEEN;
use crate::domain::own_conversation::{self, Holder, Made, NotOwn};
use crate::domain::owner_by_hand::Owner;
use crate::domain::party::PartyId;
use crate::domain::path_pattern::Below;
use crate::domain::process::{ProcessId, is_an_orphan, is_inside_another};
use crate::domain::session::{Event, Session, State};
use crate::domain::text::in_a_shell;
use crate::domain::wait::{Wait, WaitKind};
use crate::protocol::{Exit, Failure, Reply};

/// The variable that leads each process of a session to its socket.
pub const SOCKET: &str = "AGENTS_ARMY_SOCKET";

/// The most bytes of the id of a conversation. A longer one is no id.
const LONGEST_ID: usize = 1024;

/// The most characters of a refused id that a line shows.
const LONGEST_SHOWN: usize = 64;

/// Why the program denies a menu. The agent reads it.
const HOW_TO_ASK: &str = "The user does not see a menu of this session. Ask them with \
    `agents-army ask \"<question>\" --context \"<what they need to know>\" --option \"<one>\" \
    --option \"<other>\"`. The answer comes to you as a message.";

/// Take an event, and give what the agent gets for it. The kind of an event counts also
/// where nobody can read its text, and the agent then gets nothing.
pub fn take(
    service: &Service,
    caller: &Caller,
    pid: Option<u32>,
    event: Event,
    text: &str,
) -> Result<Given, Failure> {
    let not_kept = |error| failed("The event was not kept.", &error);
    let sessions = service.sessions.all().map_err(not_kept)?;
    let read = if text.trim().is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_str(text)
    };
    let (report, mistake) = match read {
        Ok(report) => (report, None),
        Err(error) => (Value::Null, Some(json::mistake(text.as_bytes(), &error))),
    };
    let session = match caller {
        Caller::Session(id) => sessions.iter().find(|session| session.id == *id),
        Caller::User => None,
    };
    let taken = match (session, pid) {
        (Some(session), pid) => {
            take_of_a_session(service, &sessions, session, pid, event, &report)?
        }
        (None, Some(pid)) => {
            let by_hand = &service.by_hand;
            let agent = by_hand.take(service, &sessions, pid, event, &report);
            agent.map(|id| Taken {
                from: PartyId::ByHand(id),
                denial: None,
                warning: None,
            })
        }
        (None, None) => None,
    };
    let Some(taken) = taken else {
        return Ok(Reply::Nothing.into());
    };
    waits::number_each(service);
    service.messages.count_the_event(&taken.from);
    if matches!(event, Event::Prompt | Event::Tool) {
        service
            .messages
            .end_the_wait(&service.sessions, &taken.from);
    }
    if let Some(mistake) = mistake {
        return Err(not_read(&mistake));
    }
    let mut given = if let Some(denial) = taken.denial {
        // A waiting text comes with the next event.
        Reply::ForTheAgent(denial).into()
    } else {
        let people = People::look(service).map_err(not_kept)?;
        texts(service, &people, &taken.from, event, &report)
    };
    if let Some(warning) = taken.warning {
        let text = match given.reply {
            Reply::ForTheAgent(text) => Some(text),
            _ => None,
        };
        given.reply = Reply::Warned { text, warning };
    }
    Ok(given)
}

fn not_read(mistake: &str) -> Failure {
    let why = format!("nobody can read its text on stdin: {mistake}");
    let what = "The text of the event was not read.";
    Failure::new(Exit::Failed, "agents/event-text", what, why).next(
        "Compare the settings of the agent with the ones of `agents-army agent settings \
         <agent>`.",
    )
}

/// An event that counts.
struct Taken {
    from: PartyId,
    /// The answer that denies the tool of the event.
    denial: Option<String>,
    /// Why the conversation of the event does not count.
    warning: Option<String>,
}

/// Each text that waits for an agent at its event, as one text.
fn texts(service: &Service, people: &People, to: &PartyId, event: Event, report: &Value) -> Given {
    let profile = people.receiver(to).and_then(|receiver| {
        let loaded = profile::load::<Agent>(&service.folders, receiver.profile?)?;
        loaded.content.ok()
    });
    let Some(profile) = profile else {
        return Reply::Nothing.into();
    };
    let is_with_the_user = people.session(to).is_none_or(Session::is_with_the_user);
    // The turn of a message of the program is no text of the user.
    let shows_the_reminder = event == Event::Prompt
        && is_with_the_user
        && !service.messages.is_a_text_of_the_program(to, report);
    let reminder = shows_the_reminder.then(|| reminder(pending::count(service, people, to)));
    let reminder = reminder.flatten();
    let more = reminder.as_ref().map_or(0, String::len);
    let (mut texts, handed) = messages::for_an_event(service, people, to, &profile, event, more);
    let whole: usize = texts.iter().map(|text| text.len() + BETWEEN.len()).sum();
    // The next input of the user shows it again.
    let has_place = |_: &String| {
        let longest = profile.longest_answer();
        texts.is_empty() || longest.is_none_or(|longest| whole + more <= longest)
    };
    let reminder = reminder.filter(has_place);
    texts.extend(reminder);
    if texts.is_empty() {
        return Reply::Nothing.into();
    }
    if event == Event::TurnEnded
        && !handed.is_empty()
        && profile.way(false) == Way::Wait
        && let PartyId::Session(id) = to
    {
        // The agent goes on with the text, so a waiting command gives it no other one.
        messages::set_the_turn(service, id, true);
    }
    let answer = profile.answer(event, &texts.join(BETWEEN));
    Given {
        reply: answer.map_or(Reply::Nothing, Reply::ForTheAgent),
        handed,
    }
}

fn reminder(count: usize) -> Option<String> {
    let (items, them) = match count {
        0 => return None,
        1 => ("1 item waits".to_owned(), "it"),
        count => (format!("{count} items wait"), "them"),
    };
    Some(format!(
        "{items} for the user, who opens {them} with `agents-army inbox`."
    ))
}

/// Who calls from inside a session.
pub enum FromInside {
    /// The agent of the session. Its process is `None` where nobody can tell it.
    ItsAgent(Option<ProcessId>),
    /// An agent that runs inside the one of the session, or a process that goes on after
    /// such an agent.
    AnotherAgent,
}

/// Which agent of a session a process works for.
pub fn who_calls(service: &Service, session: &Session, caller: Option<u32>) -> FromInside {
    let socket = service.sessions.socket_of(session);
    let profiles = Profiles::load(service);
    let senders = caller.map_or_else(Vec::new, |caller| {
        profiles.senders_above(caller, |process| leads_to(process, &socket))
    });
    // Before the first event, the session has its oldest agent.
    let known = session.process.or_else(|| profiles.oldest_of(&socket));
    let line = known.map_or_else(Vec::new, processes::line_of);
    if is_inside_another(&senders, session.process, &line) {
        return FromInside::AnotherAgent;
    }
    let above = caller.map_or_else(Vec::new, processes::above);
    let above: Vec<ProcessId> = above.iter().map(Process::id).collect();
    if is_an_orphan(&senders, &line, &above) {
        return FromInside::AnotherAgent;
    }
    FromInside::ItsAgent(senders.first().map(|sender| sender.id))
}

/// Take an event of this session, whatever else the text says. `caller` is the
/// process that reports it. An agent that runs inside the one of the session
/// changes nothing.
fn take_of_a_session(
    service: &Service,
    sessions: &[Session],
    session: &Session,
    caller: Option<u32>,
    event: Event,
    report: &Value,
) -> Result<Option<Taken>, Failure> {
    let id = &session.id;
    // Its agent has to end, so it does no work that counts.
    if session.is_given_up {
        return Ok(None);
    }
    let FromInside::ItsAgent(sender) = who_calls(service, session, caller) else {
        return Ok(None);
    };
    let socket = service.sessions.socket_of(session);
    let loaded = profile::load::<Agent>(&service.folders, &session.profile);
    // The session goes on with a profile that got a mistake later.
    let profile = loaded.and_then(|loaded| loaded.content.ok());
    let tells_turns = profile
        .as_ref()
        .map_or(session.state != State::Unknown, Agent::tells_turns);
    let conversation = profile
        .as_ref()
        .and_then(Agent::conversation_field)
        .and_then(|field| named(report, field));
    let files = profile.as_ref().and_then(Agent::conversation_files);
    let own = conversation.map(|id| {
        let start = sender.or(session.process).or(session.first);
        own_conversation(service, sessions, session, start, files, id?)
    });
    let (conversation, warning) = match own.transpose() {
        Ok(own) => (own, None),
        Err(why) => (None, Some(why)),
    };
    let told = profile
        .as_ref()
        .and_then(|profile| profile.wait_in(event, report));
    let opens_a_menu = event == Event::Tool && told == Some(WaitKind::Menu);
    let denial = profile
        .filter(|_| opens_a_menu && !session.shows_its_menus(sessions))
        .and_then(|profile| profile.denial(HOW_TO_ASK));
    // The menu does not open, so nobody waits.
    let told = told.filter(|_| denial.is_none());
    service.sessions.change(id, |session| {
        session.has_events = true;
        session.process = sender.or(session.process);
        session.wait = Wait::after(session.wait.as_ref(), event, told, |kind| Wait {
            number: None,
            kind,
            since: clock::now(),
            process: session
                .process
                .or_else(|| Profiles::load(service).oldest_of(&socket)),
        });
        session.state = if session.wait.is_some() {
            State::Stuck
        } else {
            session.state.after(event, tells_turns)
        };
        if let Some(own) = conversation {
            if !session.conversations.contains(&own) {
                session.conversations.push(own.clone());
            }
            session.conversation = Some(own);
        }
        if event == Event::Ended {
            session.draft = None;
        }
    })?;
    Ok(Some(Taken {
        from: PartyId::Session(id.clone()),
        denial,
        warning,
    }))
}

/// The conversation of an event, where it is the own one of its session, or a line with
/// the reason. `start` is the process of the agent, and `files` comes from its profile.
fn own_conversation(
    service: &Service,
    sessions: &[Session],
    session: &Session,
    start: Option<ProcessId>,
    files: Option<&str>,
    id: String,
) -> Result<String, String> {
    let home = service.folders.home.display().to_string();
    let made = || {
        let Some(place) = files.and_then(|files| Below::of(files, &id, &home)) else {
            return Made::Unknown;
        };
        let start = start.map_or_else(
            || UNIX_EPOCH + Duration::from_millis(session.id.time()),
            processes::start_of,
        );
        match files::birth(&place) {
            Birth::NoFile => Made::AfterTheStart,
            Birth::At(time) if time >= start => Made::AfterTheStart,
            Birth::At(_) => Made::BeforeTheStart,
            Birth::Unknown => Made::Unknown,
        }
    };
    let by_hand = || {
        // An agent can have ended since the last look.
        let _ = service.by_hand.look(service, sessions);
        let counts = |one: &Owner| one.had(&id);
        let all = service.by_hand.holders(service, None, counts);
        let all = all.into_iter().map(|(agent, own)| {
            let is_in_it = agent != Holder::Ended && own.is_in(&id);
            (agent, is_in_it)
        });
        // The user can go to the one that runs with it now.
        let (agent, is_in_it) = all.min_by_key(|(_, is_in_it)| !is_in_it)?;
        Some(NotOwn::OfAnAgent { agent, is_in_it })
    };
    let why = match own_conversation::check(session, sessions, &id, by_hand, made) {
        Ok(()) => return Ok(id),
        Err(why) => why,
    };
    let adopt = [
        "agents-army",
        "adopt",
        "--conversation",
        &id,
        "--agent",
        &session.agent,
    ];
    let adopt = in_a_shell(&adopt.map(str::to_owned));
    let (why, next) = match why {
        NotOwn::Of(other) => (
            format!("belongs to `{other}`"),
            format!("agents-army resume {other}"),
        ),
        NotOwn::OfAnAgent {
            agent: Holder::Named(name),
            is_in_it: true,
        } => (
            format!("belongs to `{name}`"),
            format!("agents-army focus {name}"),
        ),
        // It goes on with another one, so no window shows this one.
        NotOwn::OfAnAgent {
            agent: Holder::Named(_),
            ..
        } => (
            "is not free: an agent that you started by hand had it".to_owned(),
            adopt,
        ),
        NotOwn::OfAnAgent { agent, .. } => (format!("belongs to {agent}"), adopt),
        NotOwn::Old => ("is older than the agent".to_owned(), adopt),
        NotOwn::Unsure => ("has a start that nobody can tell".to_owned(), adopt),
    };
    Err(format!(
        "`{}` keeps its own conversation, because `{id}` {why}. To go on with that one, run \
         `{next}`.",
        session.name
    ))
}

/// The id of the conversation in the field of an event, or a line for an id that the
/// program refuses. The result is `None` where the event names none.
fn named(report: &Value, field: &str) -> Option<Result<String, String>> {
    let text = field_of(report, field)?
        .as_str()
        .filter(|id| !id.is_empty())?;
    let refused = || {
        let start: String = text.chars().take(LONGEST_SHOWN).collect();
        format!("The conversation does not count, because `{start}` is no id of one.")
    };
    Some(conversation(report, field).ok_or_else(refused))
}

/// The id of the conversation in the field of an event, such as `session.id`.
pub fn conversation(report: &Value, field: &str) -> Option<String> {
    let id = field_of(report, field)?;
    // It goes into the arguments and the paths of later commands, and a star in a
    // path fits the file of another conversation.
    let is_id = |id: &&str| {
        !id.is_empty()
            && id.len() <= LONGEST_ID
            && !id.starts_with(['-', '.'])
            && !id.contains(|sign: char| sign.is_control() || matches!(sign, '/' | '*'))
    };
    id.as_str().filter(is_id).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_id_counts_as_one() {
        let of = |text: &str, field: &str| {
            let report = serde_json::from_str(text).unwrap_or_default();
            conversation(&report, field)
        };
        let text = r#"{"session": {"id": "a-1", "n": 4}, "plain": "b"}"#;
        assert_eq!(of(text, "session.id").as_deref(), Some("a-1"));
        assert_eq!(of(text, "plain").as_deref(), Some("b"));
        for field in ["session", "session.n", "other", "plain.id"] {
            assert_eq!(of(text, field), None, "{field}");
        }
        for id in ["", "--resume=x", "../x", "a/b", "a*b", "a\\nb"] {
            assert_eq!(of(&format!(r#"{{"id": "{id}"}}"#), "id"), None, "{id}");
        }
        let long = "a".repeat(LONGEST_ID + 1);
        assert_eq!(of(&format!(r#"{{"id": "{long}"}}"#), "id"), None);
        assert_eq!(of("no JSON", "id"), None);
    }
}
