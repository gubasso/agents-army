//! A coding agent with no language model.
//!
//! It holds a conversation in `~/.<name>/sessions/<id>.jsonl`, sends the events
//! of its settings in `~/.<name>/hooks.json`, shows an input line on its
//! screen, and does in a turn what the test says.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::termios::{OptionalActions, tcgetattr, tcsetattr};
use serde_json::{Value, json};

use crate::link::{self, Sender};
use crate::protocol::{AgentState, Doing, Order, Role, ToFake, ToWorld, Wait};
use crate::roles;

/// The exit code of a command in the background that wakes the agent up.
const WAKES_UP: i32 = 7;

const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";

enum Input {
    Typed(String),
    Order(u64, Order),
    /// The command in the background ended with a text.
    Woken(String),
    TestEnded,
}

/// The command line of the agent.
#[derive(Default)]
struct Options {
    resume: Option<String>,
    rules: Option<String>,
    message: Option<String>,
    quiet: bool,
    once: bool,
}

pub fn play(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    match argv.get(1).map(String::as_str) {
        Some("--version") => {
            println!("{name} 1.4.0");
            return Ok(0);
        }
        // `<name> queue <conversation> <message>` gives a text to a running one.
        Some("queue") => return roles::call(root, Role::Agent, name, argv),
        Some("list") => return list_the_sessions(name),
        _ => {}
    }
    let options = match read_options(&argv[1..]) {
        Ok(options) => options,
        Err(word) => {
            eprintln!("{name}: unknown option {word}");
            return Ok(2);
        }
    };
    let (sender, mut receiver, plan) = link::connect(root, Role::Agent, name, argv)?;
    if let Some(answer) = plan.end_at_once {
        print!("{}", answer.stdout);
        eprint!("{}", answer.stderr);
        return Ok(answer.code);
    }
    let home = std::env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from);
    let folder = home.join(format!(".{name}"));
    let conversation = options.resume.clone().unwrap_or_else(new_id);
    let file = folder
        .join("sessions")
        .join(format!("{conversation}.jsonl"));
    if options.resume.is_some() && !file.exists() {
        eprintln!("{name}: no conversation with the id {conversation}");
        return Ok(1);
    }
    fs::create_dir_all(folder.join("sessions"))?;

    let (inputs, input) = mpsc::channel();
    let keyboard = io::stdin().is_terminal();
    let before = if keyboard {
        let before = tcgetattr(io::stdin())?;
        let mut raw = before.clone();
        raw.make_raw();
        tcsetattr(io::stdin(), OptionalActions::Now, &raw)?;
        let inputs = inputs.clone();
        thread::spawn(move || read_keys(&inputs));
        Some(before)
    } else {
        None
    };
    let wake = inputs.clone();
    thread::spawn(move || {
        while let Ok(Some(ToFake::Do { id, order })) = receiver.next() {
            if inputs.send(Input::Order(id, order)).is_err() {
                return;
            }
        }
        let _ = inputs.send(Input::TestEnded);
    });

    let mut agent = Agent {
        name: name.to_owned(),
        settings: folder.join("hooks.json"),
        file,
        sender,
        state: AgentState {
            conversation,
            doing: Doing::Starting,
            turns: 0,
        },
        long_turns: plan.long_turns,
        quiet: options.quiet,
        once: options.once,
        ended: None,
        typed: String::new(),
        wait: None,
        held: VecDeque::new(),
        next: VecDeque::new(),
        wake,
    };
    let result = agent.live(&options, &input);
    if let Some(before) = before {
        tcsetattr(io::stdin(), OptionalActions::Now, &before)?;
    }
    result
}

/// `<name> list --json`: print what the test wrote as the states of the running
/// sessions, and record the call. With no such file, it fails, and with an empty
/// one, it gives no answer.
fn list_the_sessions(name: &str) -> io::Result<i32> {
    let home = std::env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from);
    let folder = home.join(format!(".{name}"));
    let place = if io::stdin().is_terminal() {
        "terminal"
    } else {
        "no terminal"
    };
    let mut calls = OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("states.calls"))?;
    calls.write_all(format!("{place}\n").as_bytes())?;
    let states = fs::read_to_string(folder.join("states.json"))?;
    while states.is_empty() {
        thread::park();
    }
    print!("{states}");
    Ok(0)
}

