//! The profile of an agent. It holds all that the program knows about one.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Profile;
use super::fields::{Field, Given, Takes};
use crate::domain::agent_status::Form as StatusForm;
use crate::domain::conversation::{Form, field as field_of};
use crate::domain::gap::{Gap, gaps};
use crate::domain::run::Sight;
use crate::domain::soldier::Event;
use crate::domain::template::{Word, fill, fill_json, takes_more};
use crate::domain::version::Version as Lowest;
use crate::domain::wait::WaitKind;

/// The fields of a profile that the program uses. The check knows each field of
/// the contract.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Agent {
    /// The arguments that start a soldier.
    pub start: Vec<String>,
    resume: Option<Vec<String>>,
    /// The arguments that turn its notifications off.
    #[serde(default)]
    pub quiet: Vec<String>,
    #[serde(default)]
    pub cannot: Vec<String>,
    /// The name that the agent gives to each event.
    #[serde(default)]
    events: BTreeMap<String, String>,
    #[serde(default)]
    fields: Fields,
    #[serde(default)]
    conversation: Conversation,
    /// The names or the paths of the program of a running agent.
    pub process: Vec<String>,
    #[serde(default)]
    tools: Tools,
    #[serde(default)]
    waits: Waits,
    pub settings: Option<Settings>,
    pub version: Option<Version>,
    #[serde(default)]
    message: Message,
    input_line: Option<String>,
    status: Option<Status>,
    skills: Option<String>,
}

/// The lowest version that works, and the arguments that print the version.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Version {
    pub lowest: Option<Lowest>,
    pub args: Vec<String>,
}

/// One way of a message to the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// With the answer to an event.
    Event,
    /// Through a command of the agent.
    Command,
    /// Printed by a command that waits in the background, whose end wakes the agent.
    Wait,
}

/// How a message arrives.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct Message {
    /// Without it, the soldier reads each message itself.
    way: Option<Way>,
    args: Option<Vec<String>>,
    when_idle: Option<Way>,
    longest: Option<usize>,
    #[serde(default)]
    answers: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct Fields {
    conversation: Option<String>,
    tool: Option<String>,
    wait: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct Conversation {
    files: Option<String>,
    context_tokens: Option<Value>,
    author: Option<String>,
    user: Vec<String>,
    agent: Vec<String>,
    text: Option<String>,
    skip: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct Tools {
    edit: Vec<String>,
    menu: Vec<String>,
    deny: Option<String>,
}

/// The values that mean each kind of wait.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct Waits {
    permission: Vec<String>,
    dialog: Vec<String>,
    menu: Vec<String>,
}

/// How the program asks the agent for the state of its sessions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Status {
    args: Vec<String>,
    list: Option<String>,
    conversation: String,
    state: String,
    waiting: Vec<String>,
    live: Option<toml::Table>,
}

/// The text that the agent needs, and its file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub file: String,
    pub text: String,
}

impl Agent {
    /// Whether the agent reports this event.
    pub fn reports(&self, event: Event) -> bool {
        self.events.contains_key(event.name())
    }

    /// What the program sees of the turns of this agent.
    pub fn sight(&self) -> Sight {
        let has_a_status = self.status.is_some();
        Sight {
            sees_an_end: has_a_status || self.reports(Event::TurnEnded),
            needs_no_event: has_a_status || self.conversation.files.is_some(),
        }
    }

    /// Whether an event tells that a turn started.
    fn tells_a_start(&self) -> bool {
        self.reports(Event::Started) || self.reports(Event::Prompt)
    }

    /// Whether a turn is over when the file of its conversation stays as it is. Where
    /// the file tells its authors, an agent that reports only the end of a turn can
    /// still work.
    pub fn is_over_when_quiet(&self) -> bool {
        self.conversation.author.is_none() || self.tells_a_start()
    }

    /// The path of the field with the id of the conversation in an event.
    pub fn conversation_field(&self) -> Option<&str> {
        self.fields.conversation.as_deref()
    }

