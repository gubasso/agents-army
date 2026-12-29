//! What the service sees on the host for `doctor`. Nothing here judges it.

use std::time::Duration;

use crate::adapters::{files, folders, notifications, systemd};
use crate::protocol::{Desktop, Host, Unit};

/// How long one look at the host takes at most. A look that needs more cannot tell.
pub const LIMIT_OF_A_LOOK: Duration = Duration::from_secs(10);

pub async fn look() -> Host {
    Host {
        unit: look_at_the_unit(),
        desktop: look_at_the_desktop().await,
    }
}

fn look_at_the_unit() -> Unit {
    let Some(file) = folders::service_unit() else {
        return Unit::NoFolder;
    };
    let shown = file.display().to_string();
    match files::read(&file, files::BY_HAND) {
        Ok(Some(_)) => Unit::Installed(shown),
        Ok(None) => Unit::Missing(shown),
        Err(error) => Unit::Closed(shown, error.to_string()),
    }
}

/// Look for the service that shows a notification. Only without one, the desktop
/// itself counts.
async fn look_at_the_desktop() -> Desktop {
    match notifications::has_a_service(LIMIT_OF_A_LOOK).await {
        Ok(true) => Desktop::ShowsNotifications,
        Ok(false) => {
            let holds = systemd::holds_a_desktop(LIMIT_OF_A_LOOK).await;
            Desktop::Silent(holds.map_err(|error| error.to_string()))
        }
        Err(error) => Desktop::NoBus(error.to_string()),
    }
}
