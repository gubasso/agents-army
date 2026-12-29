//! A coding agent with no language model: its profile, and one that runs.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use rustix::process::Signal;
use serde_json::Value;

use super::output::Output;
use super::process::signal;
use super::protocol::{Answer, Doing, Order, Wait};
use super::server::Fake;
use super::wait::{SOON, look_until, wait_for};

/// How a message of the program arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// At once, through `<agent> queue <conversation> <message>`.
    Command,
    /// With the answer to the next event.
    Event,
    /// With the answer to an event, and typed into the terminal while no turn runs.
    EventOrTerminal,
    /// With the answer to an event. While no turn runs, `agents-army message wait`
    /// waits in the background, and its end wakes the agent up.
    EventOrWait,
    /// Typed into the terminal.
    Terminal,
}

/// The arguments that start a session, and the ones that continue it.
const START: &str = "start = [\"--name={name}\", \"--rules={rules}\", \"--\", \"{message}\"]\n";
const RESUME: &str =
    "resume = [\"--resume={conversation}\", \"--name={name}\", \"--rules={rules}\"]\n";

const STATUS: &str = r#"
[status]
args = ["list", "--json"]
list = "sessions"
conversation = "id"
state = "state"
waiting = ["asks"]
live = { alive = "yes" }
"#;

/// The profile of a fake agent, which the test writes as a normal file.
#[derive(Clone, Debug)]
pub struct AgentProfile {
    pub name: String,
    way: Way,
    lacks: Vec<String>,
    settings_installed: bool,
    tokens_in_two_fields: bool,
    path_in_two_fields: bool,
    /// The table `status`, or an empty text.
    status: &'static str,
    process: Vec<String>,
}

const EVENTS: [(&str, &str); 7] = [
    ("started", "on_start"),
    ("prompt", "on_prompt"),
    ("tool", "on_tool"),
    ("needs_user", "on_permission"),
    ("turn_ended", "on_stop"),
    ("ended", "on_end"),
    ("compacted", "on_compact"),
];

