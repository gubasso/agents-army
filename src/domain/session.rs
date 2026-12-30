//! One session: what the program keeps about it, and what its events change.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::name::SessionName;
use super::own_conversation::Stray;
use super::party::Party;
use super::process::ProcessId;
use super::rank::Rank;
use super::rule::Rule;
use super::wait::{Draft, Wait};

/// The record of a session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// It never changes, and a later session has a greater one.
    pub id: SessionId,
    pub name: SessionName,
    pub rank: Rank,
    pub superior: Superior,
    /// The id of the agent in `agents.list`. Each new process takes the present
    /// command of this entry.
    pub agent: String,
    /// The name of the profile that says how to talk to its running agent. A change of
    /// the list counts only for the next process.
    pub profile: String,
    pub state: State,
    /// The folder where the session works.
    pub dir: PathBuf,
    /// The root of the project. A session with the home of the general has none.
    pub project: Option<PathBuf>,
    pub scope: Option<String>,
    pub generation: u32,
    /// The id of the conversation, once the agent told it.
    pub conversation: Option<String>,
    /// The id of each conversation that it had, with the present one. No other session
    /// has one of them.
    pub conversations: Vec<String>,
    /// The one of its agent now, where that is not an own one.
    pub stray: Option<Stray>,
    /// The tab, where the session runs in one.
    pub tab: Option<Tab>,
    /// Whether an event of the agent arrived.
    pub has_events: bool,
    /// The process of the agent that sent its last event.
    pub process: Option<ProcessId>,
    /// The process of its tab, which asked the service before it became the agent, or the
    /// one of the caller in a terminal of the user.
    pub first: Option<ProcessId>,
    /// Why it waits for the user, in the state `stuck`.
    pub wait: Option<Wait>,
    /// The unsent text that stops a message.
    pub draft: Option<Draft>,
    /// What its agent got last.
    pub instructions: Instructions,
    /// The desktop that the user asked for. A later start in a tab takes it.
    pub desktop: Option<String>,
    /// Whether its opening failed, and only its process still has to end.
    pub is_given_up: bool,
}

/// What an agent got last. Whoever gives it a new brief or new rules changes them
/// here too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instructions {
    /// The last brief, or `None` where the user gives the order.
    pub order: Option<KeptBrief>,
    pub rules: Vec<Rule>,
}

/// A brief as its session got it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptBrief {
    pub text: String,
    pub author: Party,
    /// Whether the author was the direct superior of the session then.
    pub is_from_the_superior: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub String);

impl SessionId {
    /// When the session opened, in milliseconds after the start of 1970.
    pub fn time(&self) -> u64 {
        u64::from_str_radix(&self.0, 16).unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Superior {
    User,
    Session(SessionId),
}

/// The place of a tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// The name of the terminal profile.
    pub terminal: String,
    pub window: String,
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Starting,
    Working,
    Idle,
    /// It waits for the user.
    Stuck,
    Ended,
    /// The agent does not tell what it does.
    Unknown,
}

impl State {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Working => "working",
            Self::Idle => "idle",
            Self::Stuck => "stuck",
            Self::Ended => "ended",
            Self::Unknown => "unknown",
        }
    }
}

/// An event that an agent reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// A conversation started or goes on.
    Started,
    /// A turn starts.
    Prompt,
    /// It wants to use a tool.
    Tool,
    /// It waits at a permission prompt, a dialog, or a menu.
    NeedsUser,
    TurnEnded,
    /// The user stopped the turn. A command that it started can go on.
    Interrupted,
    /// The conversation or the program ended.
    Ended,
    /// It shortened its context.
    Compacted,
}

impl Event {
    pub const ALL: [Self; 8] = [
        Self::Started,
        Self::Prompt,
        Self::Tool,
        Self::NeedsUser,
        Self::TurnEnded,
        Self::Interrupted,
        Self::Ended,
        Self::Compacted,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Prompt => "prompt",
            Self::Tool => "tool",
            Self::NeedsUser => "needs_user",
            Self::TurnEnded => "turn_ended",
            Self::Interrupted => "interrupted",
            Self::Ended => "ended",
            Self::Compacted => "compacted",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.name() == text)
    }
}

