//! The name of a session.

use std::fmt;

use deunicode::deunicode_char;
use serde::{Deserialize, Serialize};

use super::rank::Rank;

/// The name that stands for the user where a session can stand.
pub const USER: &str = "user";

/// The words that `message` takes itself. No session has one as its name.
const RESERVED: [&str; 5] = [USER, "agents-army", "list", "show", "wait"];

const LONGEST: usize = 64;

/// The most characters that a folder or a scope gives to a name.
const LONGEST_PART: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SessionName(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoName {
    /// With the right form of the same text, where it has one.
    #[error(
        "a name has 1 to 64 characters of `a-z` and `0-9`, with one `-` between two words{}",
        .0.as_ref().map_or_default(|right| format!(", such as `{right}`"))
    )]
    Form(Option<String>),
    /// The folder or the scope gives no letter and no digit.
    #[error("it holds no letter and no digit for a name")]
    Empty,
    #[error("the name `{0}` has more than 64 characters")]
    TooLong(String),
    #[error("`{0}` is no name of a session")]
    Reserved(String),
    #[error("only the general has the name `general`")]
    OfTheGeneral,
    #[error("the name of an aide of `{captain}` starts with `aide-{captain}-`")]
    NoCaptain { captain: String },
}

impl SessionName {
    pub fn parse(text: &str) -> Result<Self, NoName> {
        let right = small_and_plain(text, LONGEST);
        let is_reserved = |name: &str| {
            let is_rank_name = Rank::ALL.into_iter().any(|rank| rank.name() == name);
            RESERVED.contains(&name) || is_rank_name && name != Rank::General.name()
        };
        if right.is_empty() || right != text {
            let right = Some(right).filter(|name| !name.is_empty() && !is_reserved(name));
            return Err(NoName::Form(right));
        }
        if is_reserved(text) {
            return Err(NoName::Reserved(right));
        }
        Ok(Self(right))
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

    /// The name of a record. An older version of the program had a wider form, and its
    /// sessions keep their names.
    fn try_from(text: String) -> Result<Self, NoName> {
        let is_sign = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        let is_right = (1..=LONGEST).contains(&text.len()) && text.bytes().all(is_sign);
        if is_right {
            Ok(Self(text))
        } else {
            Err(NoName::Form(None))
        }
    }
}

impl From<SessionName> for String {
    fn from(name: SessionName) -> Self {
        name.0
    }
}

/// The name that a session gets from its rank and the folder or the scope `after`.
/// `captain` is the superior of an aide, where that is a captain.
pub fn of_the_rank(
    rank: Rank,
    captain: Option<&SessionName>,
    after: Option<&str>,
) -> Result<SessionName, NoName> {
    let mut name = rank.name().to_owned();
    if let Some(captain) = captain.filter(|_| rank == Rank::Aide) {
        name = format!("{name}-{captain}");
    }
    if let Some(after) = after {
        let part = small_and_plain(after, LONGEST_PART);
        if part.is_empty() {
            return Err(NoName::Empty);
        }
        name = format!("{name}-{part}");
    }
    not_too_long(name)
}

/// The name, with a number after it where it is in use.
pub fn not_in_use(
    name: &SessionName,
    is_in_use: impl Fn(&str) -> bool,
) -> Result<SessionName, NoName> {
    let mut next = name.clone();
    let mut number: u64 = 1;
    while is_in_use(next.as_str()) {
        number += 1;
        next = not_too_long(format!("{name}-{number}"))?;
    }
    Ok(next)
}

const fn not_too_long(name: String) -> Result<SessionName, NoName> {
    if name.len() > LONGEST {
        Err(NoName::TooLong(name))
    } else {
        Ok(SessionName(name))
    }
}

/// The name of an agent that the user started by hand in a folder.
pub fn of_an_agent_started_by_hand(
    folder: Option<&str>,
    is_in_use: impl Fn(&str) -> bool,
) -> SessionName {
    let part = folder.map_or_default(|folder| small_and_plain(folder, LONGEST_PART));
    let name = if part.is_empty() {
        "agent".to_owned()
    } else {
        format!("agent-{part}")
    };
    let mut names = (2_u64..).map(|number| format!("{name}-{number}"));
    let mut next = name.clone();
    while is_in_use(&next) {
        next = names.next().unwrap_or_default();
    }
    SessionName(next)
}

/// The text in small and plain Latin letters and digits, with one dash for all that
/// stands between them, and no longer than `longest`.
fn small_and_plain(text: &str, longest: usize) -> String {
    let mut name = String::new();
    let mut is_after_another = false;
    for sign in text.chars() {
        let Some(plain) = plain(sign) else {
            is_after_another = true;
            continue;
        };
        for sign in plain.chars().filter(char::is_ascii_alphanumeric) {
            if is_after_another && !name.is_empty() {
                name.push('-');
            }
            is_after_another = false;
            name.push(sign.to_ascii_lowercase());
        }
    }
    name.truncate(longest);
    name.trim_end_matches('-').to_owned()
}

/// The plain Latin form of a letter, which can be empty, or `None` for another
/// character.
fn plain(sign: char) -> Option<&'static str> {
    let known = deunicode_char(sign);
    if sign.is_alphabetic() || sign.is_ascii_digit() {
        return known;
    }
    // A mark on the letter before it has no form of its own.
    known.filter(|own| own.is_empty() && !sign.is_control())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn name(text: &str) -> SessionName {
        SessionName::parse(text).unwrap()
    }