    /// Whether the agent reports anything at all.
    pub fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    /// The kind of wait that an event tells, or `None` where it tells none.
    pub fn wait_in(&self, event: Event, report: &Value) -> Option<WaitKind> {
        let word = |path: &Option<String>| field_of(report, path.as_deref()?)?.as_str();
        let has = |all: &[String], word: &str| all.iter().any(|one| one == word);
        match event {
            Event::Tool => word(&self.fields.tool)
                .filter(|tool| has(&self.tools.menu, tool))
                .map(|_| WaitKind::Menu),
            Event::NeedsUser => {
                let word = word(&self.fields.wait)?;
                let kinds = [
                    (&self.waits.permission, WaitKind::Permission),
                    (&self.waits.dialog, WaitKind::Dialog),
                    (&self.waits.menu, WaitKind::Menu),
                ];
                let mut kinds = kinds.into_iter();
                kinds
                    .find(|(values, _)| has(values, word))
                    .map(|(_, kind)| kind)
            }
            _ => None,
        }
    }

    /// The way of a message now, or `None` where the soldier reads each one itself.
    /// `a_turn_runs` is false also where nobody knows it.
    pub fn way(&self, a_turn_runs: bool) -> Option<Way> {
        match self.message.when_idle {
            Some(way) if self.message.way == Some(Way::Event) && !a_turn_runs => Some(way),
            _ => self.message.way,
        }
    }

    /// The arguments that give a message to the agent.
    pub fn message_args(&self, words: &[Word<'_>]) -> Option<Vec<String>> {
        Some(fill(self.message.args.as_ref()?, words))
    }

    /// The answer to an event that adds a text to the context of the agent, or
    /// `None` where this event carries none.
    pub fn answer(&self, event: Event, text: &str) -> Option<String> {
        let answer = self.message.answers.get(event.name())?;
        Some(fill_json(answer, ("message", text)))
    }

    /// How many bytes the agent takes whole from the answer to an event, or
    /// `None` where the profile knows no limit.
    pub const fn longest_answer(&self) -> Option<usize> {
        self.message.longest
    }

    /// The answer to an event that denies a tool.
    pub fn denial(&self, reason: &str) -> Option<String> {
        Some(fill_json(self.tools.deny.as_ref()?, ("reason", reason)))
    }

    /// How to read a conversation, where the profile tells who wrote an entry.
    pub fn conversation_form(&self) -> Option<Form> {
        let own = &self.conversation;
        Some(Form {
            author: own.author.clone()?,
            user: own.user.clone(),
            agent: own.agent.clone(),
            text: own.text.clone()?,
            skip: own.skip.clone(),
        })
    }

    /// The arguments that print the state of the running sessions, and how to read it.
    pub fn status(&self) -> Option<(&[String], StatusForm)> {
        let own = self.status.as_ref()?;
        let mut live = own.live.iter().flatten();
        let live = live
            .next()
            .map(|(name, value)| (name.clone(), value.clone()));
        let form = StatusForm {
            list: own.list.clone(),
            conversation: own.conversation.clone(),
            state: own.state.clone(),
            waiting: own.waiting.clone(),
            live,
        };
        Some((&own.args, form))
    }

    /// The path of the files with a conversation.
    pub fn conversation_files(&self) -> Option<&str> {
        self.conversation.files.as_deref()
    }

    /// What the agent cannot do.
    pub fn gaps(&self) -> Vec<&'static Gap> {
        gaps(|ability| self.can(ability))
    }

