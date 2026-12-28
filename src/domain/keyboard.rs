//! The keys of the dashboard, and the actions that they start.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// One key with its modifiers, such as `e`, `shift-tab`, or `ctrl-b`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Key(String);

/// The key that comes before each key of the output of a script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Prefix(Key);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoKey {
    #[error("a key is one character or a name such as `enter`, with `ctrl-`, `alt-`, or `shift-`")]
    Unknown,
    #[error("the prefix key has `ctrl` or `alt`")]
    NoModifier,
}

/// The keys that have a name.
const NAMES: [&str; 13] = [
    "space",
    "enter",
    "tab",
    "esc",
    "backspace",
    "delete",
    "insert",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
];

impl Key {
    /// Read a key. The modifiers come in one order, so that one key has one text.
    pub fn parse(text: &str) -> Result<Self, NoKey> {
        let mut rest = text;
        for modifier in ["ctrl-", "alt-", "shift-"] {
            // A `-` at the end is the key itself.
            rest = match rest.strip_prefix(modifier) {
                Some(after) if !after.is_empty() => after,
                _ => rest,
            };
        }
        let mut signs = rest.chars();
        let is_sign = match (signs.next(), signs.next()) {
            (Some(sign), None) => !sign.is_whitespace() && !sign.is_control(),
            _ => false,
        };
        let is_function = rest
            .strip_prefix('f')
            .is_some_and(|number| (1..=12).any(|known: u8| known.to_string() == number));
        if is_sign || is_function || NAMES.contains(&rest) {
            Ok(Self(text.to_owned()))
        } else {
            Err(NoKey::Unknown)
        }
    }

    fn has_modifier(&self) -> bool {
        self.0.starts_with("ctrl-") || self.0.starts_with("alt-")
    }
}

impl TryFrom<String> for Key {
    type Error = NoKey;

    fn try_from(text: String) -> Result<Self, NoKey> {
        Self::parse(&text)
    }
}

impl From<Key> for String {
    fn from(key: Key) -> Self {
        key.0
    }
}

impl Prefix {
    pub fn parse(text: &str) -> Result<Self, NoKey> {
        let key = Key::parse(text)?;
        if key.has_modifier() {
            Ok(Self(key))
        } else {
            Err(NoKey::NoModifier)
        }
    }
}

impl Default for Prefix {
    fn default() -> Self {
        Self(Key("ctrl-b".to_owned()))
    }
}

impl TryFrom<String> for Prefix {
    type Error = NoKey;

    fn try_from(text: String) -> Result<Self, NoKey> {
        Self::parse(&text)
    }
}

impl From<Prefix> for String {
    fn from(prefix: Prefix) -> Self {
        prefix.0.0
    }
}

/// An action of the dashboard: its name, its first key, and where it works.
#[derive(Clone, Copy, Debug)]
struct Action {
    name: &'static str,
    key: &'static str,
    list: bool,
    output: bool,
}

const fn list(name: &'static str, key: &'static str) -> Action {
    Action {
        name,
        key,
        list: true,
        output: false,
    }
}

const fn output(name: &'static str, key: &'static str) -> Action {
    Action {
        name,
        key,
        list: false,
        output: true,
    }
}

const fn both(name: &'static str, key: &'static str) -> Action {
    Action {
        name,
        key,
        list: true,
        output: true,
    }
}

/// The actions of the lists, of the list of scripts, and of the output of a
/// script. An action of several tables stands here once.
const ACTIONS: [Action; 27] = [
    both("next", "j"),
    both("previous", "k"),
    list("next-tab", "tab"),
    list("previous-tab", "shift-tab"),
    list("previous-box", "["),
    list("next-box", "]"),
    list("scroll-down", "ctrl-d"),
    list("scroll-up", "ctrl-u"),
    list("edit", "e"),
    list("answer", "a"),
    list("submit", "s"),
    list("message", "m"),
    list("changes", "d"),
    list("history", "h"),
    list("go", "enter"),
    list("recover", "b"),
    list("end", "x"),
    list("filter", "/"),
    both("help", "?"),
    both("leave", "q"),
    list("start", "r"),
    list("start-all", "R"),
    list("mark", "space"),
    list("take-back", "u"),
    output("list", "l"),
    output("scroll", "["),
    output("stop", "x"),
];

