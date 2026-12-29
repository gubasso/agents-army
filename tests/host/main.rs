//! The tests with real systemd, terminals, desktops, and agents. `just host-test` runs them.

// The functions beside the tests belong to them, but clippy knows only `#[test]`.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::unwrap_used
)]

mod agents;
mod places;
mod real_places;
mod stage;
mod wakes;
