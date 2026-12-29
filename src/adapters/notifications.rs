//! The service of the desktop notification, on the session bus.

use std::io;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use zbus::block_on;
use zbus::connection::Connection;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

const NAME: &str = "org.freedesktop.Notifications";

/// Whether the service runs now. A bus that is silent for so long is an error.
pub fn has_a_service(limit: Duration) -> io::Result<bool> {
    let (sender, receiver) = mpsc::channel();
    let look = move || {
        // Nobody waits for a late answer.
        let _ = sender.send(block_on(has_an_owner()));
    };
    thread::Builder::new().spawn(look)?;
    let found = receiver.recv_timeout(limit);
    let found = found.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?;
    found.map_err(io::Error::other)
}

async fn has_an_owner() -> zbus::Result<bool> {
    let connection = Connection::session().await?;
    let bus = DBusProxy::new(&connection).await?;
    let name = BusName::try_from(NAME)?;
    Ok(bus.name_has_owner(name).await?)
}
