//! The brief of a session, and the first message that carries it.

use std::fmt::Write as _;
use std::path::Path;

use super::party::superior_words;
use super::rank::Rank;
use super::text::{marked, visible};

/// The headings of a brief that a session cannot start without.
const REQUIRED: [&str; 2] = ["## Order", "## Done when"];

const HEADINGS: [&str; 4] = [REQUIRED[0], REQUIRED[1], "## Report", "## Context"];

// The words that ask a session for its next step.
const FOLLOW_THE_USER: &str = "Follow the whole brief of the user below.";
const WORK_WITH_THE_USER: &str = "Introduce yourself to the user in one line, with your scope. Then work on that scope with \
     the user.";
const WAIT: &str = "Then wait for the order of your superior, and start no work before.";
const UNTIL_THE_USER_ENDS_IT: &str =
    "The user gave no condition of completion, so you are done when the user closes the session.";

/// The text of a caller for a new session. The one of a session has an order and a
/// condition of completion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoBrief {
    #[error("the brief has no text below {}", .0.iter().map(|part| format!("`{part}`")).collect::<Vec<_>>().join(" and "))]
    Missing(Vec<&'static str>),
    #[error("the brief holds a NUL character")]
    Nul,
}

impl Brief {
    pub fn parse(text: &str) -> Result<Self, NoBrief> {
        if text.contains('\0') {
            return Err(NoBrief::Nul);
        }
        let found = parts_with_a_text(text);
        let missing: Vec<&str> = REQUIRED
            .into_iter()
            .filter(|part| !found.contains(part))
            .collect();
        if missing.is_empty() {
            Ok(Self(text.to_owned()))
        } else {
            Err(NoBrief::Missing(missing))
        }
    }

    /// The brief of the user, which needs no heading. One with no text is none.
    pub fn of_the_user(text: &str) -> Result<Option<Self>, NoBrief> {
        if text.contains('\0') {
            return Err(NoBrief::Nul);
        }
        Ok((!text.trim().is_empty()).then(|| Self(text.to_owned())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Each heading of a brief that has a text below it.
fn parts_with_a_text(text: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    let mut heading = None;
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|mark| line.trim_start().starts_with(mark));
        // A heading in an example of the brief is no part of it.
        if fence.is_none()
            && let Some(own) = HEADINGS.into_iter().find(|own| line.trim_end() == *own)
        {
            heading = Some(own);
        } else if let Some(heading) = heading
            && !line.trim().is_empty()
        {
            found.push(heading);
        }
        match (fence, mark) {
            (None, Some(_)) => fence = mark,
            (Some(open), Some(mark)) if open == mark => fence = None,
            _ => {}
        }
    }
    found
}

/// What the program writes into the first message.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    pub name: &'a str,
    pub rank: Rank,
    /// The name of the superior, or `None` for the user.
    pub superior: Option<&'a str>,
    /// The whole line with the scope.
    pub scope: &'a str,
    pub dir: &'a str,
    pub scratch: &'a str,
    /// The session that opens this one, or `None` for the user.
    pub opener: Option<&'a str>,
}

/// Where a session works.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    /// The root of its project.
    pub project: Option<&'a Path>,
    pub dir: &'a Path,
    /// The home folder of the user.
    pub home: &'a Path,
}

/// The line that tells a session its scope. Without a given one, it is the project.
pub fn scope_line(rank: Rank, given: Option<&str>, place: &Place<'_>) -> String {
    if let Some(given) = given {
        return format!("Scope: {}", visible(given));
    }
    if rank == Rank::General {
        return "Scope: every project".to_owned();
    }
    let short = |folder: &Path| visible(&with_a_tilde(folder, place.home));
    let root = place.project.unwrap_or(place.dir);
    let name = root.file_name().unwrap_or(root.as_os_str());
    let name = visible(&name.to_string_lossy());
    let mut line = format!("Scope: the project {name} in {}", short(root));
    if place.dir != root {
        let _ = write!(line, ", in the worktree {}", short(place.dir));
    }
    line
}

/// A path as a user writes it, with `~` for the home folder.
fn with_a_tilde(folder: &Path, home: &Path) -> String {
    match folder.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    }
}

/// The session that wrote a brief.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Author<'a> {
    pub name: &'a str,
    /// Whether it was the direct superior of the reader then, and whether it is now.
    pub was_the_superior: bool,
    pub is_the_superior: bool,
}

/// The line directly above a brief. The author is the user where no session is.
pub fn author_line(author: Option<&Author<'_>>) -> String {
    author.map_or_else(
        || "The brief of the user:".to_owned(),
        |author| {
            let superior = superior_words(author.was_the_superior, author.is_the_superior);
            format!("The brief of {}{superior}:", author.name)
        },
    )
}

