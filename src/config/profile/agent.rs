//! The profile of an agent. It holds all that the program knows about one.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::Profile;
use super::fields::{Field, Given, Takes};
use crate::domain::process::last_part;
use crate::domain::session::Event;

/// The fields of a profile that the program uses. The check knows each field of
/// the contract.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Agent {
    pub start: Vec<String>,
    #[serde(default)]
    pub cannot: Vec<String>,
    /// The name that the agent gives to each event.
    #[serde(default)]
    events: BTreeMap<String, String>,
    #[serde(default)]
    fields: Fields,
    #[serde(default)]
    conversation: Conversation,
    process: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct Fields {
    conversation: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct Conversation {
    files: Option<String>,
}

impl Agent {
    /// Whether the agent reports this event.
    pub fn reports(&self, event: Event) -> bool {
        self.events.contains_key(event.name())
    }

    /// Whether the agent reports the start and the end of each turn.
    pub fn tells_turns(&self) -> bool {
        self.reports(Event::Prompt) && self.reports(Event::TurnEnded)
    }

    /// Whether an event can end the state `starting`.
    pub fn tells_its_start(&self) -> bool {
        self.reports(Event::Started) || self.reports(Event::Prompt)
    }

    /// The path of the field with the id of the conversation in an event.
    pub fn conversation_field(&self) -> Option<&str> {
        self.fields.conversation.as_deref()
    }

    /// The path of the files with a conversation.
    pub fn conversation_files(&self) -> Option<&str> {
        self.conversation.files.as_deref()
    }

    /// The names of the program of a running agent.
    pub fn process(&self) -> Vec<String> {
        let own = || vec![last_part(&self.start[0]).to_owned()];
        self.process.clone().unwrap_or_else(own)
    }
}

const fn field(path: &'static str, takes: Takes) -> Field {
    Field { path, takes }
}

impl Profile for Agent {
    const FOLDER: &'static str = "agents";
    const SHIPPED: &'static [(&'static str, &'static str)] = &[
        ("claude", include_str!("../../../assets/agents/claude.toml")),
        (
            "claude-session",
            include_str!("../../../assets/agents/claude-session.toml"),
        ),
        ("codex", include_str!("../../../assets/agents/codex.toml")),
        (
            "codex-session",
            include_str!("../../../assets/agents/codex-session.toml"),
        ),
        ("pi", include_str!("../../../assets/agents/pi.toml")),
    ];
    const FIELDS: &'static [Field] = &[
        field("start", Takes::Command),
        field("resume", Takes::Command),
        field("quiet", Takes::List),
        field("version.lowest", Takes::Text),
        field("version.command", Takes::Command),
        field(
            "message.way",
            Takes::OneOf(&["event", "command", "terminal"]),
        ),
        field("message.command", Takes::Command),
        field("message.answers.started", Takes::Text),
        field("message.answers.prompt", Takes::Text),
        field("message.answers.tool", Takes::Text),
        field("message.answers.needs_user", Takes::Text),
        field("message.answers.turn_ended", Takes::Text),
        field("message.answers.ended", Takes::Text),
        field("message.answers.compacted", Takes::Text),
        field("message.when_idle", Takes::OneOf(&["command", "terminal"])),
        field("conversation.files", Takes::Path),
        field("conversation.context_tokens", Takes::TextOrList),
        field("conversation.author", Takes::Text),
        field("conversation.user", Takes::List),
        field("conversation.agent", Takes::List),
        field("conversation.text", Takes::Text),
        field("conversation.skip", Takes::List),
        field("input_line", Takes::Pattern),
        field("events.started", Takes::Text),
        field("events.prompt", Takes::Text),
        field("events.tool", Takes::Text),
        field("events.needs_user", Takes::Text),
        field("events.turn_ended", Takes::Text),
        field("events.ended", Takes::Text),
        field("events.compacted", Takes::Text),
        field("settings.file", Takes::Path),
        field("settings.text", Takes::Text),
        field("tools.edit", Takes::List),
        field("tools.path", Takes::TextOrList),
        field("tools.menu", Takes::List),
        field("tools.deny", Takes::Text),
        field("fields.conversation", Takes::Text),
        field("fields.tool", Takes::Text),
        field("fields.wait", Takes::Text),
        field("waits.permission", Takes::List),
        field("waits.dialog", Takes::List),
        field("waits.menu", Takes::List),
        field("process", Takes::Programs),
        field("skills", Takes::Path),
        field("cannot", Takes::Abilities),
    ];

    fn check(given: &mut Given<'_>) {
        given.must_have("start");
        given.must_have("message.way");
        if given.is("message.way", "command") {
            given.needs("message.way", "message.command");
        } else if given.is("message.way", "event") {
            given.needs("message.way", "message.answers");
        }
        if given.is("message.when_idle", "command") {
            given.needs("message.when_idle", "message.command");
        }
        for (because, path) in [
            ("version.lowest", "version.command"),
            ("conversation.context_tokens", "conversation.files"),
            ("conversation.author", "conversation.files"),
            ("conversation.author", "conversation.user"),
            ("conversation.author", "conversation.agent"),
            ("conversation.author", "conversation.text"),
            ("conversation.skip", "conversation.files"),
            ("settings", "settings.file"),
            ("settings", "settings.text"),
            ("tools.edit", "events.tool"),
            ("tools.edit", "tools.path"),
            ("tools.edit", "tools.deny"),
            ("tools.edit", "fields.tool"),
            ("tools.menu", "events.tool"),
            ("tools.menu", "tools.deny"),
            ("tools.menu", "fields.tool"),
            ("fields.wait", "waits"),
        ] {
            given.needs(because, path);
        }
        // The agent gives the id only after its start.
        given.refuses_the_word("start", "conversation");
        given.refuses_the_word("start", "reason");
    }
}