impl State {
    /// The state after an event. `tells_turns` says whether the agent reports
    /// the start and the end of each turn. Without both, nobody knows whether a
    /// turn runs.
    #[must_use]
    pub const fn after(self, event: Event, tells_turns: bool) -> Self {
        match (event, self) {
            (Event::Ended, _) => Self::Ended,
            (Event::NeedsUser, _) => Self::Stuck,
            _ if !tells_turns => Self::Unknown,
            // After an opening, the first message is on its way, so its turn
            // starts now.
            (Event::Prompt | Event::Tool, _)
            | (Event::Started, Self::Starting | Self::Stuck)
            | (Event::Compacted, Self::Stuck) => Self::Working,
            (Event::TurnEnded | Event::Interrupted, _)
            | (Event::Started, Self::Ended | Self::Unknown) => Self::Idle,
            // The agent can report these in the middle of a turn too.
            (Event::Started | Event::Compacted, state) => state,
        }
    }
}

/// The session that a caller wants to open.
#[derive(Clone, Debug)]
pub struct Wanted<'a> {
    pub rank: Rank,
    pub superior: &'a Superior,
    pub dir: &'a PathBuf,
    pub project: Option<&'a PathBuf>,
    pub scope: Option<&'a str>,
    /// The name that the scope of a helper gives.
    pub name_of_the_scope: Option<&'a SessionName>,
    /// Whether the user calls, and not a session.
    pub by_the_user: bool,
    /// Whether the caller named the superior.
    pub names_the_superior: bool,
}

impl Session {
    pub fn is_live(&self) -> bool {
        self.state != State::Ended
    }

    /// Whether the record names this process: the agent, or the process that became it.
    pub fn has_the_process(&self, id: ProcessId) -> bool {
        self.process == Some(id) || self.first == Some(id)
    }

    /// Whether the user works with this session: with each one that leads or helps, and
    /// with each session directly under the user.
    pub const fn is_with_the_user(&self) -> bool {
        matches!(self.superior, Superior::User)
            || matches!(
                self.rank,
                Rank::General | Rank::Colonel | Rank::Captain | Rank::Aide
            )
    }

    /// Whether the user sees a menu of this session: of the general, of its aides and
    /// its colonels, and of each session directly under the user.
    pub fn shows_its_menus(&self, sessions: &[Self]) -> bool {
        match &self.superior {
            Superior::User => true,
            Superior::Session(id) => {
                let superior = sessions.iter().find(|session| session.id == *id);
                self.rank == Rank::General
                    || matches!(self.rank, Rank::Aide | Rank::Colonel)
                        && superior.is_some_and(|superior| superior.rank == Rank::General)
            }
        }
    }

    fn fits(&self, wanted: &Wanted<'_>, sessions: &[Self]) -> bool {
        if !self.is_live() || self.is_given_up || self.rank != wanted.rank {
            return false;
        }
        let has_the_superior = self.superior == *wanted.superior;
        match self.rank {
            // Only one runs at a time, also after a change of its folder.
            Rank::General => true,
            Rank::Aide | Rank::Colonel => {
                let scopes = [self.scope.as_deref(), wanted.scope];
                let [own, asked] = scopes.map(|scope| scope.map(str::to_lowercase));
                has_the_superior && own == asked
                    || wanted.by_the_user && wanted.name_of_the_scope == Some(&self.name)
            }
            Rank::Worker | Rank::Lieutenant if wanted.by_the_user => {
                self.project.as_ref() == wanted.project
            }
            Rank::Captain if wanted.by_the_user && wanted.names_the_superior => {
                self.project.as_ref() == wanted.project
                    && (has_the_superior || self.shares_its_top_with(wanted.superior, sessions))
            }
            _ => {
                has_the_superior
                    && self.dir == *wanted.dir
                    && (wanted.by_the_user || self.state == State::Idle)
            }
        }
    }

    /// Whether this session and another one have the same top. Under the user, each
    /// one is the top of a chain of its own.
    fn shares_its_top_with(&self, other: &Superior, sessions: &[Self]) -> bool {
        let Superior::Session(id) = other else {
            return false;
        };
        let other = sessions.iter().find(|session| session.id == *id);
        let top = |session| &top_of_the_chain(sessions, session).id;
        other.is_some_and(|other| top(other) == top(self))
    }
}

/// The live session that can take the order in place of a new one. One in the
/// folder comes first, then an idle one, and then the one that started first. A
/// superior that the user names comes before all of these.
pub fn fitting<'a>(sessions: &'a [Session], wanted: &Wanted<'_>) -> Option<&'a Session> {
    sessions
        .iter()
        .filter(|session| session.fits(wanted, sessions))
        .min_by_key(|session| {
            (
                wanted.names_the_superior && session.superior != *wanted.superior,
                session.dir != *wanted.dir,
                session.state != State::Idle,
                &session.id,
            )
        })
}

