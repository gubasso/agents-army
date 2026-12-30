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
    /// Nobody could tell who sent it.
    Nobody,
}

/// One side, with its name and its rank as they were at the time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Party {
    pub id: PartyId,
    pub name: String,
    pub rank: Option<Rank>,
}

/// The words behind the name of a sender or an author, for the one who got the text.
/// `was` says whether it was the direct superior then, and `is` whether it is now.
pub const fn superior_words(was: bool, is: bool) -> &'static str {
    match (was, is) {
        (true, true) => ", your superior",
        (true, false) => ", your superior then",
        (false, _) => "",
    }
}

impl Party {
    pub fn program() -> Self {
        Self {
            id: PartyId::Program,
            name: "agents-army".to_owned(),
            rank: None,
        }
    }

    pub fn nobody() -> Self {
        Self {
            id: PartyId::Nobody,
            name: "unknown".to_owned(),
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
