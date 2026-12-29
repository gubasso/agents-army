//! The name of a session.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::rank::Rank;

/// The name that stands for the user where a session can stand.
pub const USER: &str = "user";

/// The names that no session takes, because `message` takes these words itself.
const RESERVED: [&str; 5] = [USER, "agents-army", "list", "show", "wait"];

const LONGEST: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SessionName(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoName {
    #[error("a name has 1 to 64 characters of `a-z`, `0-9`, and `-`, and starts with a letter")]
    Form,
    #[error("`{0}` is no name of a session")]
    Reserved(String),
    #[error("only the general has the name `general`")]
    OfTheGeneral,
    #[error("the name of an aide of `{captain}` starts with `aide-{captain}-`")]
    NoCaptain { captain: String },
}

impl SessionName {
    pub fn parse(text: &str) -> Result<Self, NoName> {
        let is_sign = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        let starts_right = text.starts_with(|sign: char| sign.is_ascii_lowercase());
        if !starts_right || text.len() > LONGEST || !text.bytes().all(is_sign) {
            return Err(NoName::Form);
        }
        if RESERVED.contains(&text) {
            return Err(NoName::Reserved(text.to_owned()));
        }
        Ok(Self(text.to_owned()))
    }

    /// Whether a session of this rank can have the name. `captain` is the
    /// superior of an aide, where that is a captain.
    pub fn fits(&self, rank: Rank, captain: Option<&Self>) -> Result<(), NoName> {
        if self.0 == Rank::General.name() && rank != Rank::General {
            return Err(NoName::OfTheGeneral);
        }
        match captain {
            Some(captain)
                if rank == Rank::Aide && !self.0.starts_with(&format!("aide-{captain}-")) =>
            {
                Err(NoName::NoCaptain {
                    captain: captain.to_string(),
                })
            }
            _ => Ok(()),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SessionName {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

impl TryFrom<String> for SessionName {
    type Error = NoName;

    fn try_from(text: String) -> Result<Self, NoName> {
        Self::parse(&text)
    }
}

impl From<SessionName> for String {
    fn from(name: SessionName) -> Self {
        name.0
    }
}

/// The name of a session that got none. `after` is a scope or the folder of a
/// project, and `captain` is the superior of an aide of a captain. A number
/// follows a name in use.
pub fn of_a_session(
    rank: Rank,
    captain: Option<&SessionName>,
    after: Option<&str>,
    is_in_use: impl Fn(&str) -> bool,
) -> SessionName {
    let captain = captain.filter(|_| rank == Rank::Aide);
    let captain = captain.map(SessionName::as_str);
    not_in_use(rank.name(), [captain, after], is_in_use)
}

/// The name of an agent that the user started by hand in a folder.
pub fn of_an_agent_started_by_hand(
    folder: Option<&str>,
    is_in_use: impl Fn(&str) -> bool,
) -> SessionName {
    not_in_use("agent", [folder, None], is_in_use)
}

/// A name from its parts, with a number after a name in use.
fn not_in_use(
    first: &str,
    others: [Option<&str>; 2],
    is_in_use: impl Fn(&str) -> bool,
) -> SessionName {
    let mut name = first.to_owned();
    for part in others {
        let part = part.map_or_default(with_the_signs_of_a_name);
        if !part.is_empty() {
            name.push('-');
            name.push_str(&part);
        }
    }
    let with_number = |number: u64| {
        let end = if number == 1 {
            String::new()
        } else {
            format!("-{number}")
        };
        let start = &name[..name.len().min(LONGEST - end.len())];
        format!("{}{end}", start.trim_end_matches('-'))
    };
    let mut number = 1;
    while is_in_use(&with_number(number)) {
        number += 1;
    }
    SessionName(with_number(number))
}

/// The text with a `-` in place of all that no name can hold.
fn with_the_signs_of_a_name(text: &str) -> String {
    let mut name = String::with_capacity(text.len());
    for sign in text.chars().flat_map(char::to_lowercase) {
        if sign.is_ascii_lowercase() || sign.is_ascii_digit() {
            name.push(sign);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    name.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn name(text: &str) -> SessionName {
        SessionName::parse(text).unwrap()
    }

    #[test]
    fn a_name_has_the_form_of_the_contract() {
        for text in ["a", "worker-shop", "a--1-", &"a".repeat(64)] {
            assert!(SessionName::parse(text).is_ok(), "{text}");
        }
        let long = "a".repeat(65);
        for text in [
            "", "-a", "1a", "Shop", "my_shop", "my shop", "a\n", "é", &long,
        ] {
            assert_eq!(SessionName::parse(text), Err(NoName::Form), "{text}");
        }
        for text in ["user", "agents-army", "list", "show", "wait"] {
            let reserved = NoName::Reserved(text.to_owned());
            assert_eq!(SessionName::parse(text), Err(reserved));
        }
    }

    #[test]
    fn some_names_belong_to_one_rank() {
        let captain = name("captain-shop");
        assert_eq!(name("general").fits(Rank::General, None), Ok(()));
        for rank in &Rank::ALL[1..] {
            assert_eq!(name("general").fits(*rank, None), Err(NoName::OfTheGeneral));
        }
        let aide = |text: &str| name(text).fits(Rank::Aide, Some(&captain));
        assert_eq!(aide("aide-captain-shop-login"), Ok(()));
        for text in ["aide-login", "helper", "aide-captain-shop"] {
            assert!(aide(text).is_err(), "{text}");
        }
        assert_eq!(name("aide-login").fits(Rank::Aide, None), Ok(()));
        assert_eq!(name("helper").fits(Rank::Worker, Some(&captain)), Ok(()));
    }

    #[test]
    fn a_name_comes_from_the_rank_and_what_the_session_is_for() {
        let of = |rank, captain: Option<&str>, after| {
            let captain = captain.map(name);
            of_a_session(rank, captain.as_ref(), after, |_| false).to_string()
        };
        assert_eq!(of(Rank::General, None, None), "general");
        assert_eq!(of(Rank::Captain, None, Some("shop")), "captain-shop");
        assert_eq!(
            of(Rank::Worker, None, Some("My Shop_2.0")),
            "worker-my-shop-2-0"
        );
        assert_eq!(of(Rank::Worker, None, Some("店")), "worker");
        assert_eq!(of(Rank::Colonel, None, Some("--move")), "colonel-move");
        assert_eq!(
            of(Rank::Aide, Some("captain-shop"), Some("login")),
            "aide-captain-shop-login"
        );
        // Only an aide has the name of its captain.
        assert_eq!(
            of(Rank::Worker, Some("captain-shop"), Some("shop")),
            "worker-shop"
        );
    }

    #[test]
    fn a_number_follows_a_name_in_use() {
        let used = ["captain-shop", "captain-shop-2"];
        let next = of_a_session(Rank::Captain, None, Some("shop"), |name| {
            used.contains(&name)
        });
        assert_eq!(next.as_str(), "captain-shop-3");
        let long = "a".repeat(80);
        let first = of_a_session(Rank::Worker, None, Some(&long), |_| false);
        let second = of_a_session(Rank::Worker, None, Some(&long), |name| {
            name == first.as_str()
        });
        assert_eq!(second.as_str().len(), 64);
        assert!(second.as_str().ends_with("a-2"));
    }

    proptest! {
        #[test]
        fn each_given_text_leads_to_a_name(after in "\\PC*|[ -~]*", used in 0_usize..4) {
            let all = std::cell::RefCell::new(Vec::new());
            let got = of_a_session(Rank::Worker, None, Some(&after), |name| {
                all.borrow_mut().push(name.to_owned());
                all.borrow().len() <= used
            });
            prop_assert_eq!(SessionName::parse(got.as_str()), Ok(got.clone()));
            let all = all.into_inner();
            prop_assert_eq!(all.iter().filter(|name| *name == got.as_str()).count(), 1);
        }
    }
}
