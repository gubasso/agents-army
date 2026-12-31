//! The acceptance tests, with one module for each spec area. The push stage runs the
//! tests with no mark, and `just acceptance` runs all of them.

// The functions beside the tests belong to them, but clippy knows only `#[test]`.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
// `is_empty` states a promise, and an empty list of a long type hides it.
#![allow(clippy::assert_is_empty)]

#[path = "../support/support.rs"]
mod support;

mod agents;
mod board;
mod chain;
mod closing;
mod config;
mod dashboard;
mod doctor;
mod handoff;
mod inbox;
mod messages;
mod places;
mod program;
mod prompts;
mod questions;
mod queue;
mod recovery;
mod refresh;
mod rules;
mod sandbox;
mod script_files;
mod scripts;
mod service;
mod setup;
mod skills;
mod soldiers;
mod tasks;
mod times;
