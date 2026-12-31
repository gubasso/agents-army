//! The output of `open`, `focus`, `list`, and `whoami`.

use std::fmt::Write as _;

use serde::Serialize;

use super::table::{Cell, Color, facts, is_for_a_person, table};
use crate::domain::rank::Rank;
use crate::domain::rule::{Rule, as_one_text};
use crate::domain::soldier::State;
use crate::domain::text::{lines_of, marked, visible};
use crate::protocol::{Failure, Listed, Me, Opened, ShownPlace};

/// Tell which soldier takes the order, and where it works.
pub fn opened(opened: &Opened) -> Result<(), Failure> {
    let (name, dir) = (&opened.name, visible(&opened.dir));
    if opened.was_there {
        super::text(&format!(
            "`{name}` runs already, in `{dir}`. Nothing opened.\n"
        ))?;
        super::warn(&opened.warnings);
        return Ok(());
    }
    let or_none = |fact: &Option<String>| fact.clone().unwrap_or_default();
    let (conversation, desktop) = (or_none(&opened.conversation), or_none(&opened.desktop));
    if !is_for_a_person() {
        let home = opened.instead_of.as_ref();
        let mut own: Vec<(&str, &str)> = home.map(|_| ("home", &*opened.dir)).into_iter().collect();
        own.extend([
            ("name", &**name),
            ("conversation", &conversation),
            ("desktop", &desktop),
        ]);
        super::text(&facts(&own))?;
        super::warn(&opened.warnings);
        return Ok(());
    }
    let mut text = format!("`{name}` opened in `{dir}`.\n");
    for (what, value) in [("conversation", &conversation), ("desktop", &desktop)] {
        if !value.is_empty() {
            let _ = writeln!(text, "Its {what} is `{}`.", visible(value));
        }
    }
    if let Some(given) = &opened.instead_of {
        let given = visible(given);
        let _ = writeln!(text, "This is the home of its rank, and not `{given}`.");
    }
    super::text(&text)?;
    super::warn(&opened.warnings);
    Ok(())
}

/// Tell where the tab of a soldier is.
pub fn place(place: &ShownPlace) -> Result<(), Failure> {
    let end = if place.in_front {
        " It is in front now."
    } else {
        ""
    };
    let desktop = place.desktop.as_ref();
    let desktop = desktop.map_or_else(String::new, |name| {
        format!(" on the desktop `{}`", visible(name))
    });
    super::text(&format!(
        "`{}` runs in the tab `{}` of the session `{}` in `{}`{desktop}.{end}\n",
        place.name,
        visible(&place.tab),
        visible(&place.session),
        visible(&place.terminal),
    ))?;
    super::warn(&place.warnings);
    Ok(())
}

/// Print one line for each soldier, with its name first.
pub fn list(soldiers: &[Listed], as_json: bool) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        soldiers: &'a [Listed],
    }
    if as_json {
        return super::json(&Object { soldiers });
    }
    let rows = soldiers.iter().map(|soldier| {
        let or_none = |text: Option<&str>| Cell::plain(text.unwrap_or("-"));
        vec![
            Cell::plain(&soldier.name),
            or_none(soldier.rank.map(Rank::name)),
            Cell::plain(&soldier.superior),
            Cell::plain(&soldier.chain),
            Cell::plain(&soldier.agent),
            Cell::colored(soldier.state.name(), color_of(soldier.state)),
            or_none(soldier.task.as_deref()),
            Cell::plain(&soldier.dir),
            or_none(soldier.scope.as_deref()),
        ]
    });
    super::text(&table(&rows.collect::<Vec<_>>()))
}

/// Print the facts of the soldier that calls and its order. `rules` holds its
/// rules, where the caller wants them.
pub fn me(me: &Me, order: Option<&str>, rules: Option<&[Rule]>) -> Result<(), Failure> {
    let soldier = &me.soldier;
    if let Some(rules) = rules {
        return super::text(&lines_of(&as_one_text(rules)));
    }
    let rows = [
        ("name", soldier.name.as_str()),
        ("rank", soldier.rank.map_or("-", Rank::name)),
        ("superior", &soldier.superior),
        ("chain", &soldier.chain),
        ("task", soldier.task.as_deref().unwrap_or("-")),
        ("folder", &soldier.dir),
        ("agent", &soldier.agent),
        ("state", soldier.state.name()),
    ];
    let row = |(word, value)| vec![Cell::plain(word), Cell::plain(value)];
    let mut text = table(&rows.map(row));
    // An agent with no rank got no first message.
    text += &me.scope_line.as_ref().map_or_else(
        || table(&[row(("scope", "-"))]),
        |line| format!("{}\n", visible(line)),
    );
    if let Some(order) = order {
        let end = if order.ends_with('\n') { "" } else { "\n" };
        // An order of the program has no author and no marks.
        let _ = match &me.author_line {
            Some(author) => write!(text, "\n{}\n{}{end}", visible(author), marked(order)),
            None => write!(text, "\nThe order:\n\n{}{end}", lines_of(order)),
        };
    } else {
        text += &table(&[row(("order", "-"))]);
    }
    super::text(&text)
}

/// Print the same as JSON, with the rules beside them.
pub fn me_as_json(
    soldier: &Listed,
    order: Option<&str>,
    rules: Option<&[Rule]>,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        soldier: &'a Listed,
        order: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rules: Option<&'a [Rule]>,
    }
    super::json(&Object {
        soldier,
        order,
        rules,
    })
}

const fn color_of(state: State) -> Color {
    match state {
        State::Working | State::Starting => Color::Green,
        State::Idle => Color::Blue,
        State::Stuck => Color::Red,
        State::Ended => Color::Gray,
        State::Unknown => Color::Yellow,
    }
}
