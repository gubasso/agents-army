//! The proof of each fake of `tests/support/` against its contract.
//!
//! A test of the program trusts these fakes. So each one has its own test here,
//! with no part of the program in it. Where a fake calls `agents-army`, a small
//! shell script stands in its place.

// A profile holds words in braces, and a JSON value reads best in its place.
#![allow(
    clippy::literal_string_with_formatting_args,
    clippy::needless_pass_by_value
)]
// `is_empty` states a promise, and an empty list of a long type hides it.
#![allow(clippy::assert_is_empty)]

#[path = "../support/support.rs"]
mod support;

mod agent;
mod host;
mod notifications;
mod packages;
mod places;
mod programs;
