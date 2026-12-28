//! The output of `rules show`.

use serde::Serialize;

use super::table::{Cell, is_for_a_person, table};
use crate::domain::rule::Rule;
use crate::domain::text::visible;
use crate::protocol::{Failure, ShownRules};

#[derive(Serialize)]
struct List<'a> {
    rules: &'a [Rule],
}

/// Print each rule with its name, its source, and its text. A mistake in a file
/// goes to stderr.
pub fn show(shown: &ShownRules, as_json: bool) -> Result<(), Failure> {
    super::warn(&shown.warnings);
    if as_json {
        let rules = &shown.rules;
        return super::json(&List { rules });
    }
    if is_for_a_person() {
        // A long text fills the width of the terminal, below its name.
        let one = |rule: &Rule| {
            let lines: Vec<String> = rule.text.lines().map(visible).collect();
            let (name, source) = (visible(&rule.name), visible(&rule.source));
            format!("{name}  ({source})\n{}\n", lines.join("\n"))
        };
        let all: Vec<String> = shown.rules.iter().map(one).collect();
        return super::text(&all.join("\n"));
    }
    let row = |rule: &Rule| {
        [&rule.name, &rule.source, &rule.text]
            .map(|text| Cell::plain(text))
            .into()
    };
    super::text(&table(&shown.rules.iter().map(row).collect::<Vec<_>>()))
}
