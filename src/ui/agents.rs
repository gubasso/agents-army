//! The output of `agent list`.

use serde::Serialize;

use super::table::{Cell, Color, table};
use crate::domain::text::visible;
use crate::protocol::{Failure, ListedAgent};

#[derive(Serialize)]
struct List<'a> {
    agents: Vec<Entry<'a>>,
}

#[derive(Serialize)]
struct Entry<'a> {
    name: &'a str,
    file: Option<&'a str>,
    in_use: bool,
    cannot: &'a [String],
}

/// Print one line for each profile, with its name first. A mistake in one of
/// them goes to stderr.
pub fn list(agents: &[ListedAgent], as_json: bool) -> Result<(), Failure> {
    for problem in agents.iter().flat_map(|agent| &agent.problems) {
        let (text, next) = (problem.text(), &problem.next);
        super::message(&format!(
            "warning: {}\nnext: {}\n",
            visible(&text),
            visible(next)
        ));
    }
    if as_json {
        let entries = agents.iter().map(|agent| Entry {
            name: &agent.name,
            file: agent.file.as_deref(),
            in_use: agent.in_use,
            cannot: &agent.cannot,
        });
        return super::json(&List {
            agents: entries.collect(),
        });
    }
    let rows = agents.iter().map(|agent| {
        let use_of_it = if !agent.problems.is_empty() {
            Cell::colored("wrong", Color::Red)
        } else if agent.in_use {
            Cell::colored("in use", Color::Green)
        } else {
            Cell::plain("-")
        };
        let cannot = agent.cannot.join(", ");
        vec![
            Cell::plain(&agent.name),
            Cell::plain(agent.file.as_deref().unwrap_or("-")),
            use_of_it,
            Cell::plain(if cannot.is_empty() { "-" } else { &cannot }),
        ]
    });
    super::text(&table(&rows.collect::<Vec<_>>()))
}
