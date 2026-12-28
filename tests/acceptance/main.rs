//! The acceptance tests, with one module for each spec area. `just acceptance` runs them.

// The functions beside the tests belong to them, but clippy knows only `#[test]`.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
// `is_empty` states a promise, and an empty list of a long type hides it.
#![allow(clippy::assert_is_empty)]

#[path = "../support/support.rs"]
mod support;

mod agents;
mod chain;
mod closing;
mod config;
mod dashboard;
mod handoff;
mod messages;
mod program;
mod questions;
mod queue;
mod refresh;
mod rules;
mod script_files;
mod scripts;
mod service;
mod sessions;
mod tasks;
