//! The actions of a desktop profile.

use serde::{Deserialize, Serialize};

use super::action::{ActionError, LIMIT, NothingMore, act, parse};

/// What `desktops` gives.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desktops {
    /// The names, in their order.
    pub desktops: Vec<String>,
    /// From the oldest to the newest.
    pub windows: Vec<Placed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub window: String,
    /// Null for a window on every desktop.
    pub desktop: Option<String>,
}

/// What `place` gets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Move {
    pub window: String,
    pub desktop: String,
}

/// What `focus` gets.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Shown {
    pub window: String,
}

pub async fn desktops(command: &[String]) -> Result<Desktops, ActionError> {
    let printed = act("desktops", command, &NothingMore {}, LIMIT).await?;
    parse("desktops", &printed)
}

pub async fn place(command: &[String], input: &Move) -> Result<(), ActionError> {
    act("place", command, input, LIMIT).await.map(drop)
}

pub async fn focus(command: &[String], input: &Shown) -> Result<(), ActionError> {
    act("focus", command, input, LIMIT).await.map(drop)
}
