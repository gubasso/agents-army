//! The command line of the shipped terminal and desktop profiles.

use std::path::PathBuf;

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum AdapterCommand {
    /// The terminal kitty.
    #[command(subcommand)]
    Kitty(Kitty),
    /// The desktop dwm.
    #[command(subcommand)]
    Dwm(Dwm),
}

#[derive(Debug, Subcommand)]
pub enum Kitty {
    List,
    Open,
    Focus,
    Close,
    Screen,
    Type,
    /// Become the program of a new tab. The action `open` calls it in the tab.
    Start {
        file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum Dwm {
    Desktops,
    Place,
    Focus,
}
