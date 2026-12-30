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
    /// Become the program of a new tab, with a file that waits for this tab.
    Start {
        /// The tab has the environment of kitty, and not only the one of its program.
        #[arg(long)]
        in_kitty: bool,
        file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum Kitty {
    List,
    Open,
    Focus,
    Close,
    Screen,
    Type,
}

#[derive(Debug, Subcommand)]
pub enum Dwm {
    Desktops,
    Place,
    Focus,
}
