//! One soldier: what the program keeps about it, and what its events change.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::name::SoldierName;
use super::own_conversation::Stray;
use super::party::Party;
use super::process::ProcessId;
use super::rank::Rank;
use super::rule::Rule;
use super::run::{Run, States};
use super::wait::Wait;

/// The record of a soldier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Soldier {
    /// It never changes, and a later soldier has a greater one.
    pub id: SoldierId,
    pub name: SoldierName,
    pub rank: Rank,
    pub superior: Superior,
    /// The id of the agent in `agents.list`. Each new process takes the present
    /// command of this entry.
    pub agent: String,
    /// The name of the profile that says how to talk to its running agent. A change of
    /// the list counts only for the next process.
    pub profile: String,
    /// What its present process does.
    pub run: Run,
    /// The folder where the soldier works.
    pub dir: PathBuf,
    /// The root of the project. A soldier with the home of the general has none.
    pub project: Option<PathBuf>,
    pub scope: Option<String>,
    pub generation: u32,
    /// The id of the conversation, once the agent told it.
    pub conversation: Option<String>,
    /// The id of each conversation that it had, with the present one. No other soldier
    /// has one of them.
    pub conversations: Vec<String>,
    /// The one of its agent now, where that is not an own one.
    pub stray: Option<Stray>,
    /// The tab, where the soldier runs in one.
    pub tab: Option<Tab>,
    /// The process of the agent that sent its last event.
    pub process: Option<ProcessId>,
    /// The process of its tab, which asked the service before it became the agent, or the
    /// one of the caller in a terminal of the user.
    pub first: Option<ProcessId>,
    /// Why it waits for the user, in the state `stuck`.
    pub wait: Option<Wait>,
    /// What its agent got last.
    pub instructions: Instructions,
    /// The desktop that the user asked for. A later start in a tab takes it.
    pub desktop: Option<String>,
    /// Whether its opening failed, and only its process still has to end.
    pub is_given_up: bool,
    /// The time of its last event that reached no service, once the service read of it.
    pub last_missed: Option<String>,
    /// The last line of each file that counted with this time and is still there.
    #[serde(default)]
    pub missed_up_to: BTreeMap<u64, u64>,
    /// The time of the last event of it that arrived, or of the last clear answer of its
    /// agent about its state.
    pub last_heard: Option<String>,
}

/// What an agent got last. Whoever gives it a new brief or new rules changes them
/// here too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instructions {
    /// The last brief, or `None` where the user gives the order.
    pub order: Option<KeptBrief>,
    pub rules: Vec<Rule>,
}

/// A brief as its soldier got it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptBrief {
    pub text: String,
    pub author: Party,
    /// Whether the author was the direct superior of the soldier then.
    pub is_from_the_superior: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SoldierId(pub String);

impl SoldierId {
    /// When the soldier opened, in milliseconds after the start of 1970.
    pub fn time(&self) -> u64 {
        u64::from_str_radix(&self.0, 16).unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Superior {
    User,
    Soldier(SoldierId),
}

/// The place of a tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// The name of the terminal profile.
    pub terminal: String,
    pub session: String,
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

/// The soldier that a caller wants to open.
#[derive(Clone, Debug)]
pub struct Wanted<'a> {
    pub rank: Rank,
    pub superior: &'a Superior,
    pub dir: &'a PathBuf,
    pub project: Option<&'a PathBuf>,
    pub scope: Option<&'a str>,
    /// The name that the scope of a helper gives.
    pub name_of_the_scope: Option<&'a SoldierName>,
    /// Whether the user calls, and not a soldier.
    pub by_the_user: bool,
    /// Whether the caller named the superior.
    pub names_the_superior: bool,
}

/// The latest failed events of a soldier that one look found.
#[derive(Clone, Debug, Default)]
pub struct Missed {
    at: String,
    /// The last line with this time in each file.
    lines: BTreeMap<u64, u64>,
    /// The last line of each file now.
    ends: BTreeMap<u64, u64>,
    /// The files that go away with this look. A new file can get the number of such a one.
    leaves: BTreeSet<u64>,
}

/// Where the line of a failure stands.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// The number of the file in its file system.
    pub file: u64,
    /// A later line has a higher number.
    pub line: u64,
    /// The last line of the file now.
    pub end: u64,
    /// Whether the file goes away with this look.
    pub leaves: bool,
}