    // VERIFIES sessions:session-has-its-own-name
    #[test]
    fn a_name_has_the_form_of_the_contract() {
        for text in ["a", "7", "1-shop", "worker-shop", &"a".repeat(64)] {
            assert_eq!(SessionName::parse(text).unwrap().as_str(), text);
        }
        let long = "a".repeat(65);
        for (text, right) in [
            ("-a", "a"),
            ("a-", "a"),
            ("a--b", "a-b"),
            ("My_Shop 2", "my-shop-2"),
            ("a\n", "a"),
            ("é", "e"),
            (&long, &long[..64]),
        ] {
            let error = SessionName::parse(text).unwrap_err();
            assert_eq!(error, NoName::Form(Some(right.to_owned())), "{text}");
            assert!(error.to_string().contains(&format!("`{right}`")));
        }
        // The right form is no name either.
        for text in ["", "--", "?!", "User", "Worker"] {
            assert_eq!(SessionName::parse(text), Err(NoName::Form(None)), "{text}");
        }
        for text in [
            "user",
            "agents-army",
            "list",
            "show",
            "wait",
            "colonel",
            "captain",
            "lieutenant",
            "aide",
            "worker",
        ] {
            let reserved = NoName::Reserved(text.to_owned());
            assert_eq!(SessionName::parse(text), Err(reserved));
        }
    }

