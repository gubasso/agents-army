//! The output of `agent list`.

use serde::Serialize;

use super::table::{Cell, Color, table};
use crate::config::profile::agent::Settings;
use crate::domain::text::{lines_of, visible};
use crate::protocol::{Failure, ListedAgent};

#[derive(Serialize)]
struct List<'a> {
    agents: Vec<Entry<'a>>,
    profiles: Vec<Unused<'a>>,
}

#[derive(Serialize)]
struct Entry<'a> {
    name: &'a str,
    command: &'a [String],
    args: &'a [String],
    profile: &'a str,
    file: Option<&'a str>,
    in_use: bool,
    cannot: &'a [String],
}

/// A profile that no entry has. No session can use it.
#[derive(Serialize)]
struct Unused<'a> {
    name: &'a str,
    file: Option<&'a str>,
    cannot: &'a [String],
}

/// Print one line for each agent, with its name first. A mistake in one of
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
        let entries = agents.iter().filter_map(|agent| {
            Some(Entry {
                name: &agent.name,
                command: agent.command.as_deref()?,
                args: &agent.args,
                profile: &agent.profile,
                file: agent.file.as_deref(),
                in_use: agent.in_use,
                cannot: &agent.cannot,
            })
        });
        let unused = agents.iter().filter(|agent| agent.command.is_none());
        let unused = unused.map(|agent| Unused {
            name: &agent.name,
            file: agent.file.as_deref(),
            cannot: &agent.cannot,
        });
        return super::json(&List {
            agents: entries.collect(),
            profiles: unused.collect(),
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
        let words = |command: &Vec<String>| {
            // The check of the configuration refuses a NUL character.
            shlex::try_join(command.iter().map(String::as_str)).unwrap_or_default()
        };
        let command = agent.command.as_ref().map(words);
        vec![
            Cell::plain(&agent.name),
            Cell::plain(command.as_deref().unwrap_or("-")),
            Cell::plain(&agent.profile),
            Cell::plain(agent.file.as_deref().unwrap_or("-")),
            use_of_it,
            Cell::plain(if cannot.is_empty() { "-" } else { &cannot }),
        ]
    });
    super::text(&table(&rows.collect::<Vec<_>>()))
}

/// Print the file of the settings, and their text as it is.
pub fn settings(settings: &Settings) -> Result<(), Failure> {
    let (file, text) = (visible(&settings.file), lines_of(&settings.text));
    super::text(&format!("file: {file}\n\n{text}"))
}
