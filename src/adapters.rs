//! The only code that touches the file system, a socket, or another process.

pub mod action;
pub mod clock;
pub mod desktop;
pub mod dwm;
pub mod environment;
pub mod ewmh;
pub mod failure_files;
pub mod files;
pub mod folders;
pub mod history;
pub mod json;
pub mod kitty;
pub mod log;
pub mod notifications;
pub mod patience;
pub mod process;
pub mod processes;
pub mod project;
pub mod signals;
pub mod socket;
pub mod starts;
pub mod state;
pub mod systemd;
pub mod terminal;