/// The keys of a list that always work, whatever the configuration says.
const FIXED: [&str; 10] = ["up", "down", "left", "right", "1", "2", "3", "4", "5", "6"];

/// The names of the actions, in the order of the tables.
pub fn action_names() -> impl Iterator<Item = &'static str> {
    ACTIONS.iter().map(|action| action.name)
}

/// The first key of each action, by its name.
pub fn first_keys() -> BTreeMap<String, Key> {
    let key = |action: &Action| (action.name.to_owned(), Key(action.key.to_owned()));
    ACTIONS.iter().map(key).collect()
}

/// What else uses the key of an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    Action(&'static str),
    Fixed,
    Prefix,
}

/// Whether the key that the configuration gives to an action has another use in
/// the same view. `keys` holds the key of each action by its name.
pub fn conflict(action: &str, keys: &BTreeMap<String, Key>, prefix: &Prefix) -> Option<Conflict> {
    let own = ACTIONS.iter().find(|known| known.name == action)?;
    let key = keys.get(action)?;
    let other = ACTIONS.iter().find(|other| {
        let same_view = (own.list && other.list) || (own.output && other.output);
        other.name != own.name && same_view && keys.get(other.name) == Some(key)
    });
    if let Some(other) = other {
        return Some(Conflict::Action(other.name));
    }
    if own.list && FIXED.contains(&key.0.as_str()) {
        Some(Conflict::Fixed)
    } else if own.output && prefix.0 == *key {
        Some(Conflict::Prefix)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configured(keys: &[(&str, &str)]) -> BTreeMap<String, Key> {
        let own = keys
            .iter()
            .map(|(action, key)| ((*action).to_owned(), Key::parse(key).unwrap()));
        first_keys().into_iter().chain(own).collect()
    }

    #[test]
    fn a_key_is_one_sign_or_a_name() {
        for text in [
            "e",
            "R",
            "[",
            "/",
            "-",
            "ctrl--",
            "é",
            "space",
            "f1",
            "f12",
            "shift-tab",
            "ctrl-b",
            "ctrl-alt-shift-f5",
        ] {
            assert!(Key::parse(text).is_ok(), "{text}");
        }
        for text in [
            "",
            " ",
            "\t",
            "\u{1b}",
            "ee",
            "Enter",
            "f0",
            "f13",
            "f01",
            "ctrl-",
            "alt-ctrl-b",
            "super-b",
        ] {
            assert!(Key::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn the_prefix_key_needs_ctrl_or_alt() {
        assert!(Prefix::parse("alt-x").is_ok());
        assert_eq!(Prefix::parse("b"), Err(NoKey::NoModifier));
        assert_eq!(Prefix::parse("shift-tab"), Err(NoKey::NoModifier));
    }

    #[test]
    fn the_first_keys_have_no_conflict() {
        let keys = first_keys();
        for action in action_names() {
            assert_eq!(Key::parse(&keys[action].0).as_ref(), Ok(&keys[action]));
            assert_eq!(
                conflict(action, &keys, &Prefix::default()),
                None,
                "{action}"
            );
        }
    }

    #[test]
    fn a_key_has_one_use_in_each_view() {
        let one = |action: &str, key: &str| {
            conflict(action, &configured(&[(action, key)]), &Prefix::default())
        };
        assert_eq!(one("edit", "a"), Some(Conflict::Action("answer")));
        assert_eq!(one("edit", "3"), Some(Conflict::Fixed));
        assert_eq!(one("stop", "ctrl-b"), Some(Conflict::Prefix));
        assert_eq!(one("next", "l"), Some(Conflict::Action("list")));
        // The two views are never on the keyboard at once.
        assert_eq!(one("stop", "e"), None);
        assert_eq!(one("edit", "l"), None);
        let swapped = configured(&[("edit", "a"), ("answer", "e")]);
        assert_eq!(conflict("edit", &swapped, &Prefix::default()), None);
    }
}
