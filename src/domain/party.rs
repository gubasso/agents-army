//! The two ends of a message, and who asks a question.

use serde::{Deserialize, Serialize};

use super::name::USER;
use super::process::ProcessId;
use super::rank::Rank;
use super::session::SessionId;

/// Who it is. The name of a session can change, and this never does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyId {
    /// The program itself.
    Program,
    User,
    Session(SessionId),
    /// An agent that the user started by hand.
    ByHand(ProcessId),
}

/// One side, with its name and its rank as they were at the time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Party {
    pub id: PartyId,
    pub name: String,
    pub rank: Option<Rank>,
}

impl Party {
    pub fn program() -> Self {
        Self {
            id: PartyId::Program,
            name: "agents-army".to_owned(),
            rank: None,
        }
    }

    pub fn user() -> Self {
        Self {
            id: PartyId::User,
            name: USER.to_owned(),
            rank: None,
        }
    }
}
