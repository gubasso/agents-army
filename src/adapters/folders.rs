//! The folders of the program, which the XDG variables name.

use std::path::{Path, PathBuf};

use etcetera::app_strategy::{AppStrategy, AppStrategyArgs, Xdg};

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

    /// The folder where the general works, unless the configuration names one.
    pub fn general_home(&self) -> PathBuf {
        self.data.join("home")
    }
}

/// The folder of the sockets, or `None` where `XDG_RUNTIME_DIR` is not set.
pub fn runtime() -> Option<PathBuf> {
    strategy().ok()?.runtime_dir()
}

/// The socket of the user below the folder of the sockets.
pub fn user_socket(runtime: &Path) -> PathBuf {
    runtime.join("user.sock")
}
