//! The keys that `config.toml` can hold.
//!
//! These types are the one source of the keys: the check reads each value with
//! them, and a test writes `assets/config.schema.json` from them, which
//! `config options` prints. The comment of a field is its meaning there. Beside
//! the words of JSON Schema, a field can carry these ones:
//!
//! - `x-type`: the type, where the one of JSON Schema says less.
//! - `x-accepted`: the accepted values.
//! - `x-default`: the default. A string is a text that describes it.
//! - `x-word`: the word for the name that varies in a table.
//! - `x-ranks`: the only ranks that have the key.

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use super::profile::is_name;
use crate::domain::duration::Duration;
use crate::domain::enabled::{Enabled, is_id};
use crate::domain::keyboard::{self, Key, Prefix};
use crate::domain::path_pattern::{ProjectPath, is_full};
use crate::domain::rank::Rank;

#[derive(Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    agents: Agents,
    #[cfg_attr(test, schemars(with = "BTreeMap<String, RankTable>", extend("x-word" = "<rank>")))]
    ranks: Ranks,
    general: General,
    places: Places,
    messages: Messages,
    refresh: Refresh,
    inbox: Inbox,
    run: Run,
    scripts: Scripts,
    #[cfg_attr(test, schemars(with = "BTreeMap<String, Project>", extend("x-word" = "<path>")))]
    projects: BTreeMap<ProjectPath, Project>,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Agents {
    /// Each agent that a session can use, with the command that starts it.
    #[cfg_attr(test, schemars(extend(
        "x-type" = "list of tables",
        "x-accepted" = "one or more tables with `id`, `command`, and an optional `profile`",
    )))]
    list: Vec<Enabled>,
    /// The agent of each session that no other key gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Option<String>", extend(
        "x-accepted" = "the id of an agent in `agents.list`",
        "x-default" = "the first entry of `agents.list`",
    )))]
    default: Option<Id>,
}

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct Ranks(BTreeMap<Rank, RankTable>);

#[derive(Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct RankTable {
    /// The agent of the sessions of this rank.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Option<String>", extend(
        "x-accepted" = "the id of an agent in `agents.list`",
        "x-default" = "agents.default",
    )))]
    agent: Option<Id>,
    /// More arguments for the agent of this rank.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(extend(
        "x-accepted" = "arguments of the agent of that rank",
        "x-default" = [],
    )))]
    args: Option<Vec<String>>,
    /// Whether the agent of this rank shows no notifications of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(extend(
        "x-default" = "true for captain, lieutenant, and worker, else false",
    )))]
    quiet: Option<bool>,
    /// Whether a session of this rank can edit the files of its project.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(extend(
        "x-default" = false,
        "x-ranks" = ["captain", "lieutenant"],
    )))]
    edits: Option<bool>,
}