    #[test]
    fn a_record_keeps_a_name_of_an_older_form() {
        for text in ["worker", "a--1-"] {
            let name: SessionName = serde_json::from_value(text.into()).unwrap();
            assert_eq!(name.as_str(), text);
        }
        for text in ["", "a/b", "A"] {
            assert!(serde_json::from_value::<SessionName>(text.into()).is_err());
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

    // VERIFIES sessions:session-has-its-own-name
    #[test]
    fn a_name_comes_from_the_rank_and_what_the_session_is_for() {
        let of = |rank, captain: Option<&str>, after| {
            let captain = captain.map(name);
            of_the_rank(rank, captain.as_ref(), after).map(|name| name.to_string())
        };
        let is = |text: &str| Ok(text.to_owned());
        assert_eq!(of(Rank::General, None, None), is("general"));
        assert_eq!(of(Rank::Captain, None, Some("shop")), is("captain-shop"));
        assert_eq!(
            of(Rank::Worker, None, Some("shop@login")),
            is("worker-shop-login")
        );
        assert_eq!(of(Rank::Worker, None, Some("-@_")), Err(NoName::Empty));
        assert_eq!(of(Rank::Colonel, None, Some("--move")), is("colonel-move"));
        assert_eq!(
            of(Rank::Aide, Some("captain-shop"), Some("login")),
            is("aide-captain-shop-login")
        );
        // Only an aide has the name of its captain.
        assert_eq!(
            of(Rank::Worker, Some("captain-shop"), Some("shop")),
            is("worker-shop")
        );
        let captain = "c".repeat(57);
        let longest = format!("aide-{captain}-a");
        assert_eq!(of(Rank::Aide, Some(&captain), Some("a")), is(&longest));
        let too_long = Err(NoName::TooLong(format!("{longest}b")));
        assert_eq!(of(Rank::Aide, Some(&captain), Some("ab")), too_long);
    }

    // VERIFIES sessions:session-has-its-own-name
    #[test]
    fn each_letter_becomes_small_and_plain() {
        for (text, plain) in [
            ("Configuração_", "configuracao"),
            ("Straße  N--7", "strasse-n-7"),
            ("Smørrebrød", "smorrebrod"),
            ("Łódź", "lodz"),
            ("Æsir", "aesir"),
            ("Проект", "proekt"),
            ("объект", "obekt"),
            // A mark after its letter, as some systems write the name of a file.
            ("Cafe\u{301} o\u{308}l", "cafe-ol"),
            ("北京", "beijing"),
            // A symbol is no letter, also where a table knows words for it.
            ("5€ & more", "5-more"),
            ("a™b", "a-b"),
            ("🐶", ""),
        ] {
            assert_eq!(small_and_plain(text, LONGEST_PART), plain, "{text}");
        }
        let long = format!("{}-{}", "a".repeat(39), "b".repeat(9));
        assert_eq!(small_and_plain(&long, LONGEST_PART), "a".repeat(39));
        assert_eq!(small_and_plain(&"a".repeat(41), LONGEST_PART).len(), 40);
    }

    // VERIFIES sessions:session-has-its-own-name
    #[test]
    fn a_number_follows_a_name_in_use() {
        let next = |own: &str, used: &[&str]| not_in_use(&name(own), |name| used.contains(&name));
        let used = ["captain-shop", "captain-shop-2"];
        assert_eq!(next("captain-shop", &used), Ok(name("captain-shop-3")));
        assert_eq!(next("captain-shop", &used[1..]), Ok(name("captain-shop")));
        let long = "a".repeat(63);
        let too_long = Err(NoName::TooLong(format!("{long}-2")));
        assert_eq!(next(&long, &[&long]), too_long);

        let used = std::cell::RefCell::new(Vec::new());
        for expected in ["agent-shop", "agent-shop-2", "agent-shop-3"] {
            let is_in_use = |name: &str| used.borrow().iter().any(|own| own == name);
            let name = of_an_agent_started_by_hand(Some("Shop"), is_in_use);
            assert_eq!(name.as_str(), expected);
            used.borrow_mut().push(name.to_string());
        }
    }

    proptest! {
        // VERIFIES sessions:session-has-its-own-name
        #[test]
        fn each_given_text_leads_to_a_name(after in "\\PC*|[ -~]*") {
            match of_the_rank(Rank::Worker, None, Some(&after)) {
                Ok(name) => {
                    prop_assert_eq!(SessionName::parse(name.as_str()), Ok(name.clone()));
                    prop_assert!(name.as_str().len() <= "worker-".len() + LONGEST_PART);
                }
                Err(error) => {
                    prop_assert_eq!(error, NoName::Empty);
                    prop_assert!(!after.contains(|sign: char| sign.is_ascii_alphanumeric()));
                }
            }
        }
    }
}
