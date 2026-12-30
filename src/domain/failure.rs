//! A failure of a command that nobody reads on a screen: its line in the log, and its
//! item.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::session::SessionId;
use super::text::{in_a_shell, visible};

/// The start of each command that the settings of an agent run.
pub const EVENT: &str = "agents-army event";
const WAIT: &str = "agents-army message wait";

/// The most characters of a command or of an error that a line keeps.
const LONGEST: usize = 2000;

/// What a line says after its time.
const COUNTED: &str = "failed";
const ALONE: &str = "failed-with-no-service";
const NOT_KEPT: &str = "failed-and-not-kept";

/// Who took the failure of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The service did.
    ByTheService,
    /// The command wrote the line itself, because no service took it.
    ByNobody,
    /// The service did, and its list of failures is damaged. So the item goes away with
    /// the service.
    NotKept,
}

impl Taken {
    const ALL: [Self; 3] = [Self::ByTheService, Self::ByNobody, Self::NotKept];

    const fn mark(self) -> &'static str {
        match self {
            Self::ByTheService => COUNTED,
            Self::ByNobody => ALONE,
            Self::NotKept => NOT_KEPT,
        }
    }
}

/// One line, whose parts stand between tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// In UTC and in whole seconds.
    pub at: String,
    pub taken: Taken,
    pub caller: String,
    pub command: String,
    /// The cause.
    pub error: String,
}

impl Line {
    pub fn written(&self) -> String {
        let parts = [
            &self.at,
            self.taken.mark(),
            &self.caller,
            &self.command,
            &self.error,
        ];
        parts.map(visible).join("\t") + "\n"
    }

    /// Read a line with no line end, or `None` where it has another form.
    pub fn parse(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.split('\t').collect();
        let [at, mark, caller, command, error] = parts[..] else {
            return None;
        };
        let taken = Taken::ALL.into_iter().find(|taken| taken.mark() == mark)?;
        Some(Self {
            at: at.to_owned(),
            taken,
            caller: caller.to_owned(),
            command: command.to_owned(),
            error: error.to_owned(),
        })
    }
}

/// A command as a line shows it. `words` stand after the name of the program.
pub fn command_of(words: &[String]) -> String {
    let command = if words.is_empty() {
        String::new()
    } else {
        format!(" {}", in_a_shell(words))
    };
    in_one_line(&format!("agents-army{command}"))
}

/// A text in one line, without the end of a very long one.
pub fn in_one_line(text: &str) -> String {
    let start = text
        .char_indices()
        .nth(LONGEST)
        .map(|(end, _)| &text[..end]);
    let shown = visible(start.unwrap_or(text).trim());
    if start.is_none() {
        return shown;
    }
    // Two texts with the same start are two texts.
    format!("{shown}... ({} bytes)", text.len())
}

/// Whether the item of this line is missing, so that the next look at the log makes it.
pub fn needs_an_item(line: &Line) -> bool {
    match line.taken {
        Taken::ByTheService => false,
        // A command of the user shows its failure itself then.
        Taken::ByNobody => is_of_the_settings(&line.command),
        Taken::NotKept => true,
    }
}

/// Whether the settings of an agent run this command, so that nobody reads its error.
pub fn is_of_the_settings(command: &str) -> bool {
    is_an_event(command) || is_one_of(command, WAIT)
}

/// Whether this command reports an event.
pub fn is_an_event(command: &str) -> bool {
    is_one_of(command, EVENT)
}

fn is_one_of(command: &str, start: &str) -> bool {
    let rest = command.strip_prefix(start);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// An item of failures that waits for the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    /// No wait and no other item of failures has it. It is `None` until the item
    /// gets one.
    pub number: Option<u64>,
    pub group: Group,
    /// How many failures came.
    pub count: u64,
    /// Its cause is the title.
    pub first: OneFailure,
    pub last: OneFailure,
    /// Whether later failures are missing, because a file was too large.
    pub misses_some: bool,
    /// Whether the file of the item still has an earlier title.
    pub has_a_new_title: bool,
}

