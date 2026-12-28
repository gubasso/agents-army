//! The rules that tell a session how to work.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::rank::Rank;

/// The source of a rule that no file of the user changes.
pub const SHIPPED: &str = "shipped";

/// A rule in one project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub name: String,
    pub text: String,
    /// The full path of the file that set it, or `shipped`.
    pub source: String,
    #[serde(skip)]
    pub ranks: Vec<Rank>,
}

/// What a file says about one rule. A part that it leaves out stays as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub name: String,
    pub source: String,
    pub text: Option<String>,
    pub ranks: Option<Vec<Rank>>,
    pub is_off: bool,
}

/// The rules after each change, in their order. A new rule stands at the end.
pub fn with_changes(mut rules: Vec<Rule>, changes: impl IntoIterator<Item = Change>) -> Vec<Rule> {
    for change in changes {
        let place = rules.iter().position(|rule| rule.name == change.name);
        if change.is_off {
            if let Some(place) = place {
                rules.remove(place);
            }
            continue;
        }
        match (place, change.text, change.ranks) {
            // It changes nothing, so the file did not set the rule.
            (Some(_), None, None) | (None, None, _) => {}
            (Some(place), text, ranks) => {
                let rule = &mut rules[place];
                rule.source = change.source;
                rule.text = text.unwrap_or_else(|| std::mem::take(&mut rule.text));
                rule.ranks = ranks.unwrap_or_else(|| std::mem::take(&mut rule.ranks));
            }
            (None, Some(text), ranks) => rules.push(Rule {
                name: change.name,
                text,
                source: change.source,
                ranks: ranks.unwrap_or_else(|| Rank::ALL.to_vec()),
            }),
        }
    }
    rules
}

/// The rules as the agent of a session gets them.
pub fn as_one_text(rules: &[Rule]) -> String {
    let mut text = String::new();
    for rule in rules {
        let gap = if text.is_empty() { "" } else { "\n" };
        let _ = writeln!(text, "{gap}{}: {}", rule.name, rule.text.trim_end());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> Vec<Rule> {
        ["one", "two"]
            .map(|name| Rule {
                name: name.to_owned(),
                text: format!("The text of {name}."),
                source: SHIPPED.to_owned(),
                ranks: vec![Rank::Worker],
            })
            .to_vec()
    }

    fn change(name: &str) -> Change {
        Change {
            name: name.to_owned(),
            source: "mine.toml".to_owned(),
            text: None,
            ranks: None,
            is_off: false,
        }
    }

    // VERIFIES rules:user-changes-any-rule
    #[test]
    fn a_change_takes_over_only_what_it_gives() {
        let text = Change {
            text: Some("Mine.".to_owned()),
            ..change("one")
        };
        let ranks = Change {
            ranks: Some(vec![Rank::Captain]),
            ..change("two")
        };
        let rules = with_changes(shipped(), [text, ranks]);
        let [one, two] = &rules[..] else {
            panic!("{rules:?}");
        };
        assert_eq!(
            (one.text.as_str(), &one.ranks[..]),
            ("Mine.", &[Rank::Worker][..])
        );
        assert_eq!(two.text, "The text of two.");
        assert_eq!(two.ranks, [Rank::Captain]);
        assert!(rules.iter().all(|rule| rule.source == "mine.toml"));
        assert_eq!(with_changes(shipped(), [change("one")]), shipped());
    }

    // VERIFIES rules:user-changes-any-rule
    #[test]
    fn a_rule_ends_or_joins_the_others() {
        let off = Change {
            is_off: true,
            ..change("one")
        };
        let new = Change {
            text: Some("New.".to_owned()),
            ..change("three")
        };
        let rules = with_changes(shipped(), [off, new]);
        let names: Vec<&str> = rules.iter().map(|rule| rule.name.as_str()).collect();
        assert_eq!(names, ["two", "three"]);
        assert_eq!(rules[1].ranks, Rank::ALL);
        assert_eq!(rules[1].source, "mine.toml");
    }

    // VERIFIES agents:session-gets-the-rules-of-its-rank
    #[test]
    fn the_text_for_an_agent_holds_each_rule() {
        let text = as_one_text(&shipped());
        assert_eq!(text, "one: The text of one.\n\ntwo: The text of two.\n");
    }
}