#[cfg(test)]
mod tests {
    use super::super::fields::read;
    use super::*;

    /// The smallest right profile.
    const SMALL: &str = "start = [\"robin\"]\nmessage.way = \"terminal\"\n";

    fn agent(text: &str) -> Agent {
        read("robin.toml", text.as_bytes()).unwrap_or_else(|error| panic!("{error:?}"))
    }

    /// The line and the message of each mistake.
    fn problems(text: &str) -> Vec<(Option<usize>, String)> {
        let problems = read::<Agent>("robin.toml", text.as_bytes()).err();
        let problems = problems.into_iter().flatten();
        problems
            .map(|problem| (problem.line, problem.message))
            .collect()
    }

    #[test]
    fn the_example_of_the_contract_is_right() {
        let contract = include_str!("../../../_docs/specs/SPEC-agents/interface-contract.md");
        let example = contract.split("```toml\n").nth(1).unwrap();
        let agent = agent(example.split("```\n").next().unwrap());
        assert_eq!(agent.start[0], "robin");
        assert_eq!(agent.cannot, ["input_line"]);
        assert_eq!(agent.conversation_field(), Some("session_id"));
        assert!(agent.reports(Event::TurnEnded));
        assert!(!agent.tells_turns());
        assert_eq!(agent.process(), ["robin"]);
    }

    #[test]
    fn each_mistake_has_its_line() {
        let text = format!("{SMALL}quiet = \"-q\"\n[events]\nstart = \"x\"\n");
        let found = problems(&text);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, Some(3));
        assert!(found[0].1.contains("a list of texts"), "{found:?}");
        assert_eq!(found[1].0, Some(5));
        assert!(found[1].1.contains("started, prompt"), "{found:?}");
    }

    #[test]
    fn a_field_that_needs_another_one_names_it() {
        for (more, missing) in [
            ("message.when_idle = \"command\"", "message.command"),
            ("version.lowest = \"1\"", "version.command"),
            ("conversation.skip = [\"x\"]", "conversation.files"),
            ("settings.file = \"~/x\"", "settings.text"),
            ("fields.wait = \"x\"", "waits"),
            (
                "tools.menu = [\"x\"]\ntools.deny = \"x\"\nfields.tool = \"x\"",
                "events.tool",
            ),
        ] {
            let found = problems(&format!("{SMALL}{more}\n"));
            assert_eq!(found.len(), 1, "{more}: {found:?}");
            assert_eq!(found[0].0, Some(3), "{found:?}");
            assert!(found[0].1.contains(&format!("`{missing}`")), "{found:?}");
        }
        let found = problems("message.way = \"command\"\n");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].1.contains("`start`"), "{found:?}");
        assert!(found[1].1.contains("`message.command`"), "{found:?}");
    }

    #[test]
    fn a_wrong_value_names_what_the_field_takes() {
        for (more, words) in [
            ("input_line = '^> (.*'", "regular expression"),
            ("input_line = '^> .*$'", "one group"),
            ("input_line = '(a)(b)'", "one group"),
            ("resume = []", "a program"),
            ("resume = [\"\"]", "a program"),
            ("message.when_idle = \"event\"", "command, terminal"),
            ("tools.path = []", "a list of texts"),
            ("cannot = [\"fly\"]", "`fly`"),
            ("conversation = 1", "a table"),
        ] {
            let found = problems(&format!("{SMALL}{more}\n"));
            assert_eq!(found.len(), 1, "{more}: {found:?}");
            assert!(found[0].1.contains(words), "{more}: {found:?}");
        }
        let with_no_value = "start = [\"robin\", \"{conversation}\"]\nmessage.way = \"terminal\"";
        assert!(problems(with_no_value)[0].1.contains("{conversation}"));
        let each = "cannot = [\"resume\", \"waits\", \"tool\", \"conversation.skip\"]";
        assert_eq!(problems(&format!("{SMALL}{each}")), []);
    }

    #[test]
    fn a_secret_never_shows() {
        let token = ["ghp", "_", "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo"].concat();
        for text in [
            format!("{SMALL}quiet = [\"--key={token}\"]"),
            format!("{SMALL}quiet = \"{token}\""),
            format!("{SMALL}quiet = [\"{token}\""),
        ] {
            let found = problems(&text);
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(!found[0].1.contains(&token), "{found:?}");
        }
    }

    #[test]
    fn a_profile_names_the_program_that_runs() {
        assert_eq!(agent(SMALL).process(), ["robin"]);
        let own = agent("start = [\"/opt/robin/robin.js\"]\nmessage.way = \"terminal\"\n");
        assert_eq!(own.process(), ["robin.js"]);
        let paths = "process = [\"robin\", \"~/.robin/versions/*\"]";
        let paths = agent(&format!("{SMALL}{paths}"));
        assert_eq!(paths.process(), ["robin", "~/.robin/versions/*"]);
        for wrong in ["bin/robin", "robin/*", "ro*"] {
            let found = problems(&format!("{SMALL}process = [\"{wrong}\"]"));
            assert_eq!(found.len(), 1, "{wrong}: {found:?}");
            assert_eq!(found[0].0, Some(3));
        }
    }
}
