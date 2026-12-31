//! The output of `pending`.

use serde::Serialize;

use super::table::{Cell, table};
use crate::domain::item::Item;
use crate::protocol::Failure;

/// Print one line for each item, with its id first. `local` gives a time the form
/// for a person.
pub fn list(items: &[Item], as_json: bool, local: fn(&str) -> String) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        items: &'a [Item],
    }
    if as_json {
        return super::json(&Object { items });
    }
    let rows = items.iter().map(|item| {
        let or_none = |text: &Option<String>| Cell::plain(text.as_deref().unwrap_or("-"));
        vec![
            Cell::plain(&item.id),
            Cell::plain(item.kind.name()),
            or_none(&item.soldier),
            Cell::plain(&item.title),
            or_none(&item.mark),
            Cell::plain(&local(&item.since)),
        ]
    });
    super::text(&table(&rows.collect::<Vec<_>>()))
}
