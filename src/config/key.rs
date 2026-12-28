//! The name of one key, as a file and a caller write it.

use std::fmt;

use toml::de::DeTable;

use super::options::{Part, Setting, settings};
use crate::domain::path_pattern::PathPattern;
use crate::domain::text::quoted;

/// A key with a name in each part, such as `ranks.worker.agent`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key(pub Vec<String>);

impl Key {
    /// The key with these names.
    pub fn of(path: &[&str]) -> Self {
        Self(path.iter().map(|name| (*name).to_owned()).collect())
    }

    /// Read a dotted key of TOML. A text of another form is no key.
    pub fn parse(text: &str) -> Option<Self> {
        let line = format!("{text} = true");
        let document = DeTable::parse(&line).ok()?;
        let mut table = document.get_ref();
        let mut path = Vec::new();
        loop {
            let mut entries = table.iter();
            let (Some((name, value)), None) = (entries.next(), entries.next()) else {
                return None;
            };
            path.push(name.get_ref().to_string());
            match value.get_ref().as_table() {
                Some(inner) => table = inner,
                None => return (value.span().end == line.len()).then_some(Self(path)),
            }
        }
    }

    /// This key, where it ends with a name that must be a path and is none.
    pub fn wrong_path(&self) -> Option<&Self> {
        let names: Vec<&str> = self.0.iter().map(String::as_str).collect();
        match names[..] {
            ["projects", path] | ["places", "projects", path] => {
                PathPattern::parse(path).is_err().then_some(self)
            }
            _ => None,
        }
    }

    /// The setting that has this key.
    pub fn setting(&self) -> Option<&'static Setting> {
        settings().iter().find(|setting| setting.takes(&self.0))
    }
}

impl fmt::Display for Key {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (place, name) in self.0.iter().enumerate() {
            let is_bare = |sign: char| sign.is_ascii_alphanumeric() || sign == '_' || sign == '-';
            let dot = if place == 0 { "" } else { "." };
            if name.is_empty() || !name.chars().all(is_bare) {
                write!(out, "{dot}{}", quoted(name))?;
            } else {
                write!(out, "{dot}{name}")?;
            }
        }
        Ok(())
    }
}

/// A part of a key that no setting has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unknown {
    /// The names that can stand at this place.
    pub known: Vec<String>,
    /// The known name that is almost the same.
    pub near: Option<Key>,
}

/// Look for what the caller wanted with a key that no setting takes.
pub fn unknown_key(key: &Key) -> Unknown {
    // The names before the first wrong one, which lead to settings.
    let right = (0..key.0.len())
        .rev()
        .find(|end| {
            settings()
                .iter()
                .any(|setting| setting.starts_with(&key.0[..*end]))
        })
        .unwrap_or(0);
    let parts = settings()
        .iter()
        .filter(|setting| setting.starts_with(&key.0[..right]))
        .filter_map(|setting| setting.path.get(right));
    let mut known: Vec<String> = Vec::new();
    for part in parts {
        let names = match part {
            Part::Varies(word) => word.names(),
            Part::Name(_) => None,
        };
        for name in names.unwrap_or_else(|| vec![part.text()]) {
            if !known.iter().any(|one| one == name) {
                known.push(name.to_owned());
            }
        }
    }
    let near = key.0.get(right).and_then(|name| {
        let nearest = nearest(&known, name)?;
        if nearest.starts_with(['<', '"']) {
            return None;
        }
        let mut path = key.0.clone();
        nearest.clone_into(&mut path[right]);
        Some(Key(path))
    });
    Unknown { known, near }
}

/// The known name that a person probably wanted.
pub fn nearest<'a>(known: &'a [String], name: &str) -> Option<&'a str> {
    let nearest = most_similar(known, name)?;
    (strsim::osa_distance(nearest, name) <= 2).then_some(nearest)
}

/// The known name with the fewest differences, however many they are.
pub fn most_similar<'a>(known: &'a [String], name: &str) -> Option<&'a str> {
    let distance = |one: &&String| strsim::osa_distance(one, name);
    known.iter().min_by_key(distance).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_key_is_a_dotted_key_of_toml() {
        let parse = |text: &str| Key::parse(text).map(|key| key.0);
        let words = |all: &[&str]| Some(all.iter().map(|word| (*word).to_owned()).collect());
        assert_eq!(parse("run.jobs"), words(&["run", "jobs"]));
        assert_eq!(
            parse("places.projects.\"~/a.b\""),
            words(&["places", "projects", "~/a.b"])
        );
        for text in [
            "",
            "run.",
            ".run",
            "run jobs",
            "run = 1 #",
            "run = {a",
            "a = 1\nb",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_wrong_key_leads_to_the_right_one() {
        let near = |text: &str| {
            let near = unknown_key(&Key::parse(text).unwrap()).near;
            near.map(|key| key.to_string())
        };
        assert_eq!(near("run.job").as_deref(), Some("run.jobs"));
        assert_eq!(near("rnu.jobs").as_deref(), Some("run.jobs"));
        assert_eq!(
            near("ranks.captian.agent").as_deref(),
            Some("ranks.captain.agent")
        );
        assert_eq!(near("run.heron"), None);
        let known = unknown_key(&Key::parse("messages.size").unwrap()).known;
        assert_eq!(known, ["inline"]);
    }

    proptest! {
        #[test]
        fn a_shown_key_reads_back(path in prop::collection::vec("\\PC*|[ -~]*", 1..4)) {
            let key = Key(path);
            prop_assert_eq!(Key::parse(&key.to_string()), Some(key));
        }
    }
}
