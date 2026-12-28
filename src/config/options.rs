//! The keys that exist, read from the schema of the configuration types.

use std::sync::LazyLock;

use serde_json::Value;

use crate::domain::keyboard;
use crate::domain::path_pattern::PathPattern;
use crate::domain::rank::Rank;

/// A test in `types.rs` generates this file.
const SCHEMA: &str = include_str!("../../assets/config.schema.json");

/// The word for the name that varies in a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Rank,
    Action,
    Path,
    Session,
    Check,
}

impl Word {
    fn from_text(text: &str) -> Option<Self> {
        match text {
            "<rank>" => Some(Self::Rank),
            "<action>" => Some(Self::Action),
            "<path>" => Some(Self::Path),
            "<session>" => Some(Self::Session),
            "<id>" => Some(Self::Check),
            _ => None,
        }
    }

    /// The word as a part of a key. A name with other signs than letters needs
    /// the quotes in a file.
    const fn text(self) -> &'static str {
        match self {
            Self::Rank => "<rank>",
            Self::Action => "<action>",
            Self::Path => "\"<path>\"",
            Self::Session => "<session>",
            Self::Check => "\"<id>\"",
        }
    }

    /// Every name that this word stands for, where the program knows them all.
    pub fn names(self) -> Option<Vec<&'static str>> {
        match self {
            Self::Rank => Some(Rank::ALL.map(Rank::name).into()),
            Self::Action => Some(keyboard::action_names().collect()),
            Self::Path | Self::Session | Self::Check => None,
        }
    }

    pub fn takes(self, name: &str) -> bool {
        self.names().map_or_else(
            || self != Self::Path || PathPattern::parse(name).is_ok(),
            |names| names.contains(&name),
        )
    }
}

/// One part of the path to a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Name(&'static str),
    Varies(Word),
}

impl Part {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Name(name) => name,
            Self::Varies(word) => word.text(),
        }
    }

    pub fn takes(self, name: &str) -> bool {
        match self {
            Self::Name(own) => own == name,
            Self::Varies(word) => word.takes(name),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Default {
    None,
    Value(Value),
    /// No fixed value, but this text about it. It can be the name of the key
    /// that gives the value.
    Text(&'static str),
}

/// One key, with a word for each part that varies.
#[derive(Clone, Debug)]
pub struct Setting {
    pub path: Vec<Part>,
    pub kind: &'static str,
    pub accepted: Option<&'static str>,
    pub default: Default,
    pub meaning: &'static str,
}

impl Setting {
    pub fn name(&self) -> String {
        let parts: Vec<&str> = self.path.iter().map(|part| part.text()).collect();
        parts.join(".")
    }

    pub fn takes(&self, path: &[String]) -> bool {
        self.path.len() == path.len() && self.starts_with(path)
    }

    /// Whether these names are the first parts of this key.
    pub fn starts_with(&self, path: &[String]) -> bool {
        self.path.len() >= path.len()
            && self
                .path
                .iter()
                .zip(path)
                .all(|(part, name)| part.takes(name))
    }

    /// The path of the key whose value counts where this one has none.
    pub fn fallback(&self) -> Option<Vec<String>> {
        let Default::Text(text) = self.default else {
            return None;
        };
        let target = settings().iter().find(|setting| setting.name() == text)?;
        Some(
            target
                .path
                .iter()
                .map(|part| part.text().to_owned())
                .collect(),
        )
    }

    /// Whether only a section of a project holds this key.
    pub fn is_of_a_project(&self) -> bool {
        self.path.first() == Some(&Part::Name("projects"))
    }
}

/// Every key that a file can hold, in the order of the types.
pub fn settings() -> &'static [Setting] {
    static ALL: LazyLock<Vec<Setting>> = LazyLock::new(|| {
        static TEXT: LazyLock<Value> =
            LazyLock::new(|| serde_json::from_str(SCHEMA).unwrap_or_default());
        let mut all = Vec::new();
        collect(&[], &TEXT, &TEXT, &mut all);
        all
    });
    &ALL
}

/// Add each setting below a table. `field` holds the words of the program about
/// the table, and `schema` holds its form.
fn collect(path: &[Part], field: &'static Value, schema: &'static Value, all: &mut Vec<Setting>) {
    let below = |part: Part| [path, &[part]].concat();
    if let Some(word) = field["x-word"].as_str().and_then(Word::from_text) {
        let inner = &schema["additionalProperties"];
        let path = below(Part::Varies(word));
        if inner["properties"].is_object() {
            collect(&path, inner, inner, all);
        } else {
            all.push(setting(path, field, inner, None));
        }
        return;
    }
    for (name, inner) in schema["properties"].as_object().into_iter().flatten() {
        let path = below(Part::Name(name));
        if inner["properties"].is_object() || inner["x-word"].is_string() {
            collect(&path, inner, inner, all);
        } else if let Some(ranks) = inner["x-ranks"].as_array() {
            // The key does not vary with the rank, so it names each one.
            for rank in ranks.iter().filter_map(Value::as_str) {
                let named = |part: &Part| match part {
                    Part::Varies(Word::Rank) => Part::Name(rank),
                    part => *part,
                };
                let path = path.iter().map(named).collect();
                all.push(setting(path, inner, inner, inner.get("default")));
            }
        } else {
            all.push(setting(path, inner, inner, inner.get("default")));
        }
    }
}

fn setting(
    path: Vec<Part>,
    field: &'static Value,
    schema: &'static Value,
    fixed: Option<&Value>,
) -> Setting {
    let default = match (&field["x-default"], fixed) {
        (Value::Null, None | Some(Value::Null)) => Default::None,
        (Value::String(text), _) => Default::Text(text),
        (Value::Null, Some(value)) | (value, _) => Default::Value(value.clone()),
    };
    // An optional value has the type `null` too.
    let kind = match &schema["type"] {
        Value::Array(kinds) => &kinds[0],
        kind => kind,
    };
    let kind = match (field["x-type"].as_str(), kind.as_str()) {
        (Some(own), _) => own,
        (None, Some("array")) => "list of strings",
        (None, kind) => kind.unwrap_or("string"),
    };
    let accepted = field["x-accepted"]
        .as_str()
        .or_else(|| (kind == "boolean").then_some("true, false"));
    Setting {
        path,
        kind,
        accepted,
        default,
        meaning: field["description"].as_str().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_setting_says_what_it_takes() {
        for setting in settings() {
            let name = setting.name();
            assert!(!setting.meaning.is_empty(), "{name}");
            assert!(!setting.meaning.contains(['\n', '\t']), "{name}");
            assert!(setting.accepted.is_some(), "{name}");
        }
    }

    #[test]
    fn a_key_falls_back_only_to_a_known_one() {
        let of = |name: &str| {
            let setting = settings().iter().find(|one| one.name() == name).unwrap();
            setting.fallback()
        };
        let path = |text: &str| Some(text.split('.').map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(of("ranks.<rank>.agent"), path("agents.default"));
        assert_eq!(of("ranks.<rank>.sandbox"), path("sandbox.default"));
        assert_eq!(of("ranks.<rank>.quiet"), None);
        assert_eq!(of("general.home"), None);
    }
}
