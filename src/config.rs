//! The load and the check of the configuration.

mod check;
mod enabled;
mod key;
mod levels;
mod options;
mod problem;
pub mod profile;
mod rules;
mod types;

pub use key::{Key, nearest, unknown_key};
pub use levels::{Configuration, Context, Reading};
pub use options::{Default, Setting, settings};
pub use problem::{Problem, place};
pub use rules::conflicts_in_named_projects;
