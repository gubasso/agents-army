//! The wait of a start for what a killed service left.
//!
//! A child holds a copy of each open file until its own program starts. A child
//! that a killed service was about to start therefore keeps its lock and its
//! sockets for a moment.

use std::thread::sleep;
use std::time::{Duration, Instant};

/// How long a start waits. A service that runs keeps its lock for longer.
const LIMIT: Duration = Duration::from_secs(1);

const PAUSE: Duration = Duration::from_millis(10);

/// The time that all tries of one step share.
#[derive(Clone, Copy, Debug)]
pub struct Patience(Instant);

impl Patience {
    pub fn start() -> Self {
        Self(Instant::now() + LIMIT)
    }

    /// Try until it works, until another error comes, or until the time is over.
    pub fn with<T, E>(
        self,
        mut attempt: impl FnMut() -> Result<T, E>,
        goes_away: impl Fn(&E) -> bool,
    ) -> Result<T, E> {
        loop {
            match attempt() {
                Err(error) if goes_away(&error) && Instant::now() < self.0 => sleep(PAUSE),
                result => return result,
            }
        }
    }
}
