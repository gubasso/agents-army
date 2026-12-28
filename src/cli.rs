//! The command line.

pub mod config;
pub mod doctor;
pub mod service;

use clap::{Parser, Subcommand};

/// Lead many sessions of coding agents on one computer.
#[derive(Debug, Parser)]
#[command(name = "agents-army", version, propagate_version = false)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show the configuration.
    #[command(subcommand)]
    Config(config::ConfigCommand),
    /// Check whether the program can work on this host.
    #[command(subcommand)]
    Doctor(doctor::DoctorCommand),
    /// Control the background service.
    #[command(subcommand)]
    Service(service::ServiceCommand),
}
