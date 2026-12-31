//! The folders of the program, which the XDG variables name.

use std::path::{Path, PathBuf};

use etcetera::app_strategy::{AppStrategy, AppStrategyArgs, Xdg};

/// The folder in the state with the temporary files of each soldier.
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

    /// The folder for the temporary files of a soldier.
    pub fn scratch(&self, soldier: &str) -> PathBuf {
        self.state.join(SCRATCH).join(soldier)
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

/// The folder with one folder for the socket of each soldier.
pub fn soldier_sockets(runtime: &Path) -> PathBuf {
    runtime.join("soldiers")
}

/// The socket of a soldier below the folder of the sockets.
pub fn soldier_socket(runtime: &Path, soldier: &str) -> PathBuf {
    soldier_sockets(runtime).join(soldier).join("sock")
}

/// The name of the soldier that a socket belongs to.
pub fn soldier_of_a_socket(socket: &Path) -> Option<&str> {
    let is_one = socket.file_name()? == "sock";
    let folder = socket.parent()?;
    let above = folder.parent()?.file_name()?;
    let name = folder.file_name()?.to_str()?;
    (is_one && above == "soldiers").then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_names_its_soldier() {
        let runtime = Path::new("/run/user/1000/agents-army");
        let own = soldier_socket(runtime, "worker-shop");
        assert_eq!(soldier_of_a_socket(&own), Some("worker-shop"));
        for other in ["/run/user.sock", "/run/one/sock", "sock", "/"] {
            assert_eq!(soldier_of_a_socket(Path::new(other)), None, "{other}");
        }
    }
}