impl Missed {
    /// Add an event that failed at this time.
    pub fn add(&mut self, at: &str, place: Place) {
        if *at < *self.at {
            return;
        }
        if *at > *self.at {
            at.clone_into(&mut self.at);
            self.lines.clear();
        }
        let last = self.lines.entry(place.file).or_default();
        *last = place.line.max(*last);
        self.ends.insert(place.file, place.end);
        if place.leaves {
            self.leaves.insert(place.file);
        }
    }
}

impl Soldier {
    /// What the soldier does now.
    pub fn states(&self) -> States {
        // A failed opening ends only with its process.
        if self.is_given_up {
            return States {
                shown: State::Starting,
                by_event: State::Starting,
            };
        }
        let is_at_a_prompt = self.wait.as_ref().is_some_and(Wait::is_at_a_prompt);
        self.run.states(is_at_a_prompt)
    }

    /// Take the lines of events that reached no service. All times are in UTC and in whole
    /// seconds, and `now` orders nothing that a clock ahead of it wrote.
    pub fn miss(&mut self, missed: &Missed, now: &str) {
        let known = |time: &Option<String>| time.clone().filter(|time| **time <= *now);
        let counted = known(&self.last_missed);
        if counted.as_ref().is_some_and(|counted| missed.at < *counted) {
            return;
        }
        let is_later = counted.is_none_or(|counted| missed.at > counted);
        if is_later {
            self.missed_up_to.clear();
        }
        // The program can read the same line again, and what came after the first look at
        // it gave the state.
        let mut has_a_new_one = false;
        for (file, line) in &missed.lines {
            // A file that ends before that line began again.
            let is_there = |last: &&u64| missed.ends.get(file).is_some_and(|end| *last <= end);
            let last = self.missed_up_to.get(file).filter(is_there);
            has_a_new_one |= last.is_none_or(|last| line > last);
            if missed.leaves.contains(file) {
                self.missed_up_to.remove(file);
            } else if last.is_none_or(|last| line > last) {
                self.missed_up_to.insert(*file, *line);
            }
        }
        if !has_a_new_one {
            return;
        }
        // In the same second, nobody knows the order.
        self.run.is_old |= known(&self.last_heard).is_none_or(|heard| missed.at >= heard);
        self.last_missed = Some(missed.at.clone());
    }

    /// The state by the last event that arrived, for each rule.
    pub fn state(&self) -> State {
        self.states().by_event
    }

    pub fn is_live(&self) -> bool {
        self.state() != State::Ended
    }

    /// Whether the record names this process: the agent, or the process that became it.
    pub fn has_the_process(&self, id: ProcessId) -> bool {
        self.process == Some(id) || self.first == Some(id)
    }

    /// Whether the user works with this soldier: with each one that leads or helps, and
    /// with each soldier directly under the user.
    pub const fn is_with_the_user(&self) -> bool {
        matches!(self.superior, Superior::User)
            || matches!(
                self.rank,
                Rank::General | Rank::Colonel | Rank::Captain | Rank::Aide
            )
    }

    /// Whether the user sees a menu of this soldier: of the general, of its aides and
    /// its colonels, and of each soldier directly under the user.
    pub fn shows_its_menus(&self, soldiers: &[Self]) -> bool {
        match &self.superior {
            Superior::User => true,
            Superior::Soldier(id) => {
                let superior = soldiers.iter().find(|soldier| soldier.id == *id);
                self.rank == Rank::General
                    || matches!(self.rank, Rank::Aide | Rank::Colonel)
                        && superior.is_some_and(|superior| superior.rank == Rank::General)
            }
        }
    }

    fn fits(&self, wanted: &Wanted<'_>, soldiers: &[Self]) -> bool {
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
                    && (has_the_superior || self.shares_its_top_with(wanted.superior, soldiers))
            }
            _ => {
                has_the_superior
                    && self.dir == *wanted.dir
                    && (wanted.by_the_user || self.state() == State::Idle)
            }
        }
    }

    /// Whether this soldier and another one have the same top. Under the user, each
    /// one is the top of a chain of its own.
    fn shares_its_top_with(&self, other: &Superior, soldiers: &[Self]) -> bool {
        let Superior::Soldier(id) = other else {
            return false;
        };
        let other = soldiers.iter().find(|soldier| soldier.id == *id);
        let top = |soldier| &top_of_the_chain(soldiers, soldier).id;
        other.is_some_and(|other| top(other) == top(self))
    }
}

