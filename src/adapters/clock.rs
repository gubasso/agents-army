//! The time of the host.

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// The time now, in UTC and in whole seconds.
pub fn now() -> String {
    format!("{:.0}", Timestamp::now())
}

/// A time in the form of [`now`], as a person at this host reads it.
pub fn local(time: &str) -> String {
    let own = time.parse::<Timestamp>();
    own.map_or_else(
        |_| time.to_owned(),
        |own| {
            let own = own.to_zoned_datetime(TimeZone::system());
            own.strftime("%Y-%m-%d %H:%M").to_string()
        },
    )
}