/// The live captains of a project, for a new one below a superior.
#[derive(Debug, Default)]
pub struct Captains<'a> {
    /// The one in the chain of the new captain.
    pub in_the_chain: Option<&'a Session>,
    pub in_other_chains: Vec<&'a Session>,
}

/// Find the captains of a project. Under the user, a new captain is the top of a
/// chain of its own.
pub fn captains<'a>(
    sessions: &'a [Session],
    project: &Path,
    superior: Option<&Session>,
) -> Captains<'a> {
    let top = superior.map(|superior| &top_of_the_chain(sessions, superior).id);
    let live = sessions.iter().filter(|session| {
        session.rank == Rank::Captain
            && session.is_live()
            && session.project.as_deref() == Some(project)
    });
    let (own, in_other_chains): (Vec<_>, Vec<_>) =
        live.partition(|session| Some(&top_of_the_chain(sessions, session).id) == top);
    Captains {
        in_the_chain: own.first().copied(),
        in_other_chains,
    }
}

/// The session directly under the user at the top of the chain of a session.
pub fn top_of_the_chain<'a>(sessions: &'a [Session], session: &'a Session) -> &'a Session {
    let mut top = session;
    // A damaged record can close a circle, so the way has an end.
    for _ in 0..sessions.len() {
        let Superior::Session(id) = &top.superior else {
            break;
        };
        let Some(above) = sessions.iter().find(|one| one.id == *id) else {
            break;
        };
        top = above;
    }
    top
}