/// The live soldier that can take the order in place of a new one. One in the
/// folder comes first, then an idle one, and then the one that started first. A
/// superior that the user names comes before all of these.
pub fn fitting<'a>(soldiers: &'a [Soldier], wanted: &Wanted<'_>) -> Option<&'a Soldier> {
    soldiers
        .iter()
        .filter(|soldier| soldier.fits(wanted, soldiers))
        .min_by_key(|soldier| {
            (
                wanted.names_the_superior && soldier.superior != *wanted.superior,
                soldier.dir != *wanted.dir,
                soldier.state() != State::Idle,
                &soldier.id,
            )
        })
}

/// The live captains of a project, for a new one below a superior.
#[derive(Debug, Default)]
pub struct Captains<'a> {
    /// The one in the chain of the new captain.
    pub in_the_chain: Option<&'a Soldier>,
    pub in_other_chains: Vec<&'a Soldier>,
}

/// Find the captains of a project. Under the user, a new captain is the top of a
/// chain of its own.
pub fn captains<'a>(
    soldiers: &'a [Soldier],
    project: &Path,
    superior: Option<&Soldier>,
) -> Captains<'a> {
    let top = superior.map(|superior| &top_of_the_chain(soldiers, superior).id);
    let live = soldiers.iter().filter(|soldier| {
        soldier.rank == Rank::Captain
            && soldier.is_live()
            && soldier.project.as_deref() == Some(project)
    });
    let (own, in_other_chains): (Vec<_>, Vec<_>) =
        live.partition(|soldier| Some(&top_of_the_chain(soldiers, soldier).id) == top);
    Captains {
        in_the_chain: own.first().copied(),
        in_other_chains,
    }
}

/// The soldier directly under the user at the top of the chain of a soldier.
pub fn top_of_the_chain<'a>(soldiers: &'a [Soldier], soldier: &'a Soldier) -> &'a Soldier {
    let mut top = soldier;
    // A damaged record can close a circle, so the way has an end.
    for _ in 0..soldiers.len() {
        let Superior::Soldier(id) = &top.superior else {
            break;
        };
        let Some(above) = soldiers.iter().find(|one| one.id == *id) else {
            break;
        };
        top = above;
    }
    top
}

