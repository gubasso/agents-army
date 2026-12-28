//! The brief of a session, and the first message that carries it.

use std::fmt::Write as _;

/// The headings of a brief that a session cannot start without.
const REQUIRED: [&str; 2] = ["## Order", "## Done when"];

const HEADINGS: [&str; 4] = [REQUIRED[0], REQUIRED[1], "## Report", "## Context"];

/// A brief with an order and a condition of completion.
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

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the program writes into the first message.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    pub name: &'a str,
    pub rank: &'a str,
    /// The name of the superior, or `None` for the user.
    pub superior: Option<&'a str>,
    pub scope: Option<&'a str>,
    /// The name of the project and its folder.
    pub project: Option<(&'a str, &'a str)>,
    pub dir: &'a str,
    pub scratch: &'a str,
}

/// The first message of a session. Without a brief, the user gives the order.
pub fn first_message(facts: &Facts<'_>, brief: Option<&Brief>) -> String {
    let project = facts
        .project
        .map(|(name, folder)| format!("the project `{name}` in `{folder}`"));
    let scope = facts.scope.map(str::to_owned).or(project);
    let scope = scope.unwrap_or_else(|| format!("the folder `{}`", facts.dir));
    let superior = facts
        .superior
        .map_or_else(|| "the user".to_owned(), |name| format!("`{name}`"));
    let mut message = format!("You are `{}`, a session of `agents-army`.\n\n", facts.name);
    for (word, value) in [
        ("Rank", facts.rank),
        ("Superior", &superior),
        ("Scope", &scope),
        ("Folder", &format!("`{}`", facts.dir)),
        (
            "Scratch folder, for your temporary files",
            &format!("`{}`", facts.scratch),
        ),
    ] {
        let _ = writeln!(message, "- {word}: {value}");
    }
    message.push('\n');
    match brief {
        Some(Brief(text)) => {
            message.push_str("This is your brief:\n\n");
            message.push_str(text);
        }
        None => message.push_str(
            "The user gives you the order and its condition of completion. Wait for them, and \
             start no work before.\n",
        ),
    }
    message
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const FACTS: Facts<'_> = Facts {
        name: "worker-login",
        rank: "worker",
        superior: Some("captain-shop"),
        scope: None,
        project: Some(("shop", "/work/shop")),
        dir: "/work/shop@login",
        scratch: "/state/scratch/worker-login",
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
            "Scope: the project `shop` in `/work/shop`",
            "Folder: `/work/shop@login`",
            "/state/scratch/worker-login",
            "\nBuild.\n",
            "\nIt works.\n",
        ] {
            assert!(message.contains(part), "no `{part}` in {message}");
        }
        let given = Facts {
            scope: Some("The login."),
            superior: None,
            ..FACTS
        };
        let message = first_message(&given, None);
        assert!(message.contains("Scope: The login."), "{message}");
        assert!(message.contains("Superior: the user"), "{message}");
        assert!(message.contains("The user gives you the order"));
    }

    proptest! {
        #[test]
        fn the_message_keeps_each_line_of_the_brief(text in "([ -~]{0,12}\n){0,6}") {
            let text = format!("{text}\n~~~\n~~~\n```\n```\n## Order\nx\n## Done when\ny\n");
            if let Ok(brief) = Brief::parse(&text) {
                let message = first_message(&FACTS, Some(&brief));
                prop_assert!(message.ends_with(&text));
                prop_assert!(!message.starts_with('-'));
            }
        }
    }
}