/// The first message of a session. Without a brief, the session asks for its order.
pub fn first_message(facts: &Facts<'_>, brief: Option<&Brief>) -> String {
    let superior = facts
        .superior
        .map_or_else(|| "the user".to_owned(), |name| format!("`{name}`"));
    let mut message = format!("You are `{}`, a session of `agents-army`.\n\n", facts.name);
    for line in [
        &format!("Rank: {}", facts.rank.name()),
        &format!("Superior: {superior}"),
        facts.scope,
        &format!("Folder: `{}`", visible(facts.dir)),
        &format!(
            "Scratch folder, for your temporary files: `{}`",
            visible(facts.scratch)
        ),
    ] {
        let _ = writeln!(message, "{line}");
    }
    message.push('\n');
    let brief = brief.map(Brief::as_str);
    if facts.opener.is_none() {
        if facts.rank.needs_a_scope() {
            let _ = writeln!(message, "{WORK_WITH_THE_USER}\n");
        } else if brief.is_none() {
            let _ = writeln!(
                message,
                "Introduce yourself to your superior, {superior}, in one line. {WAIT}\n"
            );
        }
        let has_a_condition =
            brief.is_some_and(|text| parts_with_a_text(text).contains(&REQUIRED[1]));
        if !has_a_condition {
            let _ = writeln!(message, "{UNTIL_THE_USER_ENDS_IT}\n");
        }
    }
    if let Some(text) = brief {
        let author = facts.opener.map(|name| {
            let is_the_superior = facts.superior == Some(name);
            Author {
                name,
                was_the_superior: is_the_superior,
                is_the_superior,
            }
        });
        if author.is_none() {
            let _ = writeln!(message, "{FOLLOW_THE_USER}");
        }
        let line = author_line(author.as_ref());
        let _ = write!(message, "{line}\n{}", marked(text));
    }
    message
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const FACTS: Facts<'_> = Facts {
        name: "worker-login",
        rank: Rank::Worker,
        superior: Some("captain-shop"),
        scope: "Scope: the login",
        dir: "/work/shop@login",
        scratch: "/state/scratch/worker-login",
        opener: Some("captain-shop"),
    };

    fn missing(text: &str) -> Vec<&'static str> {
        match Brief::parse(text) {
            Ok(_) => Vec::new(),
            Err(NoBrief::Missing(parts)) => parts,
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn a_brief_has_an_order_and_a_condition() {
        let order = "## Order\n\nBuild it.\n";
        let done = "## Done when\r\n\r\nIt works.\r\n";
        assert_eq!(missing(&format!("{order}{done}")), [""; 0]);
        assert_eq!(missing(&format!("{done}## Report\nNone\n{order}")), [""; 0]);
        assert_eq!(missing(order), ["## Done when"]);
        assert_eq!(missing(done), ["## Order"]);
        assert_eq!(missing(""), ["## Order", "## Done when"]);
        assert_eq!(missing(&format!("## Order\n \n{done}")), ["## Order"]);
        assert_eq!(missing(&format!("### Order\nBuild.\n{done}")), ["## Order"]);
        assert_eq!(Brief::parse("## Order\na\0"), Err(NoBrief::Nul));
    }

    #[test]
    fn a_heading_in_an_example_does_not_count() {
        let text = "## Order\n```\n## Done when\nNever.\n```\n";
        assert_eq!(missing(text), ["## Done when"]);
        let text = "## Order\n~~~\n```\n~~~\n## Done when\nNow.\n";
        assert_eq!(missing(text), [""; 0]);
        // The text of a part can have headings of its own.
        let text = "## Order\n## First\nBuild.\n## Done when\n- It works.\n";
        assert_eq!(missing(text), [""; 0]);
    }

    #[test]
    fn the_first_message_holds_each_fact() {
        let brief = Brief::parse("## Order\nBuild.\n## Done when\nIt works.\n").unwrap();
        let message = first_message(&FACTS, Some(&brief));
        for part in [
            "worker-login",
            "Rank: worker",
            "Superior: `captain-shop`",
            "\nScope: the login\n",
            "Folder: `/work/shop@login`",
            "/state/scratch/worker-login",
            "\nThe brief of captain-shop, your superior:\n> ## Order\n> Build.\n",
            "\n> It works.\n",
        ] {
            assert!(message.contains(part), "no `{part}` in {message}");
        }
        let other = Facts {
            superior: None,
            ..FACTS
        };
        let message = first_message(&other, Some(&brief));
        assert!(message.contains("Superior: the user\n"), "{message}");
        assert!(
            message.contains("The brief of captain-shop:\n"),
            "{message}"
        );
    }

    // VERIFIES messages:sender-is-shown
    #[test]
    fn the_author_of_a_brief_can_be_the_superior_no_longer() {
        let line = |was_the_superior, is_the_superior| {
            author_line(Some(&Author {
                name: "captain-shop",
                was_the_superior,
                is_the_superior,
            }))
        };
        assert_eq!(
            line(true, true),
            "The brief of captain-shop, your superior:"
        );
        assert_eq!(
            line(true, false),
            "The brief of captain-shop, your superior then:"
        );
        // It became the superior later, or never.
        for now in [true, false] {
            assert_eq!(line(false, now), "The brief of captain-shop:");
        }
        assert_eq!(author_line(None), "The brief of the user:");
    }

    // VERIFIES sessions:brief-is-the-first-message
    #[test]
    fn the_line_of_the_scope_names_the_project() {
        let line = |rank, given, project: Option<&str>, dir: &str| {
            let place = Place {
                project: project.map(Path::new),
                dir: Path::new(dir),
                home: Path::new("/home/me"),
            };
            scope_line(rank, given, &place)
        };
        let root = Some("/home/me/Projects/shop");
        for (dir, expected) in [
            (
                "/home/me/Projects/shop",
                "Scope: the project shop in ~/Projects/shop",
            ),
            (
                "/home/me/Projects/shop@login",
                "Scope: the project shop in ~/Projects/shop, in the worktree \
                 ~/Projects/shop@login",
            ),
        ] {
            assert_eq!(line(Rank::Worker, None, root, dir), expected);
        }
        let outside = line(Rank::Captain, None, Some("/srv/a\nb"), "/srv/a\nb");
        assert_eq!(outside, "Scope: the project a\\nb in /srv/a\\nb");
        let general = line(Rank::General, None, None, "/home/me");
        assert_eq!(general, "Scope: every project");
        let given = line(Rank::Aide, Some("the login\u{1b}"), root, "/srv");
        assert_eq!(given, "Scope: the login\\u001b");
    }

    /// What the first message asks for, below the facts.
    fn asks(rank: Rank, superior: Option<&str>, brief: &str) -> String {
        let facts = Facts {
            rank,
            superior,
            opener: None,
            ..FACTS
        };
        let brief = Brief::of_the_user(brief).unwrap();
        let message = first_message(&facts, brief.as_ref());
        message.splitn(3, "\n\n").nth(2).unwrap().to_owned()
    }

    // VERIFIES sessions:brief-is-the-first-message
    #[test]
    fn a_session_with_no_brief_introduces_itself() {
        let ranks = [Rank::Captain, Rank::Lieutenant, Rank::Worker];
        for (rank, superior, name) in ranks
            .map(|rank| (rank, Some("captain-shop"), "`captain-shop`"))
            .into_iter()
            .chain([(Rank::General, None, "the user")])
        {
            for brief in ["", " \r\n\t\n"] {
                let asked = asks(rank, superior, brief);
                assert!(asked.contains(&format!("your superior, {name}, in one line")));
                assert!(asked.contains(WAIT), "{asked}");
                assert!(asked.contains(UNTIL_THE_USER_ENDS_IT), "{asked}");
                assert!(!asked.contains("brief"), "{asked}");
            }
        }
    }

    // VERIFIES sessions:brief-is-the-first-message
    #[test]
    fn each_text_of_the_user_is_work_to_do() {
        for (text, has_a_condition) in [
            ("Paint the door.", false),
            ("## Order\nPaint.\n", false),
            ("## Context\nA door.\n", false),
            ("Paint.\n## Done when\nIt is blue.\n", true),
        ] {
            for rank in Rank::ALL {
                let asked = asks(rank, Some("general"), text);
                assert!(asked.ends_with(&format!(
                    "{FOLLOW_THE_USER}\nThe brief of the user:\n{}",
                    marked(text)
                )));
                assert!(!asked.contains(WAIT), "{asked}");
                let is_helper = matches!(rank, Rank::Aide | Rank::Colonel);
                assert_eq!(asked.contains(WORK_WITH_THE_USER), is_helper, "{asked}");
                let is_open = asked.contains(UNTIL_THE_USER_ENDS_IT);
                assert_eq!(is_open, !has_a_condition, "{asked}");
            }
        }
        assert_eq!(Brief::of_the_user("a\0"), Err(NoBrief::Nul));
    }

    // VERIFIES sessions:brief-is-the-first-message
    #[test]
    fn a_helper_works_on_its_scope_with_the_user() {
        for rank in [Rank::Aide, Rank::Colonel] {
            let asked = asks(rank, Some("general"), "");
            assert!(asked.contains(WORK_WITH_THE_USER), "{asked}");
            assert!(!asked.contains(WAIT), "{asked}");
        }
        // One of a session follows its brief alone.
        let facts = Facts {
            rank: Rank::Aide,
            ..FACTS
        };
        let brief = Brief::parse("## Order\nLook.\n## Done when\nYou know.\n").unwrap();
        let message = first_message(&facts, Some(&brief));
        assert!(!message.contains(WORK_WITH_THE_USER), "{message}");
    }

    proptest! {
        #[test]
        fn the_message_keeps_each_line_of_the_brief(text in "([ -~]{0,12}\n){0,6}") {
            let text = format!("{text}\n~~~\n~~~\n```\n```\n## Order\nx\n## Done when\ny\n");
            if let Ok(brief) = Brief::parse(&text) {
                let message = first_message(&FACTS, Some(&brief));
                prop_assert!(message.ends_with(&marked(&text)));
            }
        }
    }
}
