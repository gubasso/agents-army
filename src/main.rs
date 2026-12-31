//! The start of the program and its exit code.

mod adapters;
mod cli;
mod commands;
mod config;
mod domain;
#[cfg(test)]
mod limits;
mod protocol;
mod service;
mod ui;

use std::process::ExitCode;

fn main() -> ExitCode {
    let exit = commands::run(std::env::args_os().collect());
    ExitCode::from(exit.code())
}
