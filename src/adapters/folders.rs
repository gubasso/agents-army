//! The folders of the program, which the XDG variables name.

use std::path::{Path, PathBuf};

use etcetera::app_strategy::{AppStrategy, AppStrategyArgs, Xdg};

/// The folder in the state with the temporary files of each session.
pub const SCRATCH: &str = "scratch";

#[derive(Clone, Debug)]
pub struct Folders {
    pub home: PathBuf,
    pub config: PathBuf,
    pub state: PathBuf,
    pub data: PathBuf,
}

#[derive(Debug, thiserror::Error)]
#[error("nobody knows the home folder of this user")]
pub struct NoHome;

fn strategy() -> Result<Xdg, NoHome> {
    let args = AppStrategyArgs {
        app_name: "agents-army".to_owned(),
        ..AppStrategyArgs::default()
    };
    Xdg::new(args).map_err(|_| NoHome)
}

impl Folders {
    pub fn find() -> Result<Self, NoHome> {
        let xdg = strategy()?;
        let state = xdg.state_dir().ok_or(NoHome)?;
        Ok(Self {
            home: xdg.home_dir().to_owned(),
            config: xdg.config_dir(),
            data: xdg.data_dir(),
            state,
        })
    }

    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    pub fn log_file(&self) -> PathBuf {
        self.state.join("log/service.log")
    }

    /// The folder for the temporary files of a session.
    pub fn scratch(&self, session: &str) -> PathBuf {
        self.state.join(SCRATCH).join(session)
    }

    /// The folder where the general works, unless the configuration names one.
    pub fn general_home(&self) -> PathBuf {
        self.data.join("home")
    }
}

/// The folder of the sockets, or `None` where `XDG_RUNTIME_DIR` is not set.
pub fn runtime() -> Option<PathBuf> {
    strategy().ok()?.runtime_dir()
}

/// The file that tells systemd how to start the service. The setup writes it.
pub fn service_unit() -> Option<PathBuf> {
    let xdg = strategy().ok()?;
    let config = xdg.config_dir();
    Some(config.parent()?.join("systemd/user/agents-army.service"))
}

/// The socket of the user below the folder of the sockets.
pub fn user_socket(runtime: &Path) -> PathBuf {
    runtime.join("user.sock")
}

/// The folder with one folder for the socket of each session.
pub fn session_sockets(runtime: &Path) -> PathBuf {
    runtime.join("sessions")
}

/// The socket of a session below the folder of the sockets.
pub fn session_socket(runtime: &Path, session: &str) -> PathBuf {
    session_sockets(runtime).join(session).join("sock")
}

/// The name of the session that a socket belongs to.
pub fn session_of_a_socket(socket: &Path) -> Option<&str> {
    let is_one = socket.file_name()? == "sock";
    let folder = socket.parent()?;
    let above = folder.parent()?.file_name()?;
    let name = folder.file_name()?.to_str()?;
    (is_one && above == "sessions").then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_names_its_session() {
        let runtime = Path::new("/run/user/1000/agents-army");
        let own = session_socket(runtime, "worker-shop");
        assert_eq!(session_of_a_socket(&own), Some("worker-shop"));
        for other in ["/run/user.sock", "/run/one/sock", "sock", "/"] {
            assert_eq!(session_of_a_socket(Path::new(other)), None, "{other}");
        }
    }
}
