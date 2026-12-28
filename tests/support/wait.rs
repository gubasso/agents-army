//! A wait for a visible state, with a time limit.

use std::thread;
use std::time::{Duration, Instant};

/// The limit of a wait for something that takes a moment only.
pub const SOON: Duration = Duration::from_secs(10);

const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// Look until `look` gives a value. After the limit, the test fails with the
/// name of what did not come.
#[track_caller]
pub fn wait_for<T>(what: &str, look: impl FnMut() -> Option<T>) -> T {
    wait_up_to(SOON, what, look)
}

/// As [`wait_for`], with the limit that a rule gives.
#[track_caller]
pub fn wait_up_to<T>(limit: Duration, what: &str, look: impl FnMut() -> Option<T>) -> T {
    look_until(limit, look)
        .unwrap_or_else(|| panic!("after {} seconds, still no {what}", limit.as_secs_f32()))
}

/// Look until `look` gives a value, or until the limit.
pub fn look_until<T>(limit: Duration, mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + limit;
    loop {
        if let Some(value) = look() {
            return Some(value);
        }
        if Instant::now() >= end {
            return None;
        }
        thread::sleep(LOOK_AGAIN);
    }
}

/// Make sure that something stays away for the whole time. Use it only where a
/// rule says that nothing happens, and after a state that shows that the
/// program handled the action.
#[track_caller]
pub fn never_within<T: std::fmt::Debug>(
    time: Duration,
    what: &str,
    look: impl FnMut() -> Option<T>,
) {
    if let Some(value) = look_until(time, look) {
        panic!("{what} came, and nothing asked for it: {value:?}");
    }
}
