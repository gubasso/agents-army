//! The limits of time that are too long for a test of the finished program. Each test has the
//! name of its rule and a paused clock.

use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::UnixListener;
use tokio::time::{Instant, sleep};

use crate::commands::wait::run_hidden;
use crate::protocol::{Answer, Exit, Release, Reply, decode, encode};

const HOUR: Duration = Duration::from_hours(1);

/// How long a `message wait` that cannot see its agent goes on, in hours.
async fn hours_of_a_wait(folder: &Path) -> u64 {
    let start = Instant::now();
    let end = run_hidden(folder.join("sock"), folder.join("user.sock")).await;
    let failure = end.unwrap_err();
    assert_eq!(failure.exit, Exit::Failed);
    for cause in ["no service took this call", "cannot see the agent"] {
        assert!(failure.why.contains(cause), "{}", failure.why);
    }
    start.elapsed().as_secs() / HOUR.as_secs()
}

// VERIFIES service:missing-service-is-named
#[tokio::test(start_paused = true)]
async fn missing_service_is_named() {
    let home = tempfile::tempdir().unwrap();
    let socket = home.path().join("sock");
    assert_eq!(hours_of_a_wait(home.path()).await, 24);

    // A service that hangs has the connection, and takes no call.
    let hangs = UnixListener::bind(&socket).unwrap();
    assert_eq!(hours_of_a_wait(home.path()).await, 24);
    drop(hangs);
    std::fs::remove_file(&socket).unwrap();

    // A service takes the call after 20 hours, and ends. The time then begins again.
    let service = async {
        sleep(20 * HOUR).await;
        let listener = UnixListener::bind(&socket).unwrap();
        let mut stream = BufReader::new(listener.accept().await.unwrap().0);
        let mut line = Vec::new();
        stream.read_until(b'\n', &mut line).await.unwrap();
        let confirms: Answer = Ok(Reply::Confirms);
        stream.write_all(&encode(&confirms).unwrap()).await.unwrap();
        line.clear();
        stream.read_until(b'\n', &mut line).await.unwrap();
        assert_eq!(decode::<Release>(&line).unwrap(), Release::Go);
    };
    let (hours, ()) = tokio::join!(hours_of_a_wait(home.path()), service);
    assert_eq!(hours, 44);
}
