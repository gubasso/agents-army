//! The log of the service.

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::Mutex;

use jiff::Timestamp;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;

use super::files;

/// The time in UTC and in whole seconds.
struct Utc;

impl FormatTime for Utc {
    fn format_time(&self, out: &mut Writer<'_>) -> fmt::Result {
        write!(out, "{:.0}", Timestamp::now())
    }
}

/// Send each event of this process to a file.
pub fn start(file: &Path) -> io::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(Mutex::new(files::open_to_append(file)?))
        .with_ansi(false)
        .with_target(false)
        .with_timer(Utc)
        .try_init()
        .map_err(io::Error::other)
}
