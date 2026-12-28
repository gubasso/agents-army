//! The log of the service.

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::Mutex;

use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;

use super::{clock, files};

/// The time of a line.
struct Utc;

impl FormatTime for Utc {
    fn format_time(&self, out: &mut Writer<'_>) -> fmt::Result {
        out.write_str(&clock::now())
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
