//! The output of `open` and `list`.

use std::fmt::Write as _;

use serde::Serialize;

use super::table::{Cell, Color, table};
use crate::domain::session::State;
use crate::domain::text::visible;
use crate::protocol::{Failure, Listed, Opened};

/// Tell which session takes the order, and where it works.
pub fn opened(opened: &Opened) -> Result<(), Failure> {
    let (name, dir) = (&opened.name, visible(&opened.dir));
    if opened.was_there {
        return super::text(&format!(
            "`{name}` runs already, in `{dir}`. Nothing opened.\n"
        ));
    }
    let mut text = format!("`{name}` opened in `{dir}`.\n");
    if let Some(given) = &opened.instead_of {
        let given = visible(given);
        let _ = writeln!(text, "This is the home of its rank, and not `{given}`.");
    }
    super::text(&text)
}

/// Print one line for each session, with its name first.
pub fn list(sessions: &[Listed], as_json: bool) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        sessions: &'a [Listed],
    }
    if as_json {
        return super::json(&Object { sessions });
    }
    let rows = sessions.iter().map(|session| {
        let or_none = |text: Option<&str>| Cell::plain(text.unwrap_or("-"));
        vec![
            Cell::plain(&session.name),
            or_none(session.rank.map(crate::domain::rank::Rank::name)),
            Cell::plain(&session.superior),
            Cell::plain(&session.agent),
            Cell::colored(session.state.name(), color_of(session.state)),
            or_none(session.task.as_deref()),
            Cell::plain(&session.dir),
            or_none(session.scope.as_deref()),
        ]
    });
    super::text(&table(&rows.collect::<Vec<_>>()))
}

const fn color_of(state: State) -> Color {
    match state {
        State::Working | State::Starting => Color::Green,
        State::Idle => Color::Blue,
        State::Ended => Color::Gray,
        State::Unknown => Color::Yellow,
    }
}