    /// Whether the agent has an ability: an event, or a field of its profile.
    fn can(&self, ability: &str) -> bool {
        let (conversation, fields) = (&self.conversation, &self.fields);
        match ability {
            "resume" => self.resume.is_some(),
            "quiet" => !self.quiet.is_empty(),
            "message.way" => self.message.way.is_some(),
            // Each other way reaches an idle soldier, and with no way this is no gap of its
            // own.
            "message.when_idle" => {
                self.message.way != Some(Way::Event) || self.message.when_idle.is_some()
            }
            "message.answers.prompt" => self.message.answers.contains_key("prompt"),
            "message.answers.compacted" => self.message.answers.contains_key("compacted"),
            "input_line" => self.input_line.is_some(),
            "settings" => self.settings.is_some(),
            "conversation.files" => conversation.files.is_some(),
            "conversation.context_tokens" => conversation.context_tokens.is_some(),
            "conversation.author" => conversation.author.is_some(),
            "conversation.skip" => !conversation.skip.is_empty(),
            "fields.conversation" => fields.conversation.is_some(),
            "fields.wait" => fields.wait.is_some(),
            "tools.edit" => !self.tools.edit.is_empty(),
            "tools.menu" => !self.tools.menu.is_empty(),
            "waits.permission" => !self.waits.permission.is_empty(),
            "waits.dialog" => !self.waits.dialog.is_empty(),
            // A tool of the agent tells a menu too.
            "waits.menu" => !self.waits.menu.is_empty() || !self.tools.menu.is_empty(),
            "skills" => self.skills.is_some(),
            "status" => self.status.is_some(),
            event => self.events.contains_key(event),
        }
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
        field("start", Takes::Arguments),
        field("resume", Takes::Arguments),
        field("quiet", Takes::List),
        field("version.lowest", Takes::Version),
        field("version.args", Takes::Arguments),
        field("message.way", Takes::OneOf(&["event", "command"])),
        field("message.args", Takes::Arguments),
        field("message.answers.started", Takes::Text),
        field("message.answers.prompt", Takes::Text),
        field("message.answers.tool", Takes::Text),
        field("message.answers.needs_user", Takes::Text),
        field("message.answers.turn_ended", Takes::Text),
        field("message.answers.ended", Takes::Text),
        field("message.answers.compacted", Takes::Text),
        field("message.when_idle", Takes::OneOf(&["command", "wait"])),
        field("message.longest", Takes::Count),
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
        field("events.interrupted", Takes::Text),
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
        field("status.args", Takes::Arguments),
        field("status.list", Takes::Text),
        field("status.conversation", Takes::Text),
        field("status.state", Takes::Text),
        field("status.waiting", Takes::List),
        field("status.idle", Takes::List),
        field("status.live", Takes::Pair),
        field("process", Takes::Programs),
        field("skills", Takes::Path),
        field("cannot", Takes::Abilities),
    ];