fn read_options(words: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "--" {
            let rest: Vec<&str> = words.map(String::as_str).collect();
            options.message = Some(rest.join(" ")).filter(|text| !text.is_empty());
            break;
        } else if let Some(id) = word.strip_prefix("--resume=") {
            options.resume = Some(id.to_owned());
        } else if let Some(rules) = word.strip_prefix("--rules=") {
            options.rules = Some(rules.to_owned());
        } else if word == "--no-notifications" {
            options.quiet = true;
        } else if word == "--once" {
            options.once = true;
        } else if !word.starts_with("--name=") && !word.starts_with("--model=") {
            return Err(word.clone());
        }
    }
    Ok(options)
}

fn new_id() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    format!("{now:x}-{}", std::process::id())
}

/// Send each key as it comes, and a paste as one piece.
fn read_keys(inputs: &mpsc::Sender<Input>) {
    let mut pending = Vec::new();
    let mut bytes = [0; 4096];
    while let Ok(count) = io::stdin().read(&mut bytes) {
        if count == 0 {
            return;
        }
        pending.extend_from_slice(&bytes[..count]);
        let Ok(text) = String::from_utf8(pending.clone()) else {
            continue;
        };
        if text.contains(PASTE_START) && !text.contains(PASTE_END) {
            continue;
        }
        pending.clear();
        if inputs.send(Input::Typed(text)).is_err() {
            return;
        }
    }
}

struct Agent {
    name: String,
    settings: PathBuf,
    file: PathBuf,
    sender: Sender,
    state: AgentState,
    long_turns: bool,
    quiet: bool,
    once: bool,
    ended: Option<i32>,
    /// The text of the input line that nobody sent.
    typed: String,
    wait: Option<Wait>,
    /// The texts that came during a wait for the user.
    held: VecDeque<String>,
    next: VecDeque<Vec<String>>,
    wake: mpsc::Sender<Input>,
}

impl Agent {
    fn live(&mut self, options: &Options, input: &mpsc::Receiver<Input>) -> io::Result<i32> {
        if let Some(rules) = &options.rules {
            self.remember("rules", rules)?;
        }
        let context = self.event("started", &json!({}))?;
        self.wait_in_the_background("on_start_wait")?;
        self.take_context(&context)?;
        match &options.message {
            Some(message) => self.turn("message", message)?,
            None => self.set(Doing::Idle)?,
        }
        while self.ended.is_none() {
            match input.recv() {
                Ok(Input::Typed(text)) => self.keys(&text)?,
                Ok(Input::Order(id, order)) => self.obey(id, order)?,
                Ok(Input::Woken(text)) => self.wake_up(&text)?,
                Ok(Input::TestEnded) | Err(_) => return Ok(1),
            }
        }
        self.event("ended", &json!({}))?;
        Ok(self.ended.unwrap_or(0))
    }

    fn obey(&mut self, id: u64, order: Order) -> io::Result<()> {
        let mut result = Value::Null;
        match order {
            Order::Run { argv, stdin } => {
                // The agent goes on while its command runs.
                let sender = self.sender.clone();
                thread::spawn(move || sender.done(id, roles::run(&argv, &stdin)));
                return Ok(());
            }
            Order::Print { stdout, stderr } => {
                print!("{stdout}");
                eprint!("{stderr}");
                io::stdout().flush()?;
            }
            Order::StartTurn { text } => {
                self.start_turn("user", &text)?;
            }
            Order::EndTurn => self.end_turn()?,
            Order::Say { parts } => {
                let text = if let [text] = parts.as_slice() {
                    json!(text)
                } else {
                    let part = |text: &String| json!({ "type": "text", "text": text });
                    parts.iter().map(part).collect()
                };
                self.write(&json!({ "role": "agent", "text": text }))?;
            }
            Order::Deliver { text } => {
                self.sender.done(id, Value::Null)?;
                return self.receive("message", &text);
            }
            Order::WaitForTheUser { kind } => self.wait_for_the_user(kind)?,
            Order::EditFile { paths, content } => {
                let input = paths
                    .iter()
                    .map(|(field, path)| (field.clone(), json!(path)));
                result = self.tool("write_file", &Value::Object(input.collect()))?;
                if let (true, Some((_, path))) = (result.is_null(), paths.first()) {
                    fs::write(path, content)?;
                }
            }
            Order::OpenMenu => {
                result = self.tool("ask_user", &json!({}))?;
                if result.is_null() {
                    self.wait_for_the_user(Wait::Menu)?;
                }
            }
            Order::Compact => {
                self.write(&json!({
                    "role": "user",
                    "text": "The earlier context is gone.",
                    "summary": true,
                }))?;
                let context = self.event("compacted", &json!({}))?;
                self.take_context(&context)?;
            }
            Order::SetContextTokens { tokens } => {
                self.write(&json!({ "role": "usage", "usage": {
                    "total_tokens": tokens,
                    "new_tokens": tokens / 3,
                    "known_tokens": tokens - tokens / 3,
                } }))?;
            }
            Order::LongTurns { on } => self.long_turns = on,
            Order::OnNextMessage { argv } => self.next.push_back(argv),
            Order::SetTitle { text } => {
                print!("\x1b]2;{text}\x07");
                io::stdout().flush()?;
            }
            Order::End { code } => self.ended = Some(code),
            Order::ReadStdin
            | Order::AskOnTheTerminal { .. }
            | Order::Draw { .. }
            | Order::Start { .. } => {
                return Err(io::Error::other("an agent cannot do this"));
            }
        }
        self.sender.done(id, result)
    }