#[derive(Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct General {
    /// The folder where the general, a colonel, and their aides work.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Option<String>", extend(
        "x-type" = "path",
        "x-accepted" = "a folder that starts with `/` or `~/`",
        "x-default" = "$XDG_DATA_HOME/agents-army/home",
    )))]
    home: Option<Folder>,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Places {
    /// The terminal where a session opens in a tab.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Option<String>", extend(
        "x-accepted" = "the name of a profile",
        "x-default" = "the first profile, in the order of the alphabet, whose action list ends with 0, else none",
    )))]
    terminal: Option<Profile>,
    /// The program that places the windows on the desktops.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Option<String>", extend("x-accepted" = "the name of a profile")))]
    desktop: Option<Profile>,
    /// The programs in the first tab of a new window.
    #[cfg_attr(test, schemars(extend(
        "x-accepted" = "editor, shell, or a command. An empty list opens no such tab",
    )))]
    first_tab: Vec<String>,
    /// The desktop of each session that no other key gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Option<String>", extend("x-accepted" = "the name of a desktop")))]
    default: Option<Desktop>,
    /// The desktop of the session with this name.
    #[cfg_attr(test, schemars(with = "BTreeMap<String, String>", extend(
        "x-word" = "<session>",
        "x-accepted" = "the name of a desktop",
    )))]
    sessions: BTreeMap<String, Desktop>,
    /// The desktop of the sessions of this rank.
    #[cfg_attr(test, schemars(with = "BTreeMap<String, String>", extend(
        "x-word" = "<rank>",
        "x-accepted" = "the name of a desktop",
    )))]
    ranks: BTreeMap<Rank, Desktop>,
    /// The desktop of the sessions of this project. The path can hold `*`.
    #[cfg_attr(test, schemars(with = "BTreeMap<String, String>", extend(
        "x-word" = "<path>",
        "x-accepted" = "the name of a desktop",
    )))]
    projects: BTreeMap<ProjectPath, Desktop>,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Messages {
    /// The largest message that arrives whole, in bytes.
    #[cfg_attr(test, schemars(extend("x-accepted" = "0 or more")))]
    inline: u64,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Refresh {
    /// The size of the context, in tokens, after which a session gets one notice.
    #[cfg_attr(test, schemars(extend("x-accepted" = "a number of tokens, or 0 for no notice")))]
    notice_at: u64,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Inbox {
    /// Whether the desktop shows a notification when something waits.
    notify: bool,
    /// The key before each key of the output of a script.
    #[cfg_attr(test, schemars(with = "String", extend("x-accepted" = "a key with ctrl or alt")))]
    prefix: Prefix,
    /// The key of this action in the dashboard.
    #[cfg_attr(test, schemars(with = "BTreeMap<String, String>", extend(
        "x-word" = "<action>",
        "x-accepted" = "a key that no other action of the view has",
        "x-default" = "the first key of the action in its table",
    )))]
    keys: BTreeMap<String, Key>,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Run {
    /// How many scripts run side by side.
    #[cfg_attr(test, schemars(extend("x-accepted" = "1 or more")))]
    jobs: NonZeroU32,
    /// The time limit of each command that has no limit of its own.
    #[cfg_attr(test, schemars(with = "String", extend(
        "x-type" = "duration",
        "x-accepted" = "a duration, such as 90s, 30m, or 2h",
    )))]
    command_timeout: Duration,
    /// The files whose changes show before a script starts.
    #[cfg_attr(test, schemars(extend("x-accepted" = "patterns in the syntax of gitignore")))]
    watch: Vec<String>,
    /// The variables of the desktop session that each script and session gets.
    #[cfg_attr(test, schemars(with = "Vec<String>", extend("x-accepted" = "names of variables")))]
    variables: Vec<Variable>,
}

#[derive(Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Scripts {
    /// The level of this check of a script.
    #[cfg_attr(test, schemars(with = "BTreeMap<String, String>", extend(
        "x-word" = "<id>",
        "x-accepted" = "error, warning, off",
        "x-default" = "the level of the check",
    )))]
    checks: BTreeMap<String, CheckLevel>,
}

#[derive(Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct Project {
    /// The agent of the sessions of this project. Only one section counts, so a key that `~/Projects/shop` lacks never comes from the section `*`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Option<String>", extend(
        "x-accepted" = "the id of an agent in `agents.list`",
    )))]
    agent: Option<Id>,
    #[cfg_attr(test, schemars(with = "BTreeMap<String, RankTable>", extend("x-word" = "<rank>")))]
    ranks: BTreeMap<Rank, RankTable>,
    run: RunOfAProject,
}

#[derive(Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(default, deny_unknown_fields)]
struct RunOfAProject {
    /// The files of this project whose changes show before a script starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(extend(
        "x-accepted" = "patterns in the syntax of gitignore",
        "x-default" = "run.watch",
    )))]
    watch: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum CheckLevel {
    Error,
    Warning,
    Off,
}

