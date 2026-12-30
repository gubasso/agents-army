//! The profiles: one file for each agent, terminal, and desktop. A file of the user
//! replaces the shipped one with its name.

pub mod agent;
pub mod desktop;
mod fields;
pub mod terminal;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use serde::de::DeserializeOwned;

use super::problem::Problem;
use crate::adapters::files;
use crate::adapters::folders::Folders;
use fields::{Field, Given};

/// What a profile can hold.
pub trait Profile: DeserializeOwned {
    /// The folder of the files in the configuration folder.
    const FOLDER: &'static str;
    /// The names and the texts of the shipped profiles.
    const SHIPPED: &'static [(&'static str, &'static str)];
    const FIELDS: &'static [Field];
    /// Name each field that is missing or that needs another one.
    fn check(given: &mut Given<'_>);
}

/// A profile by its name.
#[derive(Debug)]
pub struct Loaded<T> {
    pub name: String,
    /// The file of the user, or `None` for a shipped profile.
    pub file: Option<String>,
    /// The profile, or each of its mistakes.
    pub content: Result<T, Vec<Problem>>,
}

/// The file of the user for a profile of this name, which can be missing.
pub fn file_of<T: Profile>(folders: &Folders, name: &str) -> PathBuf {
    folders.config.join(T::FOLDER).join(format!("{name}.toml"))
}

/// Load a profile, or `None` where no file and no shipped one has the name.
pub fn load<T: Profile>(folders: &Folders, name: &str) -> Option<Loaded<T>> {
    let path = file_of::<T>(folders, name);
    let file = path.display().to_string();
    let (origin, text) = match files::read(&path, files::BY_HAND) {
        Ok(Some(text)) => (Some(file), Ok(text)),
        Ok(None) => {
            let shipped = T::SHIPPED.iter().find(|(own, _)| *own == name)?;
            (None, Ok(shipped.1.as_bytes().to_vec()))
        }
        Err(error) => {
            let message = format!("the file cannot be read: {error}");
            let fix = "put a file there that this user can read";
            let problem = Problem::of_everything(&file, None, message, fix);
            (
                Some(file.clone()),
                Err(vec![problem.of_the_users_of(&file)]),
            )
        }
    };
    let content = text.and_then(|text| {
        let origin = origin.clone().unwrap_or_else(|| format!("shipped {name}"));
        fields::read::<T>(&origin, &text)
    });
    Some(Loaded {
        name: name.to_owned(),
        file: origin,
        content,
    })
}

/// The programs in a field of the file of the user, whatever else is wrong there.
pub fn programs_in<T: Profile>(folders: &Folders, name: &str, field: &str) -> Option<Vec<String>> {
    let text = files::read(&file_of::<T>(folders, name), files::BY_HAND);
    fields::programs(&text.ok()??, field)
}

/// The programs in a field of the shipped profile.
pub fn shipped_programs<T: Profile>(name: &str, field: &str) -> Option<Vec<String>> {
    let shipped = T::SHIPPED.iter().find(|(own, _)| *own == name)?;
    fields::programs(shipped.1.as_bytes(), field)
}

/// The names of all profiles, in the order of the alphabet.
pub fn names<T: Profile>(folders: &Folders) -> Vec<String> {
    let shipped = T::SHIPPED.iter().map(|(name, _)| (*name).to_owned());
    let mut names: BTreeSet<String> = shipped.collect();
    // A folder that is missing or closed holds no profile that counts.
    let entries = fs::read_dir(folders.config.join(T::FOLDER));
    for entry in entries.into_iter().flatten().flatten() {
        let name = entry.file_name().into_string().ok();
        let name = name.as_deref().and_then(|name| name.strip_suffix(".toml"));
        names.extend(name.filter(|name| is_name(name)).map(str::to_owned));
    }
    names.into_iter().collect()
}

/// Whether a text can name a profile, which is the name of its file without the
/// end.
pub fn is_name(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('.') && !text.contains(['/', '\0'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::template::{fill, with_options};

    fn folders(root: &std::path::Path) -> Folders {
        Folders {
            home: root.join("home"),
            config: root.join("config"),
            state: root.join("state"),
            data: root.join("data"),
        }
    }

    #[test]
    fn each_shipped_profile_is_right() {
        for (name, text) in agent::Agent::SHIPPED {
            let content = fields::read::<agent::Agent>(name, text.as_bytes());
            assert!(content.is_ok(), "{name}: {content:?}");
        }
        for (name, text) in terminal::Terminal::SHIPPED {
            let content = fields::read::<terminal::Terminal>(name, text.as_bytes());
            assert!(content.is_ok(), "{name}: {content:?}");
        }
        for (name, text) in desktop::Desktop::SHIPPED {
            let content = fields::read::<desktop::Desktop>(name, text.as_bytes());
            assert!(content.is_ok(), "{name}: {content:?}");
        }
    }

    fn shipped(name: &str) -> toml::Table {
        let mut all = agent::Agent::SHIPPED.iter();
        toml::from_str(all.find(|(own, _)| *own == name).unwrap().1).unwrap()
    }

    /// The words of a command.
    fn words(profile: &toml::Table, field: &str) -> Vec<String> {
        profile[field].clone().try_into().unwrap()
    }

    /// Whether a profile needs no word about a field that it does not have.
    fn needs_no_word(profile: &toml::Table, path: &str) -> bool {
        // No ability: the name of the program, a check of the version, and a
        // place where no text can reach the agent in time.
        let no_ability = [
            "version.lowest",
            "version.args",
            "message.longest",
            "process",
            "cannot",
            "message.answers.needs_user",
            "message.answers.ended",
        ];
        // These belong to another field, and the check of a profile asks for them.
        let parts = [
            ("conversation.user", "conversation.author"),
            ("conversation.agent", "conversation.author"),
            ("conversation.text", "conversation.author"),
            ("tools.path", "tools.edit"),
            ("tools.deny", "tools.edit"),
            ("fields.tool", "tools.edit"),
            ("message.args", "message.when_idle"),
            ("status.args", "status"),
            ("status.list", "status"),
            ("status.conversation", "status"),
            ("status.state", "status"),
            ("status.waiting", "status"),
            ("status.idle", "status"),
            ("status.live", "status"),
        ];
        let whole = parts.iter().find(|(part, _)| *part == path);
        let is_gap = |whole: &str| words(profile, "cannot").iter().any(|gap| gap == whole);
        let has_menu = profile.get("tools").and_then(|tools| tools.get("menu"));
        let way = profile["message"]["way"].as_str().unwrap();
        // The rest of a table that tells the state needs no word.
        let has_status = profile.get("status").is_some();
        no_ability.contains(&path)
            || (has_status && ["status.list", "status.live"].contains(&path))
            || whole.is_some_and(|(_, whole)| is_gap(whole))
            // The settings can report a turn that the user stopped as `turn_ended`.
            || path == "events.interrupted"
            // Only the way `event` does not reach an idle session.
            || (path == "message.when_idle" && way != "event")
            // With the way `wait`, the agent starts the command itself, and the command
            // brings the text of the end of a turn too.
            || (["message.args", "message.answers.turn_ended"].contains(&path)
                && profile["message"].get("when_idle").and_then(toml::Value::as_str)
                    == Some("wait"))
            // The tool gives this kind of wait too.
            || (path == "waits.menu" && has_menu.is_some())
    }

    // VERIFIES agents:gap-is-stated
    #[test]
    fn each_ability_is_in_a_shipped_profile_or_in_its_gaps() {
        for (name, _) in agent::Agent::SHIPPED {
            let profile = shipped(name);
            let cannot = words(&profile, "cannot");
            for path in agent::Agent::FIELDS.iter().map(|field| field.path) {
                let mut parts = path.split('.');
                let first = profile.get(parts.next().unwrap());
                let has = parts.fold(first, |value, part| value?.get(part)).is_some();
                let is_stated = cannot.iter().any(|gap| gap == path);
                assert!(!(has && is_stated), "{name}: `{path}` stands twice");
                assert!(
                    has || is_stated || needs_no_word(&profile, path),
                    "{name}: nothing about `{path}`"
                );
            }
        }
    }

    // VERIFIES agents:gap-is-stated
    #[test]
    fn each_gap_of_a_shipped_profile_tells_what_happens() {
        for (name, text) in agent::Agent::SHIPPED {
            let agent = fields::read::<agent::Agent>(name, text.as_bytes()).unwrap();
            let gaps = agent.gaps();
            for own in &agent.cannot {
                // Without the author of an entry, no entry has to be left out.
                let has_no_author = agent.conversation_form().is_none();
                let is_told = gaps.iter().any(|gap| gap.ability == own)
                    || (own == "conversation.skip" && has_no_author);
                assert!(is_told, "{name}: `{own}`");
            }
            for gap in gaps {
                let own = agent.cannot.iter().any(|own| own == gap.ability);
                assert!(own, "{name}: `{}`", gap.ability);
            }
        }
    }

    // VERIFIES messages:idle-session-wakes-up
    #[test]
    fn the_settings_of_claude_code_start_the_waiting_command() {
        for name in ["claude", "claude-session"] {
            let profile = shipped(name);
            assert_eq!(profile["message"]["when_idle"].as_str(), Some("wait"));
            let text = profile["settings"]["text"].as_str().unwrap();
            let settings: serde_json::Value = serde_json::from_str(text).unwrap();
            for (event, entries) in settings["hooks"].as_object().unwrap() {
                let all = entries[0]["hooks"].as_array().unwrap();
                let starts = |command: &str| all.iter().find(|hook| hook["command"] == command);
                let wait = starts("agents-army message wait --exit-code 2");
                let is_place = ["SessionStart", "Stop"].contains(&event.as_str());
                assert_eq!(wait.is_some(), is_place, "{name}: {event}");
                let Some(wait) = wait else { continue };
                assert_eq!(wait["asyncRewake"], true, "{name}: {event}");
                let timeout = wait["timeout"].as_u64().unwrap();
                // Claude Code shortens a longer time to this one.
                assert_eq!(timeout, 2_147_483, "{name}: {event}");
            }
        }
    }

    // VERIFIES messages:idle-session-wakes-up
    #[test]
    fn each_shipped_agent_wakes_up_or_states_the_gap() {
        for (name, _) in agent::Agent::SHIPPED {
            let profile = shipped(name);
            let message = &profile["message"];
            let when_idle = message.get("when_idle").and_then(toml::Value::as_str);
            let settings = profile["settings"]["text"].as_str().unwrap();
            let starts_it = settings.contains("agents-army message wait")
                || settings.contains(r#""agents-army", ["message", "wait"]"#);
            assert_eq!(when_idle == Some("wait"), starts_it, "{name}");
            let is_a_command = message["way"].as_str() == Some("command");
            let is_a_gap = words(&profile, "cannot").contains(&"message.when_idle".to_owned());
            assert_eq!(is_a_command || starts_it, !is_a_gap, "{name}");
        }
    }

    /// Both programs that start Claude Code edit a notebook through another field.
    #[test]
    fn each_tool_that_edits_a_file_has_a_field_for_its_path() {
        for name in ["claude", "claude-session"] {
            let tools = shipped(name)["tools"].as_table().unwrap().clone();
            assert_eq!(words(&tools, "edit"), ["Edit", "Write", "NotebookEdit"]);
            let paths = ["tool_input.file_path", "tool_input.notebook_path"];
            assert_eq!(words(&tools, "path"), paths);
        }
    }

    // VERIFIES sessions:brief-is-the-first-message
    #[test]
    fn no_option_of_the_user_takes_the_message() {
        let more = ["--add-dir", "/x"].map(str::to_owned);
        let message = "--resume=old\n--\nDo the work.";
        for (name, _) in agent::Agent::SHIPPED {
            let start = words(&shipped(name), "start");
            let filled = fill(
                &start,
                &[("name", "one"), ("rules", ""), ("message", message)],
            );
            let command = with_options(&start, &filled, &more).unwrap();
            assert_eq!(command.last().unwrap(), message, "{name}");
            let place = command.iter().position(|word| *word == more[0]).unwrap();
            assert_eq!(command[place + 1], more[1]);
            // The next word is an option, which ends the values before it.
            assert!(command[place + 2].starts_with("--"), "{command:?}");
            let before = &command[command.len() - 2];
            assert!(before == "--" || before.contains('='), "{command:?}");
            if name.ends_with("-session") {
                assert_eq!(command[0], "--");
            }
        }
    }

    #[test]
    fn a_profile_of_a_wrapper_has_the_words_of_its_agent_behind_its_own() {
        for (wrapper, agent) in [("claude-session", "claude"), ("codex-session", "codex")] {
            let (own, inner) = (shipped(wrapper), shipped(agent));
            for field in ["start", "resume"] {
                let own = words(&own, field);
                assert_eq!(own[0], "--");
                assert_eq!(own[1..], words(&inner, field)[..]);
            }
            for field in ["events", "fields", "waits", "skills"] {
                assert_eq!(own[field], inner[field], "{wrapper}: {field}");
            }
        }
        let own = shipped("claude-session");
        assert!(!toml::to_string(&own).unwrap().contains("--settings"));
        let paths = ["claude", "claude.exe", "~/.local/share/claude/versions/*"];
        assert_eq!(words(&own, "process"), paths);
        assert_eq!(
            words(&shipped("codex-session"), "process"),
            ["codex-session", "codex", "codex.js"]
        );
        // A message goes to Codex as every other command that names a conversation.
        let [own, inner] = ["codex-session", "codex"].map(|name| shipped(name)["message"].clone());
        assert_eq!(own["way"].as_str(), Some("command"));
        let words =
            |message: &toml::Value| -> Vec<String> { message["args"].clone().try_into().unwrap() };
        assert_eq!(words(&own)[0], "--");
        assert_eq!(words(&own)[1..], words(&inner)[..]);
        assert_eq!(own["answers"], inner["answers"]);
        let version = shipped("codex-session")["version"].clone();
        assert_eq!(version["args"].as_array().unwrap().len(), 1);
    }

    /// Each text for the settings calls the program with an event that the
    /// profile has.
    #[test]
    fn the_settings_report_each_event_of_the_profile() {
        for (name, _) in agent::Agent::SHIPPED {
            let profile = shipped(name);
            let text = profile["settings"]["text"].as_str().unwrap();
            for (event, own) in profile["events"].as_table().unwrap() {
                let own = own.as_str().unwrap();
                assert!(text.contains(own), "{name}: no `{own}`");
                let calls = [format!("event {event}\""), format!("tell(\"{event}\"")];
                assert!(
                    calls.iter().any(|call| text.contains(call)),
                    "{name}: {event}"
                );
            }
            let file = profile["settings"]["file"].as_str().unwrap();
            if file.contains(".json") {
                assert!(serde_json::from_str::<serde_json::Value>(text).is_ok());
            } else if file.contains(".toml") {
                assert!(toml::from_str::<toml::Table>(text).is_ok());
            }
        }
    }

    // VERIFIES messages:message-arrives-once
    #[test]
    fn no_text_goes_into_an_event_where_claude_code_ignores_it() {
        for name in ["claude", "claude-session"] {
            let profile = shipped(name);
            let settings = profile["settings"]["text"].as_str().unwrap();
            let settings: serde_json::Value = serde_json::from_str(settings).unwrap();
            for (ignores, own) in [("StopFailure", "turn_ended"), ("Interrupt", "interrupted")] {
                let hooks = settings["hooks"][ignores][0]["hooks"].as_array().unwrap();
                assert_eq!(hooks.len(), 1, "{name} {ignores}");
                let command = hooks[0]["command"].as_str().unwrap();
                let event = command.strip_prefix("agents-army event ").unwrap();
                assert_eq!(event, own, "{name} {ignores}");
                assert!(profile["message"]["answers"].get(event).is_none());
            }
        }
    }

    #[test]
    fn a_file_adds_a_name_and_a_broken_one_keeps_its_name() {
        let home = tempfile::tempdir().unwrap();
        let folders = folders(home.path());
        let shipped = names::<agent::Agent>(&folders);
        assert_eq!(shipped.len(), agent::Agent::SHIPPED.len());
        let folder = folders.config.join("agents");
        fs::create_dir_all(&folder).unwrap();
        for file in ["robin.toml", ".hidden.toml", "notes.md"] {
            fs::write(folder.join(file), "start = 1").unwrap();
        }
        fs::create_dir(folder.join("heron.toml")).unwrap();
        let mut expected = shipped;
        expected.extend(["heron".to_owned(), "robin".to_owned()]);
        expected.sort();
        assert_eq!(names::<agent::Agent>(&folders), expected);
        assert!(load::<agent::Agent>(&folders, "nobody").is_none());
        for name in ["robin", "heron"] {
            let loaded = load::<agent::Agent>(&folders, name).unwrap();
            let file = folder.join(format!("{name}.toml")).display().to_string();
            let problems = loaded.content.unwrap_err();
            assert!(problems.iter().all(|problem| problem.stops == file));
            assert_eq!(loaded.file, Some(file));
        }
    }
}