impl AgentProfile {
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            way: Way::Command,
            lacks: Vec::new(),
            settings_installed: true,
            tokens_in_two_fields: false,
            path_in_two_fields: false,
            status: "",
            process: vec![name.to_owned()],
        }
    }

    #[must_use]
    pub const fn way(mut self, way: Way) -> Self {
        self.way = way;
        self
    }

    /// Leave out an ability: a field of the profile, such as `resume`,
    /// `input_line`, `waits`, or `conversation.skip`, or an event, such as
    /// `turn_ended`. The word `conversation.author` leaves out each field that
    /// tells who wrote an entry and what it holds, and `conversation` every
    /// field of that table.
    #[must_use]
    pub fn without(mut self, ability: &str) -> Self {
        self.lacks.push(ability.to_owned());
        self
    }

    /// The user did not install the settings, so the agent sends no event.
    #[must_use]
    pub const fn without_its_settings(mut self) -> Self {
        self.settings_installed = false;
        self
    }

    /// The profile names two fields that add up to the size of the context.
    #[must_use]
    pub const fn tokens_in_two_fields(mut self) -> Self {
        self.tokens_in_two_fields = true;
        self
    }

    /// The path of an edited file is in the field `target`, or else in `path`.
    #[must_use]
    pub const fn path_in_two_fields(mut self) -> Self {
        self.path_in_two_fields = true;
        self
    }

    /// The profile names the command that prints the states of the running
    /// sessions. The test writes its output to `~/.<name>/states.json`: a list
    /// `sessions`, whose entries hold `id`, `alive`, and `state`, which is `asks`
    /// during a wait for the user. With no such file, the command fails, and with
    /// an empty one, it gives no answer. `~/.<name>/states.calls` gets a line for
    /// each call, `terminal` or `no terminal`, for its stdin. The profile names no
    /// state in which no turn runs.
    #[must_use]
    pub const fn lists_its_sessions(mut self) -> Self {
        self.status = STATUS;
        self
    }

    /// The names and the paths of the program of a running agent. Without this,
    /// it is the name of the agent.
    #[must_use]
    pub fn process(mut self, names: &[&str]) -> Self {
        self.process = names.iter().map(|name| (*name).to_owned()).collect();
        self
    }

    fn has(&self, ability: &str) -> bool {
        !self.lacks.iter().any(|lack| lack == ability)
    }

    fn events(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        EVENTS.into_iter().filter(|(event, _)| self.has(event))
    }

    pub(super) fn settings(&self) -> Option<String> {
        let mut settings: BTreeMap<&str, String> = self
            .events()
            .map(|(event, own)| (own, format!("agents-army event {event}")))
            .collect();
        if self.way == Way::EventOrWait {
            for own in ["on_start_wait", "on_stop_wait"] {
                // The agent wakes up only after this exit code.
                let command = "agents-army message wait --exit-code 7".to_owned();
                settings.insert(own, command);
            }
        }
        self.settings_installed
            .then(|| serde_json::to_string_pretty(&settings).unwrap_or_default())
    }

    /// The table that tells how to read the files of a conversation.
    fn conversation_table(&self) -> String {
        let mut text = String::new();
        if !self.has("conversation") {
            return text;
        }
        let name = &self.name;
        let _ = writeln!(
            text,
            "\n[conversation]\nfiles = \"~/.{name}/sessions/{{conversation}}.jsonl\""
        );
        if self.has("conversation.context_tokens") {
            text += if self.tokens_in_two_fields {
                "context_tokens = [\"usage.new_tokens\", \"usage.known_tokens\"]\n"
            } else {
                "context_tokens = \"usage.total_tokens\"\n"
            };
        }
        if self.has("conversation.author") {
            text += "author = \"role\"\nuser = [\"user\", \"message\"]\n";
            text += "agent = [\"agent\"]\ntext = \"text\"\n";
        }
        if self.has("conversation.skip") {
            text += "skip = [\"summary\"]\n";
        }
        text
    }

    /// The text of `agents/<name>.toml`.
    #[must_use]
    pub fn toml(&self) -> String {
        let name = &self.name;
        let mut text = START.to_owned();
        if self.has("resume") {
            text += RESUME;
        }
        let _ = writeln!(text, "process = {:?}", self.process);
        if self.has("quiet") {
            text += "quiet = [\"--no-notifications\"]\n";
        }
        if !self.lacks.is_empty() {
            // The table is no ability, and each of its fields needs the files.
            let names: Vec<&str> = self
                .lacks
                .iter()
                .map(|lack| match lack.as_str() {
                    "conversation" => "conversation.files",
                    lack => lack,
                })
                .collect();
            let _ = writeln!(text, "cannot = {names:?}");
        }
        if self.has("input_line") {
            // A terminal cuts the space at the end of an empty input line.
            text += "input_line = '^> ?(.*)$'\n";
        }
        text += "\n[version]\nlowest = \"1.0.0\"\nargs = [\"--version\"]\n";
        text += "\n[message]\n";
        text += match self.way {
            Way::Command => "way = \"command\"\n",
            Way::Event => "way = \"event\"\n",
            Way::EventOrTerminal => "way = \"event\"\nwhen_idle = \"terminal\"\n",
            Way::EventOrWait => "way = \"event\"\nwhen_idle = \"wait\"\n",
            Way::Terminal => "way = \"terminal\"\n",
        };
        if self.way == Way::Command {
            text += "args = [\"queue\", \"{conversation}\", \"{message}\"]\n";
        }
        text += "\n[message.answers]\n";
        for (event, _) in self.events() {
            match event {
                "started" | "prompt" | "compacted" => {
                    let _ = writeln!(text, "{event} = '{{ \"context\": \"{{message}}\" }}'");
                }
                "turn_ended" => {
                    text += "turn_ended = '{ \"continue\": true, \"context\": \"{message}\" }'\n";
                }
                _ => {}
            }
        }
        text += &self.conversation_table();
        text += "\n[events]\n";
        for (event, own) in self.events() {
            let _ = writeln!(text, "{event} = \"{own}\"");
        }
        if self.has("tool") {
            text += "\n[tools]\nedit = [\"write_file\", \"edit_file\"]\nmenu = [\"ask_user\"]\n";
            text += if self.path_in_two_fields {
                "path = [\"input.target\", \"input.path\"]\n"
            } else {
                "path = \"input.path\"\n"
            };
            text += "deny = '{ \"allow\": false, \"reason\": \"{reason}\" }'\n";
        }
        text += "\n[fields]\nconversation = \"session_id\"\n";
        if self.has("tool") {
            text += "tool = \"tool_name\"\n";
        }
        if self.has("needs_user") && self.has("waits") {
            text += "wait = \"reason\"\n\n[waits]\n";
            for (kind, wait) in [
                ("permission", Wait::Permission),
                ("dialog", Wait::Dialog),
                ("menu", Wait::Menu),
            ] {
                let _ = writeln!(text, "{kind} = [\"{}\"]", wait.own_word());
            }
        }
        text += self.status;
        if let Some(settings) = self.settings() {
            let _ = writeln!(
                text,
                "\n[settings]\nfile = \"~/.{name}/hooks.json\"\ntext = '''\n{settings}\n'''"
            );
        }
        if self.has("skills") {
            // A key of the first level stands before each table.
            text.insert_str(0, &format!("skills = \"~/.{name}/skills\"\n"));
        }
        text
    }
}