/// Which failures share one item.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// The commands that the settings of the agent of a session run.
    OfASession(SessionId),
    /// The same commands of all agents that are no session.
    OfNoSession,
    /// A command of the user with this error.
    Same { command: String, error: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OneFailure {
    /// In UTC and in whole seconds.
    pub at: String,
    /// The name of the caller at that time.
    pub caller: String,
    /// It is empty where no command failed.
    pub command: String,
    pub error: String,
}

/// A failure on its way to its item.
#[derive(Clone, Debug)]
pub struct New {
    pub group: Group,
    pub failure: OneFailure,
    /// Whether it only tells that later failures are missing.
    pub is_a_gap: bool,
}

/// Add failures to the items that wait, in the order of their times. A new item has no
/// number yet.
pub fn add(waiting: &mut Vec<Failed>, mut new: Vec<New>) {
    new.sort_by(|one, other| one.failure.at.cmp(&other.failure.at));
    // A session can give thousands of lines at one time.
    let places = waiting.iter().enumerate();
    let mut places: BTreeMap<Group, usize> = places
        .map(|(place, one)| (one.group.clone(), place))
        .collect();
    for one in new {
        if let Some(place) = places.get(&one.group) {
            waiting[*place].join(one);
            continue;
        }
        places.insert(one.group.clone(), waiting.len());
        waiting.push(Failed {
            number: None,
            group: one.group,
            count: 1,
            first: one.failure.clone(),
            last: one.failure,
            misses_some: one.is_a_gap,
            has_a_new_title: false,
        });
    }
}

impl Failed {
    fn join(&mut self, new: New) {
        // Nobody knows how many failures a gap holds.
        if new.is_a_gap {
            self.misses_some = true;
            return;
        }
        self.count += 1;
        // The service can learn of an earlier failure after a later one.
        if new.failure.at < self.first.at {
            let title = |one: &OneFailure| (one.command.clone(), one.error.clone());
            let is_another = title(&new.failure) != title(&self.first);
            self.has_a_new_title |= is_another && self.number.is_some();
            self.first = new.failure.clone();
        }
        if new.failure.at >= self.last.at {
            self.last = new.failure;
        }
    }
}

/// The complete lines of a file that a session wrote, and whether something is
/// missing. `start` holds one byte more than `limit` where the file is larger.
pub fn lines_up_to(start: &[u8], limit: usize) -> (Vec<String>, bool) {
    let is_cut = start.len() > limit;
    let whole = if is_cut {
        let own = &start[..limit];
        let end = own.iter().rposition(|byte| *byte == b'\n');
        &own[..end.map_or(0, |end| end + 1)]
    } else {
        start
    };
    let text = String::from_utf8_lossy(whole);
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    (lines.map(str::to_owned).collect(), is_cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(command: &str, error: &str) -> Line {
        Line {
            at: "2026-12-29T09:12:00Z".to_owned(),
            taken: Taken::ByNobody,
            caller: "one".to_owned(),
            command: command.to_owned(),
            error: error.to_owned(),
        }
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn a_line_keeps_its_parts() {
        let own = line("agents-army event tool", "no\tway\nto \u{1b}[31m go");
        let written = own.written();
        assert_eq!(written.matches('\n').count(), 1);
        assert_eq!(written.matches('\t').count(), 4);
        assert!(!written.contains('\u{1b}'));
        let read = Line::parse(written.trim_end()).unwrap();
        assert_eq!(read.command, own.command);
        assert_eq!(read.error, "no\\tway\\nto \\u001b[31m go");
        for taken in Taken::ALL {
            let own = Line {
                taken,
                ..own.clone()
            };
            let read = Line::parse(own.written().trim_end()).unwrap();
            assert_eq!(read.taken, taken);
        }
        for other in ["", "a\tb", "t\tok\tone\tx\ty", "t\tfailed\ta\tb\tc\td"] {
            assert_eq!(Line::parse(other), None, "{other}");
        }
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn only_a_line_without_its_item_needs_one() {
        let needs = |taken, command: &str| {
            needs_an_item(&Line {
                taken,
                ..line(command, "no")
            })
        };
        let (event, other) = ("agents-army event tool", "agents-army focus two");
        assert!(!needs(Taken::ByTheService, event));
        assert!(needs(Taken::ByNobody, event));
        assert!(!needs(Taken::ByNobody, other));
        assert!(needs(Taken::NotKept, event));
        assert!(needs(Taken::NotKept, other));
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn a_long_text_keeps_its_length() {
        let words = |text: &str| command_of(&["message".to_owned(), text.to_owned()]);
        assert_eq!(words("a b"), "agents-army message 'a b'");
        assert_eq!(command_of(&[]), "agents-army");
        let long = "é".repeat(LONGEST);
        let (one, other) = (words(&long), words(&format!("{long}x")));
        assert!(one.len() < 2 * LONGEST + 40);
        assert_ne!(one, other);
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn the_settings_of_an_agent_run_two_commands() {
        for command in [
            "agents-army event",
            "agents-army event tool",
            "agents-army message wait",
            "agents-army message wait --exit-code 2",
        ] {
            assert!(is_of_the_settings(command), "{command}");
        }
        for command in [
            "agents-army events",
            "agents-army message event",
            "agents-army message waiter",
            "agents-army message",
        ] {
            assert!(!is_of_the_settings(command), "{command}");
        }
    }

    fn new(group: &Group, at: &str, error: &str) -> New {
        New {
            group: group.clone(),
            failure: OneFailure {
                at: at.to_owned(),
                caller: format!("caller-{at}"),
                command: format!("agents-army event {at}"),
                error: error.to_owned(),
            },
            is_a_gap: false,
        }
    }

    fn of_a_session(id: &str) -> Group {
        Group::OfASession(SessionId(id.to_owned()))
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn each_group_has_one_item_with_its_first_and_its_last_failure() {
        let (one, two) = (of_a_session("1"), of_a_session("2"));
        let same = |error: &str| Group::Same {
            command: "agents-army focus two".to_owned(),
            error: error.to_owned(),
        };
        let mut all = Vec::new();
        let first = vec![
            new(&one, "2", "a"),
            new(&two, "3", "a"),
            new(&one, "4", "b"),
            new(&Group::OfNoSession, "5", "c"),
            new(&same("x"), "5", "x"),
            new(&same("y"), "5", "y"),
        ];
        add(&mut all, first);
        assert_eq!(all.len(), 5);
        let more = vec![
            new(&Group::OfNoSession, "6", "d"),
            new(&one, "6", "c"),
            // It is as late as the last one, and came after it.
            new(&one, "6", "d"),
            // An earlier one takes the title, and never the last time.
            new(&one, "1", "e"),
            new(&same("x"), "8", "x"),
        ];
        add(&mut all, more);
        let short = |one: &Failed| {
            let part = |own: &OneFailure| format!("{} {} {}", own.at, own.caller, own.error);
            let ends = [part(&one.first), part(&one.last)];
            (one.count, ends.join(", "))
        };
        let shown: Vec<_> = all.iter().map(short).collect();
        let wanted = [
            (5, "1 caller-1 e, 6 caller-6 d"),
            (1, "3 caller-3 a, 3 caller-3 a"),
            (2, "5 caller-5 c, 6 caller-6 d"),
            (2, "5 caller-5 x, 8 caller-8 x"),
            (1, "5 caller-5 y, 5 caller-5 y"),
        ];
        let wanted = wanted.map(|(count, ends)| (count, ends.to_owned()));
        assert_eq!(shown, wanted);
        assert!(all.iter().all(|one| !one.misses_some));
        // The user ended the item of the first session.
        all.remove(0);
        add(&mut all, vec![new(&one, "9", "a")]);
        assert_eq!(short(&all[4]), (1, "9 caller-9 a, 9 caller-9 a".to_owned()));
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn the_earliest_failure_of_a_look_makes_the_first_item() {
        let (one, two) = (of_a_session("1"), of_a_session("2"));
        let mut all = Vec::new();
        add(&mut all, vec![new(&one, "4", "a"), new(&two, "3", "b")]);
        let groups: Vec<_> = all.iter().map(|own| &own.group).collect();
        assert_eq!(groups, [&two, &one]);
        // Only an item with a number has a file.
        add(&mut all, vec![new(&two, "2", "c")]);
        assert!(!all[0].has_a_new_title);
        // An earlier one never takes the last time.
        assert_eq!((&*all[0].first.at, &*all[0].last.at), ("2", "3"));
        all[0].number = Some(1);
        add(&mut all, vec![new(&two, "1", "c")]);
        // The number of the time stands in the command, so this is another title.
        assert!(all[0].has_a_new_title);
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn a_gap_adds_no_failure_to_an_item() {
        let (one, two) = (of_a_session("1"), of_a_session("2"));
        let gap = |group: &Group| New {
            is_a_gap: true,
            ..new(group, "9", "too large")
        };
        let mut all = Vec::new();
        add(&mut all, vec![new(&one, "2", "a"), gap(&one), gap(&two)]);
        let short = |one: &Failed| (one.count, one.last.error.clone(), one.misses_some);
        let shown: Vec<_> = all.iter().map(short).collect();
        let (known, alone) = ("a".to_owned(), "too large".to_owned());
        assert_eq!(shown, [(1, known, true), (1, alone, true)]);
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn a_line_that_the_limit_cuts_is_missing() {
        let of = |text: &[u8]| lines_up_to(text, 6);
        assert_eq!(
            of(b"ab\ncd"),
            (vec!["ab".to_owned(), "cd".to_owned()], false)
        );
        assert_eq!(
            of(b"ab\n\ncd"),
            (vec!["ab".to_owned(), "cd".to_owned()], false)
        );
        assert_eq!(of(b"ab\ncdef"), (vec!["ab".to_owned()], true));
        assert_eq!(
            of(b"ab\ncd\ne"),
            (vec!["ab".to_owned(), "cd".to_owned()], true)
        );
        assert_eq!(of(b"abcdefg"), (Vec::new(), true));
        assert_eq!(of(b""), (Vec::new(), false));
        assert_eq!(of(b"a\xff\n").0, ["a\u{fffd}"]);
    }
}
