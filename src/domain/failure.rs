//! A failure of a command that nobody reads on a screen: its line in the log, and its
//! item.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::party::PartyId;
use super::text::{in_a_shell, visible};

/// The first two words of the command that the settings of an agent run.
const EVENT: &str = "agents-army event";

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
        Taken::ByNobody => is_an_event(&line.command),
        Taken::NotKept => true,
    }
}

/// Whether the settings of an agent run this command, so that nobody reads its error.
pub fn is_an_event(command: &str) -> bool {
    let rest = command.strip_prefix(EVENT);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// A failure that waits for the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    /// No wait, no draft, and no other failure has it.
    pub number: u64,
    #[serde(flatten)]
    pub what: What,
    /// The first and the last time.
    pub first: String,
    pub last: String,
}

/// What failed. The same one makes no second item.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct What {
    /// The session, or `None` for a command of the user.
    pub of: Option<PartyId>,
    /// The name of the session at that time.
    pub name: Option<String>,
    /// It is empty where no command failed.
    pub command: String,
    pub error: String,
}

/// Add failures to the ones that wait, with the numbers from `next` on. The result is
/// the count of the new ones.
pub fn add(waiting: &mut Vec<Failed>, new: Vec<(What, String)>, next: u64) -> u64 {
    // A session can give thousands of lines at one time.
    let mut places: BTreeMap<What, usize> = waiting
        .iter()
        .enumerate()
        .map(|(place, one)| (one.what.clone(), place))
        .collect();
    let mut number = next;
    for (what, at) in new {
        if let Some(place) = places.get(&what) {
            let known = &mut waiting[*place];
            known.last = known.last.clone().max(at);
            continue;
        }
        places.insert(what.clone(), waiting.len());
        waiting.push(Failed {
            number,
            what,
            first: at.clone(),
            last: at,
        });
        number += 1;
    }
    number - next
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
        assert!(is_an_event("agents-army event"));
        assert!(is_an_event("agents-army event tool"));
        assert!(!is_an_event("agents-army events"));
        assert!(!is_an_event("agents-army message event"));
    }

    // VERIFIES program:failure-without-a-screen-is-seen
    #[test]
    fn the_same_failure_adds_no_second_item() {
        let what = |name: &str, error: &str| What {
            of: None,
            name: Some(name.to_owned()),
            command: "agents-army event tool".to_owned(),
            error: error.to_owned(),
        };
        let at = |time: &str| time.to_owned();
        let mut all = Vec::new();
        let new = vec![
            (what("one", "a"), at("2")),
            (what("one", "b"), at("3")),
            (what("two", "a"), at("4")),
            (what("one", "a"), at("5")),
        ];
        assert_eq!(add(&mut all, new, 7), 3);
        let numbers: Vec<u64> = all.iter().map(|one| one.number).collect();
        assert_eq!(numbers, [7, 8, 9]);
        assert_eq!((&*all[0].first, &*all[0].last), ("2", "5"));
        // An older line of a file changes no time to an earlier one.
        assert_eq!(add(&mut all, vec![(what("one", "a"), at("1"))], 10), 0);
        assert_eq!((&*all[0].first, &*all[0].last), ("2", "5"));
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
