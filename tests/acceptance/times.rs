//! The form of a date and time in the machine output and in a text. It holds no
//! test.

use serde_json::Value;

use crate::support::World;

/// A time zone 9 hours and 30 minutes before UTC, with no summer time.
pub const ZONE: &str = "AEST-9:30";

/// A host in `ZONE`. A command of the user needs the variable `TZ` too.
#[track_caller]
#[must_use]
pub fn far_from_utc() -> World {
    let world = World::without_service();
    let unit = "~/.config/systemd/user/agents-army.service";
    let start = format!("ExecStart={}/env TZ={ZONE} ", world.env()["PATH"]);
    world.write(unit, &world.read(unit).replace("ExecStart=", &start));
    world.start_service();
    world
}

/// Whether a text shows a UTC time of the machine output as the time in `ZONE`,
/// such as `2026-12-28 18:42` for `2026-12-28T09:12:00Z`.
pub fn shows_local(text: &str, utc: &str) -> bool {
    let number = |part: &str| part.parse::<u32>().unwrap();
    let minutes = number(&utc[11..13]) * 60 + number(&utc[14..16]) + 9 * 60 + 30;
    let time = format!(" {:02}:{:02}", minutes / 60 % 24, minutes % 60);
    text.match_indices(&time).any(|(end, _)| {
        let start = end.checked_sub(10);
        let date = start.and_then(|start| text.get(start..end)).unwrap_or("");
        let is_date = date.len() == 10 && date.starts_with("20") && date.matches('-').count() == 2;
        // After midnight there, it is still the day before in UTC.
        is_date && (date == &utc[..10]) == (minutes < 24 * 60)
    })
}

/// Assert the UTC form, such as `2026-12-28T09:12:00Z`.
#[track_caller]
pub fn is_utc(value: &Value) {
    let form = b"0000-00-00T00:00:00Z";
    let text = value.as_str().unwrap_or_default().as_bytes();
    let fits = text.len() == form.len()
        && text.iter().zip(form).all(|(byte, form)| match form {
            b'0' => byte.is_ascii_digit(),
            other => byte == other,
        });
    assert!(fits, "no time in UTC with seconds: {value}");
}

/// The text of a message or an answer with no line for its time.
/// `agents-army message show` adds that line below the heading, and a text that
/// arrives by itself has none.
pub fn without_the_time(text: &str) -> String {
    let is_time = |line: &str| line.starts_with("Sent on ") || line.starts_with("Answered on ");
    let lines = text.lines().enumerate();
    let own = lines.filter(|(place, line)| *place != 1 || !is_time(line));
    own.map(|(_, line)| line).collect::<Vec<_>>().join("\n")
}
