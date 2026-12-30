//! The systemd of the user.

use std::io;
use std::time::Duration;

use tokio::process::Command;

use super::process;

/// The variables that a desktop session gives to the systemd of the user.
const OF_A_DESKTOP: [&str; 2] = ["DISPLAY", "WAYLAND_DISPLAY"];

/// Whether the systemd of the user holds the variables of a desktop.
pub async fn holds_a_desktop(limit: Duration) -> io::Result<bool> {
    environment(limit).await.map(|list| names_a_desktop(&list))
}

/// The environment of the systemd of the user, with one variable in each line. An error
/// says that this systemd does not answer.
pub async fn environment(limit: Duration) -> io::Result<String> {
    let mut command = Command::new("systemctl");
    command.args(["--user", "show-environment"]);
    let done = process::run(command, b"", limit, process::Ends::TheGroup).await;
    let done = done.map_err(|error| {
        let why = format!("`systemctl` did not work: {error}");
        io::Error::new(error.kind(), why)
    })?;
    if done.is_ok {
        return Ok(String::from_utf8_lossy(&done.stdout).into_owned());
    }
    let cause = String::from_utf8_lossy(&done.stderr);
    let cause = cause.trim();
    Err(io::Error::other(format!("`systemctl` failed: {cause}")))
}

/// Whether the systemd of the user answers within this time. It must run outside of each
/// async code.
pub fn answers(limit: Duration) -> bool {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    runtime.is_ok_and(|runtime| runtime.block_on(environment(limit)).is_ok())
}

/// Whether a list with one variable in each line holds one of a desktop. An empty
/// value is none.
fn names_a_desktop(list: &str) -> bool {
    let variables = list.lines().filter_map(|line| line.split_once('='));
    let mut set = variables.filter(|(_, value)| !value.is_empty());
    set.any(|(name, _)| OF_A_DESKTOP.contains(&name))
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES doctor:category-runs-alone
    #[test]
    fn one_variable_of_a_desktop_is_enough() {
        assert!(names_a_desktop("LANG=C\nDISPLAY=:0\n"));
        assert!(names_a_desktop("WAYLAND_DISPLAY=wayland-1\n"));
        assert!(!names_a_desktop(
            "DISPLAY=\nOLD_DISPLAY=:0\nLANG=DISPLAY=:0\n"
        ));
        assert!(!names_a_desktop(""));
    }
}
