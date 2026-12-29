//! The time of the host.

use std::time::SystemTime;

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// The time now, in UTC and in whole seconds.
pub fn now() -> String {
    format!("{:.0}", Timestamp::now())
}

/// A time of the file system in the form of [`now`], or `None` for one that no
/// calendar holds.
pub fn of(time: SystemTime) -> Option<String> {
    Some(format!("{:.0}", Timestamp::try_from(time).ok()?))
}

/// The id that the kernel gives each start of the host. It is empty where nobody
/// can read it.
pub fn boot() -> String {
    let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id");
    id.map_or_default(|id| id.trim().to_owned())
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
