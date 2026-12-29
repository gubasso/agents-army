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

/// Send each event of this process to a file, or to stderr where nobody can write
/// the file. The error tells the cause of the second one.
pub fn start(file: &Path) -> io::Result<()> {
    let folder = file.parent().map_or(Ok(()), files::close_own_folder);
    let opened = folder.and_then(|()| files::open_to_append(file));
    let (writer, result): (Box<dyn io::Write + Send>, _) = match opened {
        Ok(file) => (Box::new(file), Ok(())),
        Err(error) => (Box::new(io::stderr()), Err(error)),
    };
    let started = tracing_subscriber::fmt()
        .with_writer(Mutex::new(writer))
        .with_ansi(false)
        .with_target(false)
        .with_timer(Utc)
        .try_init();
    result.and_then(|()| started.map_err(io::Error::other))
}