/// A text of a certain form.
macro_rules! text {
    ($(#[$about:meta])* $name:ident, $takes:expr) => {
        $(#[$about])*
        #[derive(Clone, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        struct $name(String);

        impl TryFrom<String> for $name {
            type Error = &'static str;

            fn try_from(text: String) -> Result<Self, &'static str> {
                let takes: fn(&str) -> bool = $takes;
                if takes(&text) {
                    Ok(Self(text))
                } else {
                    Err(concat!("no ", stringify!($name)))
                }
            }
        }

        impl From<$name> for String {
            fn from(text: $name) -> Self {
                text.0
            }
        }
    };
}

text! {
    /// The name of a variable of the environment.
    Variable, |name| {
        let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
        let first = name.bytes().next();
        first.is_some_and(|byte| !byte.is_ascii_digit()) && name.bytes().all(is_word)
    }
}

text! {
    /// The id of an entry of `agents.list`.
    Id, is_id
}

text! {
    /// The name of a profile, which is the name of its file without the end.
    Profile, is_name
}

text! {
    /// The name of a desktop. Only the desktop knows which ones exist.
    Desktop, |name| !name.is_empty()
}

text! {
    /// A folder that means the same in each place where the program runs.
    Folder, is_full
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|word| (*word).to_owned()).collect()
}

impl Default for Agents {
    fn default() -> Self {
        Self {
            list: vec![Enabled {
                id: "claude".to_owned(),
                command: words(&["claude"]),
                profile: None,
            }],
            default: None,
        }
    }
}

impl Default for Ranks {
    fn default() -> Self {
        let table = |rank: Rank| RankTable {
            args: Some(Vec::new()),
            quiet: Some(rank.is_quiet()),
            edits: rank.is_coordinator().then_some(false),
            ..RankTable::default()
        };
        Self(Rank::ALL.map(|rank| (rank, table(rank))).into())
    }
}

impl Default for Places {
    fn default() -> Self {
        Self {
            terminal: None,
            desktop: None,
            first_tab: words(&["editor", "shell"]),
            default: None,
            sessions: BTreeMap::new(),
            ranks: BTreeMap::new(),
            projects: BTreeMap::new(),
        }
    }
}

impl Default for Messages {
    fn default() -> Self {
        Self { inline: 4000 }
    }
}

impl Default for Refresh {
    fn default() -> Self {
        Self { notice_at: 200_000 }
    }
}

impl Default for Inbox {
    fn default() -> Self {
        Self {
            notify: true,
            prefix: Prefix::default(),
            keys: keyboard::first_keys(),
        }
    }
}

impl Default for Run {
    fn default() -> Self {
        const JOBS: NonZeroU32 = NonZeroU32::new(4).unwrap();
        const TIMEOUT: NonZeroU32 = NonZeroU32::new(10).unwrap();
        let variables = [
            "SSH_AUTH_SOCK",
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XAUTHORITY",
            "DBUS_SESSION_BUS_ADDRESS",
        ];
        Self {
            jobs: JOBS,
            command_timeout: Duration::from_minutes(TIMEOUT),
            watch: Vec::new(),
            variables: variables.map(|name| Variable(name.to_owned())).into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use schemars::generate::SchemaSettings;

    use super::*;

    /// `just schema` writes the file. Without it, this test fails when the file
    /// differs from the types.
    #[test]
    fn schema_is_current() {
        let settings = SchemaSettings::draft2020_12().with(|settings| {
            settings.inline_subschemas = true;
        });
        let schema = settings.into_generator().into_root_schema_for::<Config>();
        let text = serde_json::to_string_pretty(&schema).unwrap() + "\n";
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/config.schema.json");
        if std::env::var_os("WRITE_SCHEMA").is_some() {
            std::fs::write(file, text).unwrap();
        } else {
            assert_eq!(
                text,
                std::fs::read_to_string(file).unwrap(),
                "run `just schema`"
            );
        }
    }
}