    /// A text of the program or of the user, also during a turn.
    fn receive(&mut self, role: &str, text: &str) -> io::Result<()> {
        match self.state.doing {
            Doing::Starting | Doing::Idle => self.turn(role, text),
            Doing::Working => {
                self.remember(role, text)?;
                self.do_what_comes_next()
            }
            Doing::WaitingForTheUser => {
                self.held.push_back(text.to_owned());
                Ok(())
            }
        }
    }

    fn turn(&mut self, role: &str, text: &str) -> io::Result<()> {
        self.start_turn(role, text)?;
        self.do_what_comes_next()?;
        if self.long_turns || self.state.doing != Doing::Working {
            return Ok(());
        }
        self.end_turn()
    }

    fn start_turn(&mut self, role: &str, text: &str) -> io::Result<()> {
        self.set(Doing::Working)?;
        let context = self.event("prompt", &json!({ "prompt": text }))?;
        self.remember(role, text)?;
        self.take_context(&context)
    }

    fn do_what_comes_next(&mut self) -> io::Result<()> {
        if let Some(argv) = self.next.pop_front() {
            let result = roles::run(&argv, "");
            self.remember("command", &format!("{}\n{result}", argv.join(" ")))?;
        }
        Ok(())
    }

    fn end_turn(&mut self) -> io::Result<()> {
        self.state.turns += 1;
        // The program can act on the event before it answers, so the state
        // comes first.
        self.set(Doing::Idle)?;
        let answer = self.event("turn_ended", &json!({}))?;
        self.wait_in_the_background("on_stop_wait")?;
        if !self.quiet {
            self.sender.send(&ToWorld::Notified)?;
        }
        if self.once {
            self.ended = Some(0);
            return Ok(());
        }
        if answer.get("continue") == Some(&Value::Bool(true)) {
            self.set(Doing::Working)?;
            self.take_context(&answer)?;
            self.do_what_comes_next()?;
            if !self.long_turns {
                return self.end_turn();
            }
        }
        Ok(())
    }

    /// Start the command that the settings name, and go on. When it ends with
    /// [`WAKES_UP`], its output starts a turn.
    fn wait_in_the_background(&self, own: &str) -> io::Result<()> {
        let argv = self.command_of(own)?;
        if argv.is_empty() {
            return Ok(());
        }
        let wake = self.wake.clone();
        thread::spawn(move || {
            let result = roles::run(&argv, "");
            if result["code"] == WAKES_UP {
                let text = result["stdout"].as_str().unwrap_or_default().trim_end();
                // The agent can have ended.
                let _ = wake.send(Input::Woken(text.to_owned()));
            }
        });
        Ok(())
    }

    /// A turn that nobody typed. No event tells its start.
    fn wake_up(&mut self, text: &str) -> io::Result<()> {
        if self.state.doing != Doing::Idle {
            return self.receive("message", text);
        }
        self.set(Doing::Working)?;
        self.remember("message", text)?;
        self.do_what_comes_next()?;
        if self.long_turns {
            return Ok(());
        }
        self.end_turn()
    }

    fn wait_for_the_user(&mut self, kind: Wait) -> io::Result<()> {
        self.wait = Some(kind);
        self.set(Doing::WaitingForTheUser)?;
        self.event("needs_user", &json!({ "reason": kind.own_word() }))?;
        Ok(())
    }

    /// Ask the program about a tool. The result is the reason of a refusal, or
    /// null when the tool can run.
    fn tool(&self, tool: &str, input: &Value) -> io::Result<Value> {
        let answer = self.event("tool", &json!({ "tool_name": tool, "input": input }))?;
        if answer.get("allow") == Some(&Value::Bool(false)) {
            let reason = answer["reason"].as_str().unwrap_or_default().to_owned();
            self.remember("refusal", &reason)?;
            return Ok(json!(reason));
        }
        Ok(Value::Null)
    }