/// One entry of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `rules`, `message` for a text of the program, `user`, `answer`,
    /// `agent` for a text to the user, `refusal`, or `command`.
    pub role: String,
    pub text: String,
}

/// A text, or the parts of one in a list.
fn whole_text(text: &Value) -> Option<String> {
    if let Some(text) = text.as_str() {
        return Some(text.to_owned());
    }
    let parts = text.as_array()?.iter();
    parts.map(|part| part["text"].as_str()).collect()
}

/// The id that `ask` and `script new` print.
#[track_caller]
fn printed_id(output: &Output) -> String {
    let output = output.clone().ok();
    let mut lines = output.stdout.lines();
    lines
        .find_map(|line| line.strip_prefix("id="))
        .unwrap_or_else(|| panic!("no line `id=` in {output}"))
        .to_owned()
}

/// An agent that a test drives. It belongs to one process, so a session that
/// restarted has another one.
#[derive(Clone)]
pub struct Agent {
    pub(super) fake: Fake,
}

impl Agent {
    /// The name of the agent program, such as `claude`.
    #[must_use]
    pub fn program(&self) -> &str {
        &self.fake.hello.name
    }

    #[must_use]
    pub fn pid(&self) -> i32 {
        self.fake.hello.pid
    }

    #[must_use]
    pub fn argv(&self) -> &[String] {
        &self.fake.hello.argv
    }

    /// The name of the session, from the option `--name` of the profile.
    #[must_use]
    pub fn session(&self) -> Option<&str> {
        self.argv()
            .iter()
            .take_while(|word| *word != "--")
            .find_map(|word| word.strip_prefix("--name="))
    }