    fn check(given: &mut Given<'_>) {
        given.must_have("start");
        given.must_have("process");
        if given.is("message.way", "command") {
            given.needs("message.way", "message.args");
        } else if given.is("message.way", "event") {
            given.needs("message.way", "message.answers");
        }
        if given.is("message.when_idle", "command") {
            given.needs("message.when_idle", "message.args");
        }
        for (because, path) in [
            ("version.lowest", "version.args"),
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
            ("status", "status.args"),
            ("status.args", "status.conversation"),
            ("status.args", "status.state"),
            ("status.args", "status.waiting"),
        ] {
            given.needs(because, path);
        }
        // No place in the arguments is safe for these ones.
        let start = given.value("start").and_then(toml::Value::as_array);
        let start = start.into_iter().flatten().filter_map(toml::Value::as_str);
        let start: Vec<String> = start.map(str::to_owned).collect();
        if given.has("quiet") && !takes_more(&start) {
            let why = "`quiet` has no safe place in `start`, because its arguments can take the \
                       message as their value";
            let fix = "put `--` or an option of the form `--option=value` before `{message}` in \
                       `start`";
            given.refuse("quiet", why, fix);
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
    const SMALL: &str = "start = []\nprocess = [\"robin\"]\n# Nothing more.\n";

    fn agent(text: &str) -> Agent {
        read("robin.toml", text.as_bytes()).unwrap_or_else(|error| panic!("{error:?}"))
    }

    #[test]
    fn a_profile_holds_no_command() {
        let found = problems(&format!("{SMALL}version.command = [\"robin\"]\n"));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].1.contains("lowest, args"), "{found:?}");
        // Nobody can guess the name of a running agent.
        let found = problems("start = []\n");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].1.contains("`process`"), "{found:?}");
    }

    // VERIFIES agents:missing-events-are-found
    #[test]
    fn a_quiet_file_ends_a_turn_where_nothing_else_tells_it() {
        let with = |event: &str, authors: &str| {
            let files = "conversation.files = \"~/x/{conversation}\"\n";
            let field = "fields.conversation = \"id\"\n";
            let events = format!("[events]\n{event} = \"Now\"\n");
            agent(&format!("{SMALL}{files}{authors}{field}{events}")).is_over_when_quiet()
        };
        let authors = "conversation.author = \"role\"\nconversation.user = [\"user\"]\n\
                       conversation.agent = [\"agent\"]\nconversation.text = \"text\"\n";
        assert!(!with("turn_ended", authors));
        assert!(with("prompt", authors));
        assert!(with("turn_ended", ""));
    }

    // VERIFIES agents:profile-adds-an-agent
    #[test]
    fn the_arguments_of_quiet_need_a_safe_place() {
        let with = |start: &str| {
            let rest = SMALL.replace("start = []", &format!("start = {start}"));
            problems(&format!("quiet = [\"-q\"]\n{rest}"))
        };
        for right in [
            "[]",
            "[\"-m={message}\"]",
            "[\"--\", \"{message}\"]",
            "[\"--x=1\", \"{message}\"]",
        ] {
            assert_eq!(with(right), [], "{right}");
        }
        for wrong in ["[\"{message}\"]", "[\"-a\", \"{message}\"]"] {
            let found = with(wrong);
            assert_eq!(found.len(), 1, "{wrong}: {found:?}");
            assert!(found[0].1.contains("`quiet`"), "{found:?}");
        }
    }

    #[test]
    fn the_lowest_version_holds_a_number() {
        let with =
            |lowest: &str| format!("{SMALL}[version]\nlowest = \"{lowest}\"\nargs = [\"-v\"]\n");
        for right in ["1", "1.4.0", "v2.0", "1.4.0-rc1", "robin 1.4.0"] {
            assert_eq!(problems(&with(right)), [], "{right}");
        }
        for wrong in ["", "new", "."] {
            let found = problems(&with(wrong));
            assert_eq!(found.len(), 1, "{wrong}: {found:?}");
            assert_eq!(found[0].0, Some(5), "{found:?}");
            assert!(found[0].1.contains("`version.lowest`"), "{found:?}");
        }
    }

    #[test]
    fn a_running_agent_has_the_name_or_the_path_of_its_program() {
        let with =
            |process: &str| SMALL.replace("process = [\"robin\"]", &format!("process = {process}"));
        let right = agent(&with("[\"robin\", \"~/.robin/versions/*\"]"));
        assert_eq!(right.process, ["robin", "~/.robin/versions/*"]);
        for wrong in ["[]", "[\"bin/robin\"]", "[\"robin/*\"]", "[\"ro*\"]"] {
            let found = problems(&with(wrong));
            assert_eq!(found.len(), 1, "{wrong}: {found:?}");
            assert!(found[0].1.contains("`process`"), "{found:?}");
        }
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
        let contract = include_str!("../../../docs/specs/SPEC-agents/interface-contract.md");
        let example = contract.split("```toml\n").nth(1).unwrap();
        let agent = agent(example.split("```\n").next().unwrap());
        assert_eq!(agent.start[0], "--name={name}");
        assert_eq!(agent.cannot, ["input_line"]);
        assert_eq!(agent.conversation_field(), Some("session_id"));
        assert!(agent.reports(Event::TurnEnded));
        let sight = agent.sight();
        assert!(sight.sees_an_end && sight.needs_no_event);
        assert_eq!(agent.process, ["robin"]);
    }

    // VERIFIES soldiers:soldier-has-its-own-name
    #[test]
    fn a_shipped_profile_gives_the_name_at_each_start() {
        for (id, text) in Agent::SHIPPED {
            let profile = agent(text);
            let has_an_option = ["claude", "claude-session", "pi"].contains(id);
            for words in [&profile.start, profile.resume.as_ref().unwrap()] {
                let words = words.join(" ");
                let names = words.contains("--name={name}") || words.contains("--name {name}");
                assert_eq!(names, has_an_option, "{id}: {words}");
            }
        }
    }

    // VERIFIES soldiers:list-shows-the-real-state
    #[test]
    fn a_profile_says_what_the_program_sees_of_a_turn() {
        let end = "events.turn_ended = \"x\"\n";
        let files = "conversation.files = \"~/x/{conversation}\"\n";
        let status = "status.args = [\"list\"]\nstatus.conversation = \"id\"\n\
                      status.state = \"state\"\nstatus.waiting = [\"asks\"]\n";
        for (more, sees_an_end, needs_no_event) in [
            (String::new(), false, false),
            (end.to_owned(), true, false),
            (files.to_owned(), false, true),
            (format!("{end}{files}"), true, true),
            (status.to_owned(), true, true),
        ] {
            let expected = Sight {
                sees_an_end,
                needs_no_event,
            };
            assert_eq!(agent(&format!("{SMALL}{more}")).sight(), expected, "{more}");
        }
    }

    #[test]
    fn each_mistake_has_its_line() {
        let text = format!("{SMALL}quiet = \"-q\"\n[events]\nstart = \"x\"\n");
        let found = problems(&text);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, Some(4));
        assert!(found[0].1.contains("a list of texts"), "{found:?}");
        assert_eq!(found[1].0, Some(6));
        assert!(found[1].1.contains("started, prompt"), "{found:?}");
    }

    #[test]
    fn a_field_that_needs_another_one_names_it() {
        for (more, missing) in [
            ("message.when_idle = \"command\"", "message.args"),
            ("version.lowest = \"1\"", "version.args"),
            ("conversation.skip = [\"x\"]", "conversation.files"),
            ("settings.file = \"~/x\"", "settings.text"),
            ("fields.wait = \"x\"", "waits"),
            ("status.idle = [\"x\"]", "status.args"),
            (
                "status.args = []\nstatus.conversation = \"x\"\nstatus.state = \"x\"",
                "status.waiting",
            ),
            (
                "tools.menu = [\"x\"]\ntools.deny = \"x\"\nfields.tool = \"x\"",
                "events.tool",
            ),
        ] {
            let found = problems(&format!("{SMALL}{more}\n"));
            assert_eq!(found.len(), 1, "{more}: {found:?}");
            assert_eq!(found[0].0, Some(4), "{found:?}");
            assert!(found[0].1.contains(&format!("`{missing}`")), "{found:?}");
        }
        let found = problems("message.way = \"command\"\n");
        assert_eq!(found.len(), 3, "{found:?}");
        for (found, field) in found.iter().zip(["start", "process", "message.args"]) {
            assert!(found.1.contains(&format!("`{field}`")), "{found:?}");
        }
    }

    // VERIFIES messages:message-arrives-once
    #[test]
    fn the_way_of_a_message_follows_the_turn() {
        let ways = |more: &str| {
            let agent = agent(&format!("start = []\nprocess = [\"robin\"]\n{more}"));
            (agent.way(true), agent.way(false))
        };
        let answers = "message.answers.prompt = \"{message}\"\n";
        let event = format!("message.way = \"event\"\n{answers}");
        assert_eq!(ways(&event), (Some(Way::Event), Some(Way::Event)));
        let wait = format!("{event}message.when_idle = \"wait\"\n");
        assert_eq!(ways(&wait), (Some(Way::Event), Some(Way::Wait)));
        let command = "message.way = \"command\"\nmessage.args = []\n";
        let same = (Some(Way::Command), Some(Way::Command));
        assert_eq!(ways(command), same);
        // The field is for the way `event` alone.
        let both = format!("{command}message.when_idle = \"wait\"\n");
        assert_eq!(ways(&both), same);
        assert_eq!(ways(""), (None, None));
        assert_eq!(ways(answers), (None, None));
    }

    // VERIFIES agents:agents-stay-quiet
    #[test]
    fn quiet_needs_a_safe_place() {
        let with = |start: &str| {
            problems(&format!(
                "{}quiet = [\"-q\"]\n",
                SMALL.replace("[]", &format!("[{start}]"))
            ))
        };
        for safe in [
            "\"--\", \"{message}\"",
            "\"--name={name}\", \"{message}\"",
            "\"--text={message}\"",
            "\"--rules\", \"{rules}\"",
        ] {
            assert_eq!(with(safe), [], "{safe}");
        }
        let found = with("\"--name\", \"{name}\", \"{message}\"");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, Some(4));
        assert!(found[0].1.contains("`quiet`"), "{found:?}");
        assert!(found[0].1.contains("`start`"), "{found:?}");
    }

    #[test]
    fn a_wrong_value_names_what_the_field_takes() {
        for (more, words) in [
            ("input_line = '^> (.*'", "regular expression"),
            ("input_line = '^> .*$'", "one group"),
            ("input_line = '(a)(b)'", "one group"),
            ("resume = \"--continue\"", "a list of texts"),
            ("resume = [1]", "a list of texts"),
            ("message.when_idle = \"event\"", "command, wait"),
            ("message.when_idle = \"terminal\"", "command, wait"),
            ("message.way = \"terminal\"", "event, command"),
            ("tools.path = []", "a list of texts"),
            ("message.longest = 0", "a whole number from 1"),
            ("message.longest = \"9000\"", "a whole number from 1"),
            ("cannot = [\"fly\"]", "`fly`"),
            ("conversation = 1", "a table"),
            ("status.live = \"yes\"", "one field and its value"),
            ("status.live = {}", "one field and its value"),
            (
                "status.live = { a = \"x\", b = \"y\" }",
                "one field and its value",
            ),
            ("status.live = { a = [true] }", "one field and its value"),
            ("status.live = { a = nan }", "one field and its value"),
        ] {
            let found = problems(&format!("{SMALL}{more}\n"));
            assert_eq!(found.len(), 1, "{more}: {found:?}");
            assert!(found[0].1.contains(words), "{more}: {found:?}");
        }
        let with_no_value = SMALL.replace("[]", "[\"{conversation}\"]");
        assert!(problems(&with_no_value)[0].1.contains("{conversation}"));
        let each = "cannot = [\"resume\", \"waits\", \"tool\", \"conversation.skip\"]";
        assert_eq!(problems(&format!("{SMALL}{each}")), []);
    }

    // VERIFIES agents:profile-adds-an-agent
    #[test]
    fn the_value_of_a_running_entry_keeps_its_type() {
        let table = "status.args = [\"list\"]\nstatus.conversation = \"id\"\n\
                     status.state = \"state\"\nstatus.waiting = [\"asks\"]\n";
        let live = |value: &str| {
            let agent = agent(&format!(
                "{SMALL}{table}status.live = {{ run = {value} }}\n"
            ));
            let (args, form) = agent.status().unwrap();
            assert_eq!(args, ["list"]);
            form.live.unwrap()
        };
        let own = |value: toml::Value| ("run".to_owned(), value);
        assert_eq!(live("\"yes\""), own("yes".into()));
        assert_eq!(live("\"true\""), own("true".into()));
        assert_eq!(live("true"), own(true.into()));
        assert_eq!(live("false"), own(false.into()));
        assert_eq!(live("1"), own(1.into()));
        assert_eq!(live("0.5"), own(0.5.into()));
        assert_eq!(
            agent(&format!("{SMALL}{table}")).status().unwrap().1.live,
            None
        );
        assert_eq!(agent(SMALL).status(), None);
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

    // VERIFIES agents:stuck-soldier-is-noticed
    #[test]
    fn the_profile_says_what_a_wait_is() {
        let own = agent(&format!(
            "{SMALL}events.tool = \"t\"\ntools.menu = [\"ask\"]\ntools.deny = \"no\"\n\
             fields.tool = \"call.name\"\nfields.wait = \"why\"\nwaits.permission = [\"run\", \"write\"]\n\
             waits.dialog = [\"trust\"]\n"
        ));
        let tool = |text: &str| own.wait_in(Event::Tool, &serde_json::from_str(text).unwrap());
        assert_eq!(tool(r#"{"call": {"name": "ask"}}"#), Some(WaitKind::Menu));
        assert_eq!(tool(r#"{"call": {"name": "run"}}"#), None);
        assert_eq!(tool(r#"{"call": "ask"}"#), None);
        let wait = |text: &str| own.wait_in(Event::NeedsUser, &serde_json::from_str(text).unwrap());
        assert_eq!(wait(r#"{"why": "write"}"#), Some(WaitKind::Permission));
        assert_eq!(wait(r#"{"why": "trust"}"#), Some(WaitKind::Dialog));
        for text in [r#"{"why": "ask"}"#, r#"{"why": 1}"#, "{}", "null", "[]"] {
            assert_eq!(wait(text), None, "{text}");
        }
        assert!(own.has_events());
        let none = agent(SMALL);
        assert!(!none.has_events());
        assert_eq!(none.wait_in(Event::NeedsUser, &Value::Null), None);
    }
}
