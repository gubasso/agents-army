//! The output of `doctor`.

use serde::Serialize;

use super::table::{Cell, Color, table};
use crate::domain::check::{Check, CheckResult};
use crate::protocol::Failure;

/// Print one line for each check: its category, its result, what it found, and
/// the next step.
pub fn list(checks: &[Check], as_json: bool) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Object<'a> {
        checks: &'a [Check],
    }
    if as_json {
        return super::json(&Object { checks });
    }
    let rows = checks.iter().map(|check| {
        let color = match check.result {
            CheckResult::Ok => Color::Green,
            CheckResult::Note => Color::Gray,
            CheckResult::Skipped => Color::Yellow,
            CheckResult::Failed => Color::Red,
        };
        vec![
            Cell::plain(check.category),
            Cell::colored(check.result.name(), color),
            Cell::plain(&check.text),
            Cell::plain(check.next.as_deref().unwrap_or("-")),
        ]
    });
    super::text(&table(&rows.collect::<Vec<_>>()))
}
