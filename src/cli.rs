//! The command line.

pub mod agent;
pub mod config;
pub mod doctor;
pub mod service;
pub mod sessions;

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
    /// Open a session, or show the one that can take the order.
    Open(sessions::OpenArgs),
    /// Show the sessions.
    List(sessions::ListArgs),
    /// Show the coding agents that a session can use.
    #[command(subcommand)]
    Agent(agent::AgentCommand),
    /// Take an event of an agent. The settings of the agent call it.
    Event(agent::EventArgs),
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