/// Whether a session stands under another one, at any depth.
pub fn is_below(sessions: &[Session], session: &Session, above: &SessionId) -> bool {
    let mut one = session;
    // A damaged record can close a circle, so the way has an end.
    for _ in 0..sessions.len() {
        let Superior::Session(id) = &one.superior else {
            return false;
        };
        if id == above {
            return true;
        }
        let Some(next) = sessions.iter().find(|one| one.id == *id) else {
            return false;
        };
        one = next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, rank: Rank, superior: Superior, dir: &str) -> Session {
        Session {
            id: SessionId(id.to_owned()),
            name: SessionName::parse(&format!("s-{id}")).unwrap(),
            rank,
            superior,
            agent: "robin".to_owned(),
            profile: "robin".to_owned(),
            state: State::Idle,
            dir: dir.into(),
            project: Some("/shop".into()),
            scope: None,
            generation: 1,
            conversation: None,
            conversations: Vec::new(),
            stray: None,
            tab: None,
            has_events: false,
            process: None,
            wait: None,
            draft: None,
            instructions: Instructions::default(),
            desktop: None,
            first: None,
            is_given_up: false,
        }
    }

    // VERIFIES questions:menus-only-where-the-user-works
    #[test]
    fn a_menu_opens_only_at_the_top_and_at_its_helpers() {
        let sessions = [
            session("1", Rank::General, Superior::User, "/home"),
            session("2", Rank::Captain, under("1"), "/shop"),
            session("3", Rank::Aide, under("1"), "/home"),
            session("4", Rank::Colonel, under("1"), "/home"),
            session("5", Rank::Aide, under("2"), "/shop"),
            session("6", Rank::Worker, under("1"), "/shop"),
            session("7", Rank::Worker, Superior::User, "/shop"),
            session("8", Rank::Aide, under("0"), "/shop"),
        ];
        let menus = sessions.iter().filter(|one| one.shows_its_menus(&sessions));
        let ids: Vec<&str> = menus.map(|one| one.id.0.as_str()).collect();
        assert_eq!(ids, ["1", "3", "4", "7"]);
    }

    // VERIFIES questions:reminder-is-short
    #[test]
    fn the_user_works_with_each_one_that_leads_or_helps() {
        let sessions = [
            session("1", Rank::General, Superior::User, "/home"),
            session("2", Rank::Captain, under("1"), "/shop"),
            session("3", Rank::Colonel, under("1"), "/home"),
            session("4", Rank::Aide, under("2"), "/shop"),
            session("5", Rank::Lieutenant, under("2"), "/shop"),
            session("6", Rank::Worker, under("2"), "/shop"),
            session("7", Rank::Lieutenant, Superior::User, "/shop"),
            session("8", Rank::Worker, Superior::User, "/shop"),
        ];
        let with_the_user = sessions.iter().filter(|one| one.is_with_the_user());
        let ids: Vec<&str> = with_the_user.map(|one| one.id.0.as_str()).collect();
        assert_eq!(ids, ["1", "2", "3", "4", "7", "8"]);
    }

    // VERIFIES questions:reminder-is-short
    #[test]
    fn a_session_is_below_each_one_on_its_way_up() {
        let sessions = [
            session("1", Rank::Captain, Superior::User, "/shop"),
            session("2", Rank::Lieutenant, under("1"), "/shop"),
            session("3", Rank::Worker, under("2"), "/shop"),
            session("4", Rank::Worker, under("0"), "/shop"),
            session("5", Rank::Worker, under("6"), "/shop"),
            session("6", Rank::Lieutenant, under("5"), "/shop"),
        ];
        let below = |above: &str| -> Vec<&str> {
            let above = SessionId(above.to_owned());
            let below = sessions
                .iter()
                .filter(|one| is_below(&sessions, one, &above));
            below.map(|one| one.id.0.as_str()).collect()
        };
        assert_eq!(below("1"), ["2", "3"]);
        assert_eq!(below("2"), ["3"]);
        assert_eq!(below("3"), [] as [&str; 0]);
    }

    // VERIFIES sessions:list-shows-the-real-state
    #[test]
    fn a_process_with_the_id_of_an_earlier_one_is_another_one() {
        let process = |pid, started| ProcessId { pid, started };
        let mut session = session("1", Rank::Worker, Superior::User, "/shop");
        assert!(!session.has_the_process(process(7, 100)));
        session.first = Some(process(7, 100));
        session.process = Some(process(8, 200));
        for (one, is_own) in [
            (process(7, 100), true),
            (process(8, 200), true),
            (process(7, 300), false),
            (process(8, 300), false),
        ] {
            assert_eq!(session.has_the_process(one), is_own, "{one:?}");
        }
    }

    fn under(id: &str) -> Superior {
        Superior::Session(SessionId(id.to_owned()))
    }

    /// The id of the session that fits.
    fn fit(sessions: &[Session], rank: Rank, superior: Option<&str>, dir: &str) -> Option<String> {
        let own = superior.map_or(Superior::User, under);
        let wanted = Wanted {
            rank,
            superior: &own,
            dir: &dir.into(),
            project: Some(&"/shop".into()),
            scope: Some("login"),
            name_of_the_scope: None,
            by_the_user: superior.is_none(),
            names_the_superior: false,
        };
        fitting(sessions, &wanted).map(|session| session.id.0.clone())
    }

    #[test]
    fn a_session_gets_only_an_idle_one_of_its_own_in_the_folder() {
        let all = [session("1", Rank::Worker, under("0"), "/shop@a")];
        assert_eq!(
            fit(&all, Rank::Worker, Some("0"), "/shop@a").as_deref(),
            Some("1")
        );
        assert_eq!(fit(&all, Rank::Worker, Some("0"), "/shop"), None);
        assert_eq!(fit(&all, Rank::Worker, Some("9"), "/shop@a"), None);
        assert_eq!(fit(&all, Rank::Lieutenant, Some("0"), "/shop@a"), None);
        for state in [
            State::Starting,
            State::Working,
            State::Stuck,
            State::Ended,
            State::Unknown,
        ] {
            let mut all = all.clone();
            all[0].state = state;
            assert_eq!(fit(&all, Rank::Worker, Some("0"), "/shop@a"), None);
        }
    }

    #[test]
    fn the_user_gets_each_worker_of_the_project() {
        let mut all = [
            session("3", Rank::Worker, under("0"), "/shop@b"),
            session("2", Rank::Worker, under("0"), "/shop@a"),
            session("1", Rank::Worker, Superior::User, "/shop@a"),
        ];
        let worker = |all: &[Session], dir: &str| fit(all, Rank::Worker, None, dir);
        assert_eq!(worker(&all, "/shop").as_deref(), Some("1"));
        assert_eq!(worker(&all, "/shop@b").as_deref(), Some("3"));
        all[2].state = State::Working;
        assert_eq!(worker(&all, "/shop").as_deref(), Some("2"));
        all[0].state = State::Working;
        assert_eq!(worker(&all, "/shop@b").as_deref(), Some("3"));
        for one in &mut all {
            one.project = Some("/blog".into());
        }
        assert_eq!(worker(&all, "/shop"), None);
    }

    /// The id of the session that fits for a user who names a superior.
    fn fit_for_the_user(
        sessions: &[Session],
        rank: Rank,
        superior: &Superior,
        dir: &str,
    ) -> Option<String> {
        let wanted = Wanted {
            rank,
            superior,
            dir: &dir.into(),
            project: Some(&"/shop".into()),
            scope: None,
            name_of_the_scope: None,
            by_the_user: true,
            names_the_superior: true,
        };
        fitting(sessions, &wanted).map(|session| session.id.0.clone())
    }

    // VERIFIES sessions:fitting-session-is-reused
    #[test]
    fn a_worker_fits_with_each_superior_and_the_named_one_first() {
        let all = [
            session("1", Rank::Worker, under("0"), "/shop"),
            session("2", Rank::Worker, Superior::User, "/shop"),
            session("3", Rank::Lieutenant, Superior::User, "/shop@a"),
        ];
        let fits =
            |rank, superior: &Superior, dir: &str| fit_for_the_user(&all, rank, superior, dir);
        let worker = Rank::Worker;
        assert_eq!(fits(worker, &Superior::User, "/shop").as_deref(), Some("2"));
        assert_eq!(fits(worker, &under("0"), "/shop@a").as_deref(), Some("1"));
        assert_eq!(fits(worker, &under("9"), "/shop").as_deref(), Some("1"));
        let lieutenant = fits(Rank::Lieutenant, &under("9"), "/shop");
        assert_eq!(lieutenant.as_deref(), Some("3"));
    }

    // VERIFIES sessions:fitting-session-is-reused
    #[test]
    fn a_captain_fits_below_the_same_top() {
        let mut all = [
            session("1", Rank::General, Superior::User, "/home"),
            session("2", Rank::Colonel, under("1"), "/home"),
            session("3", Rank::Colonel, under("1"), "/home"),
            session("4", Rank::Captain, under("2"), "/shop"),
            session("5", Rank::Captain, Superior::User, "/shop"),
        ];
        let captain = |all: &[Session], superior: &Superior| {
            fit_for_the_user(all, Rank::Captain, superior, "/shop")
        };
        for id in ["1", "2", "3"] {
            assert_eq!(captain(&all, &under(id)).as_deref(), Some("4"), "{id}");
        }
        assert_eq!(captain(&all, &Superior::User).as_deref(), Some("5"));
        // The captain of another chain never takes the place.
        all[3].project = Some("/blog".into());
        assert_eq!(captain(&all, &under("1")), None);
    }

    // VERIFIES chain:one-captain-per-project
    #[test]
    fn a_project_has_one_captain_in_each_chain() {
        let mut all = vec![
            session("1", Rank::General, Superior::User, "/home"),
            session("2", Rank::Colonel, under("1"), "/home"),
            session("3", Rank::Captain, under("2"), "/shop"),
            session("4", Rank::Captain, Superior::User, "/shop"),
        ];
        let ids = |all: &[Session], superior: Option<usize>| {
            let found = captains(all, Path::new("/shop"), superior.map(|one| &all[one]));
            let others = found.in_other_chains.iter();
            let others: String = others.map(|one| one.id.0.as_str()).collect();
            (found.in_the_chain.map(|one| one.id.0.clone()), others)
        };
        // The colonel stands in the chain of the general too.
        for superior in [0, 1] {
            let expected = (Some("3".to_owned()), "4".to_owned());
            assert_eq!(ids(&all, Some(superior)), expected);
        }
        assert_eq!(ids(&all, None), (None, "34".to_owned()));
        // One that ended leads nothing, and another project does not count.
        all[2].state = State::Ended;
        all[3].project = Some("/blog".into());
        assert_eq!(ids(&all, Some(0)), (None, String::new()));
    }

    #[test]
    fn a_captain_of_another_superior_does_not_fit_for_the_user() {
        let all = [session("1", Rank::Captain, under("0"), "/shop")];
        assert_eq!(fit(&all, Rank::Captain, None, "/shop"), None);
        let all = [session("1", Rank::Captain, Superior::User, "/shop")];
        assert_eq!(
            fit(&all, Rank::Captain, None, "/shop").as_deref(),
            Some("1")
        );
        assert_eq!(fit(&all, Rank::Captain, None, "/blog"), None);
    }

    // VERIFIES sessions:fitting-session-is-reused
    #[test]
    fn a_helper_fits_by_its_scope() {
        let mut aide = session("1", Rank::Aide, under("0"), "/shop");
        aide.scope = Some("LogIn".to_owned());
        aide.state = State::Working;
        assert!(fit(&[aide.clone()], Rank::Aide, Some("0"), "/x").is_some());
        assert!(fit(&[aide.clone()], Rank::Aide, Some("9"), "/x").is_none());
        aide.scope = Some("cart".to_owned());
        assert!(fit(&[aide.clone()], Rank::Aide, Some("0"), "/x").is_none());

        // The name that a scope gives counts only for the user.
        aide.name = SessionName::parse("aide-login").unwrap();
        let (superior, name) = (under("9"), aide.name.clone());
        for by_the_user in [true, false] {
            let wanted = Wanted {
                rank: Rank::Aide,
                superior: &superior,
                dir: &"/x".into(),
                project: None,
                scope: Some("login!"),
                name_of_the_scope: Some(&name),
                by_the_user,
                names_the_superior: false,
            };
            let found = fitting(std::slice::from_ref(&aide), &wanted);
            assert_eq!(found.is_some(), by_the_user);
        }
    }

    #[test]
    fn each_event_says_what_the_agent_does_now() {
        use Event::{Compacted, Ended, Interrupted, NeedsUser, Prompt, Started, Tool, TurnEnded};
        let after = |state: State, events: &[Event]| {
            let step = |state: State, event: &Event| state.after(*event, true);
            events.iter().fold(state, step)
        };
        assert_eq!(after(State::Starting, &[Started]), State::Working);
        assert_eq!(after(State::Starting, &[Started, Prompt]), State::Working);
        let turn = [Started, Prompt, TurnEnded];
        assert_eq!(after(State::Starting, &turn), State::Idle);
        assert_eq!(after(State::Working, &[Started]), State::Working);
        assert_eq!(after(State::Idle, &[Ended]), State::Ended);
        assert_eq!(after(State::Working, &[NeedsUser]), State::Stuck);
        assert_eq!(after(State::Idle, &[Tool]), State::Working);
        for event in [Started, Prompt, Tool, Compacted] {
            assert_eq!(after(State::Stuck, &[event]), State::Working, "{event:?}");
        }
        for state in [State::Working, State::Stuck] {
            for end in [TurnEnded, Interrupted] {
                assert_eq!(after(state, &[end]), State::Idle, "{state:?} {end:?}");
            }
        }
        // The user can shorten the context between two turns.
        assert_eq!(after(State::Idle, &[Compacted]), State::Idle);
        // The agent starts another conversation in the same process.
        assert_eq!(after(State::Idle, &[Ended, Started]), State::Idle);
    }

    #[test]
    fn a_state_that_the_agent_does_not_tell_is_unknown() {
        for event in [Event::Started, Event::Prompt, Event::TurnEnded] {
            assert_eq!(State::Starting.after(event, false), State::Unknown);
        }
        assert_eq!(State::Unknown.after(Event::Ended, false), State::Ended);
        assert_eq!(State::Unknown.after(Event::NeedsUser, false), State::Stuck);
        assert_eq!(State::Stuck.after(Event::Tool, false), State::Unknown);
    }

    #[test]
    fn the_top_of_a_chain_stands_under_the_user() {
        let all = [
            session("1", Rank::General, Superior::User, "/home"),
            session("2", Rank::Captain, under("1"), "/shop"),
            session("3", Rank::Worker, under("2"), "/shop"),
            session("4", Rank::Worker, under("5"), "/shop"),
            session("5", Rank::Worker, under("4"), "/shop"),
        ];
        assert_eq!(top_of_the_chain(&all, &all[2]).id, all[0].id);
        assert_eq!(top_of_the_chain(&all, &all[0]).id, all[0].id);
        // No loop holds the program.
        let _ = top_of_the_chain(&all, &all[3]);
    }

    #[test]
    fn an_id_tells_when_its_session_opened() {
        assert_eq!(SessionId("19b6".to_owned()).time(), 0x19b6);
        assert_eq!(SessionId("no-number".to_owned()).time(), 0);
    }

    #[test]
    fn a_state_has_one_name_in_each_output() {
        for state in [
            State::Starting,
            State::Working,
            State::Idle,
            State::Stuck,
            State::Ended,
            State::Unknown,
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), state.name());
        }
    }
}