/// Whether a soldier stands under another one, at any depth.
pub fn is_below(soldiers: &[Soldier], soldier: &Soldier, above: &SoldierId) -> bool {
    let mut one = soldier;
    // A damaged record can close a circle, so the way has an end.
    for _ in 0..soldiers.len() {
        let Superior::Soldier(id) = &one.superior else {
            return false;
        };
        if id == above {
            return true;
        }
        let Some(next) = soldiers.iter().find(|one| one.id == *id) else {
            return false;
        };
        one = next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::super::wait::WaitKind;
    use super::*;

    fn soldier(id: &str, rank: Rank, superior: Superior, dir: &str) -> Soldier {
        Soldier {
            id: SoldierId(id.to_owned()),
            name: SoldierName::parse(&format!("s-{id}")).unwrap(),
            rank,
            superior,
            agent: "robin".to_owned(),
            profile: "robin".to_owned(),
            run: Run::in_the_state(State::Idle),
            dir: dir.into(),
            project: Some("/shop".into()),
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
            missed_up_to: BTreeMap::new(),
            last_heard: None,
        }
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_missed_event_counts_once_and_only_after_the_last_word() {
        const NOW: &str = "2026-01-01T00:00:50Z";
        let time = |second: u32| format!("2026-01-01T00:00:{second}Z");
        // The line at this second is the one that counted before, or a later one.
        let is_old = |heard: Option<u32>, missed: Option<u32>, at: u32| {
            let mut one = soldier("1", Rank::Worker, Superior::User, "/shop");
            one.last_heard = heard.map(time);
            one.last_missed = missed.map(time);
            one.missed_up_to = BTreeMap::from([(1, 5)]);
            one.miss(&line_at(&time(at), 5, false), NOW);
            one.run.is_old
        };
        assert!(is_old(None, None, 20));
        assert!(is_old(Some(10), None, 20));
        assert!(!is_old(Some(30), None, 20));
        // The same line again, and a later one.
        assert!(!is_old(Some(10), Some(20), 20));
        assert!(is_old(Some(10), Some(20), 21));
        // The clock was ahead.
        assert!(is_old(Some(59), Some(59), 20));
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_word_in_the_second_of_a_missed_event_counts_only_after_the_look() {
        const SECOND: &str = "2026-01-01T00:00:20Z";
        let by_an_event = |one: &mut Soldier| one.run.take(Event::Tool);
        let by_an_answer = |one: &mut Soldier| one.run.end_a_wait();
        for word in [by_an_event as fn(&mut Soldier), by_an_answer] {
            let mut one = soldier("1", Rank::Worker, Superior::User, "/shop");
            let tell = |one: &mut Soldier| {
                word(one);
                one.last_heard = Some(SECOND.to_owned());
            };
            tell(&mut one);
            one.miss(&line_at(SECOND, 1, false), SECOND);
            assert_eq!(one.states().shown, State::Unknown);
            tell(&mut one);
            assert_eq!(one.states().shown, State::Working);
            // A later look and a new start read the same line again.
            let kept = serde_json::to_string(&one).unwrap();
            let mut one: Soldier = serde_json::from_str(&kept).unwrap();
            one.miss(&line_at(SECOND, 1, false), "2026-01-01T00:00:50Z");
            assert_eq!(one.states().shown, State::Working);
        }
    }

    /// A look that finds one line of the file 1.
    fn line_at(time: &str, line: u64, leaves: bool) -> Missed {
        let mut missed = Missed::default();
        let file = 1;
        let end = line;
        let place = Place {
            file,
            line,
            end,
            leaves,
        };
        missed.add(time, place);
        missed
    }

    /// A failure, its find, an event, and a second failure with its find, all in one second.
    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_new_line_of_the_same_second_counts_too() {
        const SECOND: &str = "2026-01-01T00:00:20Z";
        // The second line follows in the same file, or it is the first one of a new file
        // that got the number of the last one, or the file began again and is shorter.
        for (leaves, first, second) in [(false, 1, 2), (true, 1, 1), (false, 9, 4)] {
            let mut one = soldier("1", Rank::Worker, Superior::User, "/shop");
            one.miss(&line_at(SECOND, first, leaves), SECOND);
            one.run.take(Event::Tool);
            one.last_heard = Some(SECOND.to_owned());
            assert_eq!(one.states().shown, State::Working);
            one.miss(&line_at(SECOND, second, leaves), SECOND);
            assert_eq!(one.states().shown, State::Unknown, "{first} {second}");
        }
    }

    // VERIFIES questions:menus-only-where-the-user-works
    #[test]
    fn a_menu_opens_only_at_the_top_and_at_its_helpers() {
        let soldiers = [
            soldier("1", Rank::General, Superior::User, "/home"),
            soldier("2", Rank::Captain, under("1"), "/shop"),
            soldier("3", Rank::Aide, under("1"), "/home"),
            soldier("4", Rank::Colonel, under("1"), "/home"),
            soldier("5", Rank::Aide, under("2"), "/shop"),
            soldier("6", Rank::Worker, under("1"), "/shop"),
            soldier("7", Rank::Worker, Superior::User, "/shop"),
            soldier("8", Rank::Aide, under("0"), "/shop"),
        ];
        let menus = soldiers.iter().filter(|one| one.shows_its_menus(&soldiers));
        let ids: Vec<&str> = menus.map(|one| one.id.0.as_str()).collect();
        assert_eq!(ids, ["1", "3", "4", "7"]);
    }

    // VERIFIES questions:reminder-is-short
    #[test]
    fn the_user_works_with_each_one_that_leads_or_helps() {
        let soldiers = [
            soldier("1", Rank::General, Superior::User, "/home"),
            soldier("2", Rank::Captain, under("1"), "/shop"),
            soldier("3", Rank::Colonel, under("1"), "/home"),
            soldier("4", Rank::Aide, under("2"), "/shop"),
            soldier("5", Rank::Lieutenant, under("2"), "/shop"),
            soldier("6", Rank::Worker, under("2"), "/shop"),
            soldier("7", Rank::Lieutenant, Superior::User, "/shop"),
            soldier("8", Rank::Worker, Superior::User, "/shop"),
        ];
        let with_the_user = soldiers.iter().filter(|one| one.is_with_the_user());
        let ids: Vec<&str> = with_the_user.map(|one| one.id.0.as_str()).collect();
        assert_eq!(ids, ["1", "2", "3", "4", "7", "8"]);
    }

    // VERIFIES questions:reminder-is-short
    #[test]
    fn a_soldier_is_below_each_one_on_its_way_up() {
        let soldiers = [
            soldier("1", Rank::Captain, Superior::User, "/shop"),
            soldier("2", Rank::Lieutenant, under("1"), "/shop"),
            soldier("3", Rank::Worker, under("2"), "/shop"),
            soldier("4", Rank::Worker, under("0"), "/shop"),
            soldier("5", Rank::Worker, under("6"), "/shop"),
            soldier("6", Rank::Lieutenant, under("5"), "/shop"),
        ];
        let below = |above: &str| -> Vec<&str> {
            let above = SoldierId(above.to_owned());
            let below = soldiers
                .iter()
                .filter(|one| is_below(&soldiers, one, &above));
            below.map(|one| one.id.0.as_str()).collect()
        };
        assert_eq!(below("1"), ["2", "3"]);
        assert_eq!(below("2"), ["3"]);
        assert_eq!(below("3"), [] as [&str; 0]);
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_process_with_the_id_of_an_earlier_one_is_another_one() {
        let process = |pid, started| ProcessId { pid, started };
        let mut soldier = soldier("1", Rank::Worker, Superior::User, "/shop");
        assert!(!soldier.has_the_process(process(7, 100)));
        soldier.first = Some(process(7, 100));
        soldier.process = Some(process(8, 200));
        for (one, is_own) in [
            (process(7, 100), true),
            (process(8, 200), true),
            (process(7, 300), false),
            (process(8, 300), false),
        ] {
            assert_eq!(soldier.has_the_process(one), is_own, "{one:?}");
        }
    }

    fn under(id: &str) -> Superior {
        Superior::Soldier(SoldierId(id.to_owned()))
    }

    /// The id of the soldier that fits.
    fn fit(soldiers: &[Soldier], rank: Rank, superior: Option<&str>, dir: &str) -> Option<String> {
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
        fitting(soldiers, &wanted).map(|soldier| soldier.id.0.clone())
    }

    #[test]
    fn a_soldier_gets_only_an_idle_one_of_its_own_in_the_folder() {
        let all = [soldier("1", Rank::Worker, under("0"), "/shop@a")];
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
            State::Ended,
            State::Unknown,
        ] {
            let mut all = all.clone();
            all[0].run = Run::in_the_state(state);
            assert_eq!(fit(&all, Rank::Worker, Some("0"), "/shop@a"), None);
        }
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn only_a_wait_that_the_agent_reports_makes_a_soldier_stuck() {
        let mut soldier = soldier("1", Rank::Worker, under("0"), "/shop");
        let wait = |kind| Wait {
            number: Some(1),
            kind,
            since: String::new(),
            process: None,
        };
        soldier.wait = Some(wait(WaitKind::Permission));
        assert_eq!(soldier.state(), State::Stuck);
        soldier.wait = Some(wait(WaitKind::Events));
        assert_eq!(soldier.state(), State::Idle);
        soldier.is_given_up = true;
        assert_eq!(soldier.state(), State::Starting);
    }

    #[test]
    fn the_user_gets_each_worker_of_the_project() {
        let mut all = [
            soldier("3", Rank::Worker, under("0"), "/shop@b"),
            soldier("2", Rank::Worker, under("0"), "/shop@a"),
            soldier("1", Rank::Worker, Superior::User, "/shop@a"),
        ];
        let worker = |all: &[Soldier], dir: &str| fit(all, Rank::Worker, None, dir);
        assert_eq!(worker(&all, "/shop").as_deref(), Some("1"));
        assert_eq!(worker(&all, "/shop@b").as_deref(), Some("3"));
        all[2].run = Run::in_the_state(State::Working);
        assert_eq!(worker(&all, "/shop").as_deref(), Some("2"));
        all[0].run = Run::in_the_state(State::Working);
        assert_eq!(worker(&all, "/shop@b").as_deref(), Some("3"));
        for one in &mut all {
            one.project = Some("/blog".into());
        }
        assert_eq!(worker(&all, "/shop"), None);
    }

    /// The id of the soldier that fits for a user who names a superior.
    fn fit_for_the_user(
        soldiers: &[Soldier],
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
        fitting(soldiers, &wanted).map(|soldier| soldier.id.0.clone())
    }

    // VERIFIES soldiers:fitting-soldier-is-reused
    #[test]
    fn a_worker_fits_with_each_superior_and_the_named_one_first() {
        let all = [
            soldier("1", Rank::Worker, under("0"), "/shop"),
            soldier("2", Rank::Worker, Superior::User, "/shop"),
            soldier("3", Rank::Lieutenant, Superior::User, "/shop@a"),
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

    // VERIFIES soldiers:fitting-soldier-is-reused
    #[test]
    fn a_captain_fits_below_the_same_top() {
        let mut all = [
            soldier("1", Rank::General, Superior::User, "/home"),
            soldier("2", Rank::Colonel, under("1"), "/home"),
            soldier("3", Rank::Colonel, under("1"), "/home"),
            soldier("4", Rank::Captain, under("2"), "/shop"),
            soldier("5", Rank::Captain, Superior::User, "/shop"),
        ];
        let captain = |all: &[Soldier], superior: &Superior| {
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
            soldier("1", Rank::General, Superior::User, "/home"),
            soldier("2", Rank::Colonel, under("1"), "/home"),
            soldier("3", Rank::Captain, under("2"), "/shop"),
            soldier("4", Rank::Captain, Superior::User, "/shop"),
        ];
        let ids = |all: &[Soldier], superior: Option<usize>| {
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
        all[2].run = Run::in_the_state(State::Ended);
        all[3].project = Some("/blog".into());
        assert_eq!(ids(&all, Some(0)), (None, String::new()));
    }

    #[test]
    fn a_captain_of_another_superior_does_not_fit_for_the_user() {
        let all = [soldier("1", Rank::Captain, under("0"), "/shop")];
        assert_eq!(fit(&all, Rank::Captain, None, "/shop"), None);
        let all = [soldier("1", Rank::Captain, Superior::User, "/shop")];
        assert_eq!(
            fit(&all, Rank::Captain, None, "/shop").as_deref(),
            Some("1")
        );
        assert_eq!(fit(&all, Rank::Captain, None, "/blog"), None);
    }

    // VERIFIES soldiers:fitting-soldier-is-reused
    #[test]
    fn a_helper_fits_by_its_scope() {
        let mut aide = soldier("1", Rank::Aide, under("0"), "/shop");
        aide.scope = Some("LogIn".to_owned());
        aide.run = Run::in_the_state(State::Working);
        assert!(fit(&[aide.clone()], Rank::Aide, Some("0"), "/x").is_some());
        assert!(fit(&[aide.clone()], Rank::Aide, Some("9"), "/x").is_none());
        aide.scope = Some("cart".to_owned());
        assert!(fit(&[aide.clone()], Rank::Aide, Some("0"), "/x").is_none());

        // The name that a scope gives counts only for the user.
        aide.name = SoldierName::parse("aide-login").unwrap();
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
    fn the_top_of_a_chain_stands_under_the_user() {
        let all = [
            soldier("1", Rank::General, Superior::User, "/home"),
            soldier("2", Rank::Captain, under("1"), "/shop"),
            soldier("3", Rank::Worker, under("2"), "/shop"),
            soldier("4", Rank::Worker, under("5"), "/shop"),
            soldier("5", Rank::Worker, under("4"), "/shop"),
        ];
        assert_eq!(top_of_the_chain(&all, &all[2]).id, all[0].id);
        assert_eq!(top_of_the_chain(&all, &all[0]).id, all[0].id);
        // No loop holds the program.
        let _ = top_of_the_chain(&all, &all[3]);
    }

    #[test]
    fn an_id_tells_when_its_soldier_opened() {
        assert_eq!(SoldierId("19b6".to_owned()).time(), 0x19b6);
        assert_eq!(SoldierId("no-number".to_owned()).time(), 0);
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
