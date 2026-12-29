//! The service of the desktop notification, on the session bus.

use std::io;
use std::time::Duration;

use tokio::time::timeout;
use zbus::connection::Connection;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

const NAME: &str = "org.freedesktop.Notifications";

/// Whether the service runs now. A bus that is silent for so long is an error.
pub async fn has_a_service(limit: Duration) -> io::Result<bool> {
    let found = timeout(limit, has_an_owner()).await;
    let found = found.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?;
    found.map_err(io::Error::other)
}

async fn has_an_owner() -> zbus::Result<bool> {
    let connection = Connection::session().await?;
    let bus = DBusProxy::new(&connection).await?;
    let name = BusName::try_from(NAME)?;
    Ok(bus.name_has_owner(name).await?)
}