    /// What the user or the terminal typed.
    fn keys(&mut self, text: &str) -> io::Result<()> {
        let mut rest = text;
        while !rest.is_empty() {
            if let Some(paste) = rest.strip_prefix(PASTE_START) {
                let (paste, after) = paste.split_once(PASTE_END).unwrap_or((paste, ""));
                if self.wait.is_none() {
                    self.typed.push_str(paste);
                }
                rest = after;
                continue;
            }
            let key = rest.chars().next().unwrap_or_default();
            rest = &rest[key.len_utf8()..];
            if self.wait.is_some() {
                // Enter takes the first choice, as a dialog does.
                if matches!(key, 'y' | 'n' | '\r') {
                    self.answer(key == 'n')?;
                } else if key == '\x1b' {
                    // The turn ends too, and no event tells it.
                    self.wait = None;
                    self.set(Doing::Idle)?;
                }
            } else if key == '\r' {
                let line = std::mem::take(&mut self.typed);
                if !line.is_empty() {
                    self.receive("user", &line)?;
                }
            } else if key == '\x15' {
                self.typed.clear();
            } else if key == '\x7f' {
                self.typed.pop();
            } else if !key.is_control() {
                self.typed.push(key);
            }
        }
        self.show()
    }

    /// The user answered the prompt.
    fn answer(&mut self, no: bool) -> io::Result<()> {
        self.wait = None;
        self.remember("answer", if no { "no" } else { "yes" })?;
        self.set(Doing::Working)?;
        while let Some(text) = self.held.pop_front() {
            self.remember("message", &text)?;
        }
        if self.long_turns {
            return Ok(());
        }
        self.end_turn()
    }

    /// The words that the settings hold below a name, or none.
    fn command_of(&self, own: &str) -> io::Result<Vec<String>> {
        let Ok(settings) = fs::read_to_string(&self.settings) else {
            return Ok(Vec::new());
        };
        let settings: Value = serde_json::from_str(&settings)?;
        let command = settings[own].as_str().unwrap_or_default();
        Ok(command.split_whitespace().map(str::to_owned).collect())
    }

    /// Run the command that the settings name for an event, and read its answer.
    fn event(&self, event: &str, fields: &Value) -> io::Result<Value> {
        let own = own_name(event);
        let argv = self.command_of(own)?;
        if argv.is_empty() {
            return Ok(Value::Null);
        }
        let mut stdin = json!({
            "hook": own,
            "session_id": self.state.conversation,
            "dir": std::env::current_dir()?,
        });
        if let (Some(stdin), Some(fields)) = (stdin.as_object_mut(), fields.as_object()) {
            stdin.extend(fields.clone());
        }
        let result = roles::run(&argv, &stdin.to_string());
        self.write(&json!({ "role": "event", "event": event, "result": result }))?;
        let text = result["stdout"].as_str().unwrap_or_default().trim();
        if text.is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(text).unwrap_or(Value::Null))
    }

    fn take_context(&self, answer: &Value) -> io::Result<()> {
        answer["context"]
            .as_str()
            .map_or(Ok(()), |text| self.remember("message", text))
    }

    /// Add a text to the conversation.
    fn remember(&self, role: &str, text: &str) -> io::Result<()> {
        self.write(&json!({ "role": role, "text": text }))
    }

    fn write(&self, line: &Value) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)?;
        file.write_all(format!("{line}\n").as_bytes())
    }

    fn set(&mut self, doing: Doing) -> io::Result<()> {
        self.state.doing = doing;
        self.show()?;
        self.sender.send(&ToWorld::Agent(self.state.clone()))
    }

    fn show(&self) -> io::Result<()> {
        if !io::stdout().is_terminal() {
            return Ok(());
        }
        let doing = match (self.wait, self.state.doing) {
            (Some(Wait::Permission), _) => "Can the agent run this command? [y/n]",
            (Some(Wait::Dialog), _) => "Do you trust this folder? [y/n]",
            (Some(Wait::Menu), _) => "Choose one: [y] first [n] second",
            (None, Doing::Working) => "working",
            (None, _) => "ready",
        };
        roles::draw(&format!(
            "{} {}\n{doing}\n\n> {}",
            self.name, self.state.conversation, self.typed
        ))
    }
}

/// The name that the agent gives to an event.
fn own_name(event: &str) -> &'static str {
    match event {
        "started" => "on_start",
        "prompt" => "on_prompt",
        "tool" => "on_tool",
        "needs_user" => "on_permission",
        "turn_ended" => "on_stop",
        "ended" => "on_end",
        _ => "on_compact",
    }
}