    /// The folder where the agent started.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.fake.hello.dir
    }

    /// A variable of the environment of the agent.
    #[must_use]
    pub fn env(&self, name: &str) -> Option<&str> {
        self.fake.hello.env.get(name).map(String::as_str)
    }

    #[must_use]
    pub fn runs(&self) -> bool {
        self.fake.runs()
    }

    #[must_use]
    pub fn doing(&self) -> Doing {
        self.fake
            .shared()
            .agent
            .as_ref()
            .map_or(Doing::Starting, |state| state.doing)
    }

    /// How many turns ended in this process.
    #[must_use]
    pub fn turns(&self) -> u32 {
        self.fake
            .shared()
            .agent
            .as_ref()
            .map_or(0, |state| state.turns)
    }

    /// How many desktop notifications the agent showed itself.
    #[must_use]
    pub fn notifications(&self) -> u32 {
        self.fake.shared().notified
    }

    #[track_caller]
    #[must_use]
    pub fn conversation(&self) -> String {
        wait_for("conversation of the agent", || {
            let shared = self.fake.shared();
            shared
                .agent
                .as_ref()
                .map(|state| state.conversation.clone())
        })
    }

    #[track_caller]
    pub fn wait_until(&self, doing: Doing) -> &Self {
        wait_for(&format!("agent that is {doing:?}"), || {
            (self.doing() == doing).then_some(())
        });
        self
    }

    #[track_caller]
    pub fn wait_until_idle(&self) -> &Self {
        self.wait_until(Doing::Idle)
    }

    #[track_caller]
    pub fn wait_for_the_end(&self) {
        wait_for("end of the agent", || (!self.runs()).then_some(()));
    }

    /// The file of the conversation, line by line.
    fn lines(&self) -> Vec<Value> {
        let home = PathBuf::from(self.env("HOME").unwrap_or_default());
        let file = home
            .join(format!(".{}", self.program()))
            .join("sessions")
            .join(format!("{}.jsonl", self.conversation()));
        fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// What the agent knows: each text of its conversation, also of an earlier
    /// process, and after a compaction only what came since then.
    #[must_use]
    pub fn context(&self) -> Vec<Entry> {
        let lines = self.lines();
        let summary = lines.iter().rposition(|line| line["summary"] == true);
        lines[summary.map_or(0, |place| place + 1)..]
            .iter()
            .filter_map(|line| {
                Some(Entry {
                    role: line["role"].as_str()?.to_owned(),
                    text: whole_text(&line["text"])?,
                })
            })
            .collect()
    }

    /// The texts that the program gave to the agent, without the rules.
    #[must_use]
    pub fn messages(&self) -> Vec<String> {
        self.context()
            .into_iter()
            .filter(|entry| entry.role == "message")
            .map(|entry| entry.text)
            .collect()
    }

    /// The first text that the program gave to the agent.
    #[track_caller]
    #[must_use]
    pub fn first_message(&self) -> String {
        wait_for("first message", || self.messages().into_iter().next())
    }

    /// Wait for a message that holds a text. A message that the program typed
    /// into the terminal stands in the context as a text of the user.
    #[track_caller]
    #[must_use]
    pub fn wait_for_message(&self, text: &str) -> String {
        look_until(SOON, || {
            self.context()
                .into_iter()
                .filter(|entry| entry.role == "message" || entry.role == "user")
                .map(|entry| entry.text)
                .find(|message| message.contains(text))
        })
        .unwrap_or_else(|| {
            panic!(
                "no message with `{text}` reached the agent. It has: {:#?}",
                self.context()
            )
        })
    }

    /// The rules that the agent got at its last start.
    #[must_use]
    pub fn rules(&self) -> String {
        self.context()
            .into_iter()
            .rfind(|entry| entry.role == "rules")
            .map_or_else(String::new, |entry| entry.text)
    }

    /// Give a text to the agent, as its command `queue` does.
    pub(super) fn deliver(&self, text: &str) {
        self.fake.order(Order::Deliver {
            text: text.to_owned(),
        });
    }

    /// Run `agents-army` in the session, with the environment and in the folder
    /// of the agent.
    #[track_caller]
    #[must_use]
    pub fn run(&self, args: &[&str]) -> Output {
        self.start(args, "").wait()
    }

    #[track_caller]
    #[must_use]
    pub fn run_with_stdin(&self, args: &[&str], stdin: &str) -> Output {
        self.start(args, stdin).wait()
    }

    /// Ask the user a question with two options, and give its id.
    #[track_caller]
    #[must_use]
    pub fn ask(&self, question: &str) -> String {
        let words = [
            "ask",
            question,
            "--context",
            "Both ways work.",
            "--option",
            "the first way",
            "--option",
            "the second way",
        ];
        printed_id(&self.run(&words))
    }

    /// Send the user a script with one command, and give its id.
    #[track_caller]
    pub fn send_script(&self, slug: &str, command: &[&str]) -> String {
        let steps = format!("version: 1\nreason: \"The test.\"\nsteps:\n  - run: {command:?}\n");
        printed_id(&self.run_with_stdin(&["script", "new", slug, "-"], &steps))
    }

    /// Start `agents-army` in the session, and go on.
    #[track_caller]
    #[must_use]
    pub fn start(&self, args: &[&str], stdin: &str) -> Background {
        let mut argv = vec!["agents-army"];
        argv.extend(args);
        self.start_words(&argv, stdin)
    }

    /// Start another program in the session, and go on.
    #[track_caller]
    #[must_use]
    pub fn start_program(&self, argv: &[&str]) -> Background {
        self.start_words(argv, "")
    }

    /// Run another program in the session.
    #[track_caller]
    #[must_use]
    pub fn run_program(&self, argv: &[&str]) -> Output {
        self.start_words(argv, "").wait()
    }

    #[track_caller]
    fn start_words(&self, argv: &[&str], stdin: &str) -> Background {
        let argv: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
        let result = self.fake.send(Order::Run {
            argv: argv.clone(),
            stdin: stdin.to_owned(),
        });
        Background {
            argv,
            result,
            seen: RefCell::default(),
        }
    }

    /// The user writes to the agent, and the turn goes on until
    /// [`Agent::end_turn`].
    #[track_caller]
    pub fn start_turn(&self, text: &str) {
        self.fake.order(Order::StartTurn {
            text: text.to_owned(),
        });
    }

    /// End the turn. The program can end the agent at this event, as after a
    /// refresh, and that counts as the end of the turn too.
    #[track_caller]
    pub fn end_turn(&self) {
        let result = self.fake.send(Order::EndTurn).recv_timeout(SOON);
        assert_ne!(
            result,
            Err(mpsc::RecvTimeoutError::Timeout),
            "the turn of `{}` did not end",
            self.argv().join(" ")
        );
    }

    /// The agent writes a text to the user in its turn.
    #[track_caller]
    pub fn says_to_the_user(&self, text: &str) {
        self.says_in_parts(&[text]);
    }

    /// As [`Agent::says_to_the_user`]. Two or more parts stand in one entry of
    /// the conversation as a list of objects.
    #[track_caller]
    pub fn says_in_parts(&self, parts: &[&str]) {
        self.fake.order(Order::Say {
            parts: parts.iter().map(|part| (*part).to_owned()).collect(),
        });
    }

    /// Whether each turn that a message starts goes on until
    /// [`Agent::end_turn`]. Without it, such a turn ends at once.
    #[track_caller]
    pub fn long_turns(&self, on: bool) {
        self.fake.order(Order::LongTurns { on });
    }

    /// In the turn of the next message, run `agents-army` with these words.
    #[track_caller]
    pub fn on_next_message(&self, args: &[&str]) {
        let mut argv = vec!["agents-army".to_owned()];
        argv.extend(args.iter().map(|word| (*word).to_owned()));
        self.fake.order(Order::OnNextMessage { argv });
    }

    /// The agent waits for the user. The keys `y` and `n` end the wait. Its next
    /// event is the end of this turn, which comes at once, or with
    /// [`Agent::long_turns`] after [`Agent::end_turn`].
    #[track_caller]
    pub fn wait_for_the_user(&self, kind: Wait) {
        self.fake.order(Order::WaitForTheUser { kind });
    }

    /// Write a file with the edit tool. The result is the reason of a refusal.
    #[track_caller]
    #[must_use]
    pub fn edit_file(&self, path: &Path, content: &str) -> Option<String> {
        self.edit_file_of(&[("path", path)], content)
    }

    /// As [`Agent::edit_file`], with the fields that the event of the tool holds.
    /// The agent writes to the first path.
    #[track_caller]
    #[must_use]
    pub fn edit_file_of(&self, paths: &[(&str, &Path)], content: &str) -> Option<String> {
        let paths = paths.iter();
        let result = self.fake.order(Order::EditFile {
            paths: paths
                .map(|(field, path)| ((*field).to_owned(), (*path).to_owned()))
                .collect(),
            content: content.to_owned(),
        });
        result.as_str().map(str::to_owned)
    }

    /// Open a menu with the tool of the agent. The result is the reason of a
    /// refusal.
    #[track_caller]
    #[must_use]
    pub fn open_menu(&self) -> Option<String> {
        let result = self.fake.order(Order::OpenMenu);
        result.as_str().map(str::to_owned)
    }

    /// Shorten the context to nothing but the text of the program. The summary
    /// of the agent stands in the file as an entry of the user, with a field that
    /// the profile names in `conversation.skip`.
    #[track_caller]
    pub fn compact(&self) {
        self.fake.order(Order::Compact);
    }

    /// Record a size of the context in the file of the conversation.
    #[track_caller]
    pub fn set_context_tokens(&self, tokens: u64) {
        self.fake.order(Order::SetContextTokens { tokens });
    }

    /// Set the title of the terminal, as many agents do.
    #[track_caller]
    pub fn set_title(&self, text: &str) {
        self.fake.order(Order::SetTitle {
            text: text.to_owned(),
        });
    }

    /// End the agent as its own command for the end does.
    #[track_caller]
    pub fn end(&self) {
        self.fake.order(Order::End { code: 0 });
        self.wait_for_the_end();
    }

    /// Kill the agent, which then sends no event.
    #[track_caller]
    pub fn kill(&self) {
        signal(self.pid(), Signal::KILL);
        self.wait_for_the_end();
    }
}

/// A command that runs in a session while the test goes on.
pub struct Background {
    argv: Vec<String>,
    result: mpsc::Receiver<Value>,
    /// The result that [`Background::ended`] saw.
    seen: RefCell<Option<Value>>,
}

impl Background {
    /// Whether the command ended.
    #[must_use]
    pub fn ended(&self) -> bool {
        let mut seen = self.seen.borrow_mut();
        *seen = seen.take().or_else(|| self.result.try_recv().ok());
        seen.is_some()
    }

    /// Wait for the end of the command.
    #[track_caller]
    #[must_use]
    pub fn wait(self) -> Output {
        let result = self.seen.take().unwrap_or_else(|| {
            self.result
                .recv_timeout(super::world::COMMAND_LIMIT)
                .unwrap_or_else(|_| panic!("`{}` did not end", self.argv.join(" ")))
        });
        let answer: Answer = serde_json::from_value(result)
            .unwrap_or_else(|error| panic!("the result of a command: {error}"));
        Output::new(&self.argv, answer)
    }
}
