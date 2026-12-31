//! A coding agent with no language model.
//!
//! It holds a conversation in `~/.<name>/sessions/<id>.jsonl`, which exists from
//! the first turn on. Until then, its lines stand in `~/.<name>/before/`, where no
//! profile looks. The agent sends the events
//! of its settings in `~/.<name>/hooks.json`, shows an input line on its
//! screen, and does in a turn what the test says.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::termios::{OptionalActions, tcgetattr, tcsetattr};
use serde_json::{Value, json};

use crate::isolate;
use crate::link::{self, Sender};
use crate::protocol::{AgentState, Doing, Order, Plan, Role, ToFake, ToWorld, Wait};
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
    /// A line of the command that the plugin runs.
    Plugin(Value),
    TestEnded,
}

/// The command line of the agent.
#[derive(Default)]
struct Options {
    resume: Option<String>,
    /// The id of a new conversation.
    id: Option<String>,
    rules: Option<String>,
    message: Option<String>,
    quiet: bool,
    once: bool,
}

pub fn play(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    // Some programs that start an agent take the words of that agent behind `--`.
    let first = argv[1..]
        .iter()
        .map(String::as_str)
        .find(|word| *word != "--");
    match first {
        Some("--version") => {
            println!("{name} 1.4.0");
            return Ok(0);
        }
        // `<name> queue <conversation> <message>` gives a text to a running one.
        Some("queue") => return roles::call(root, Role::Agent, name, argv),
        Some("list") => return list_the_sessions(name),
        _ => {}
    }
    if let Some(split) = argv.windows(2).position(|two| two == ["sandbox", "--"]) {
        return run_in_the_sandbox(name, argv, split);
    }
    let options = match read_options(&argv[1..]) {
        Ok(options) => options,
        Err(word) => {
            eprintln!("{name}: unknown option {word}");
            return Ok(2);
        }
    };
    let (sender, mut receiver, plan) = link::connect(root, Role::Agent, name, argv)?;
    if let Some(answer) = &plan.end_at_once {
        print!("{}", answer.stdout);
        eprint!("{}", answer.stderr);
        return Ok(answer.code);
    }
    let home = std::env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from);
    let folder = home.join(format!(".{name}"));
    let id = options.resume.clone().or_else(|| options.id.clone());
    let conversation = id.unwrap_or_else(new_id);
    let file = folder
        .join("sessions")
        .join(format!("{conversation}.jsonl"));
    if options.resume.is_some() && !file.exists() {
        eprintln!("{name}: no conversation with the id {conversation}");
        return Ok(1);
    }
    for part in ["sessions", "before"] {
        fs::create_dir_all(folder.join(part))?;
    }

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
        plan,
        quiet: options.quiet,
        once: options.once,
        ended: None,
        typed: String::new(),
        wait: None,
        held: VecDeque::new(),
        next: VecDeque::new(),
        wake,
        plugin: None,
        kept: VecDeque::new(),
        stopped: false,
        refused: Vec::new(),
    };
    let result = agent.live(&options, &input);
    if let Some(before) = before {
        tcsetattr(io::stdin(), OptionalActions::Now, &before)?;
    }
    result
}

/// `<name> … sandbox -- <command>`: run one command as the agent runs it in a
/// turn. The test reads the call in `~/.<name>/sandbox.calls`.
fn run_in_the_sandbox(name: &str, argv: &[String], split: usize) -> io::Result<i32> {
    // An open stdin would hold the command here.
    io::stdin().read_to_end(&mut Vec::new())?;
    let variable = |name: &str| std::env::var(name).unwrap_or_default();
    let folder = PathBuf::from(variable("HOME")).join(format!(".{name}"));
    fs::create_dir_all(&folder)?;
    let call = json!({
        "argv": argv,
        "dir": std::env::current_dir()?,
        "socket": variable("AGENTS_ARMY_SOCKET"),
    });
    let mut calls = OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("sandbox.calls"))?;
    calls.write_all(format!("{call}\n").as_bytes())?;

    let mut words = vec!["cage".to_owned()];
    if !argv[..split].iter().any(|word| word == "--net") {
        words.push(format!("--close={}", variable("XDG_RUNTIME_DIR")));
    }
    words.push("--".to_owned());
    words.extend_from_slice(&argv[split + 2..]);
    // A tool around a command can print a text and add an argument.
    words.push("--from-the-sandbox".to_owned());
    print!("The sandbox starts. ");
    io::stdout().flush()?;
    isolate::cage(&words)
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
        } else if let Some(id) = word.strip_prefix("--id=") {
            options.id = Some(id.to_owned());
        } else if let Some(rules) = word.strip_prefix("--rules=") {
            options.rules = Some(rules.to_owned());
        } else if word == "--no-notifications" {
            options.quiet = true;
        } else if word == "--once" {
            options.once = true;
        } else if word != "--net" && !word.starts_with("--name=") && !word.starts_with("--model=") {
            return Err(word.clone());
        }
    }
    Ok(options)
}

fn new_id() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    // The form of a UUID, because the program looks for it in a title.
    let id = format!("{:032x}", now << 32 | u128::from(std::process::id()));
    [&id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..]].join("-")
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
    plan: Plan,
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
    /// The command of the plugin, while it runs.
    plugin: Option<Child>,
    /// The texts that the plugin got, and that the agent did not get yet.
    kept: VecDeque<Value>,
    /// The user stopped a turn and typed nothing since then.
    stopped: bool,
    /// The texts that the agent refused after that.
    refused: Vec<Value>,
}

impl Agent {
    fn live(&mut self, options: &Options, input: &mpsc::Receiver<Input>) -> io::Result<i32> {
        if let Some(rules) = &options.rules {
            // The text, or the path of a file with it.
            let file = Path::new(rules).is_absolute();
            let text = if file {
                fs::read_to_string(rules)?
            } else {
                rules.clone()
            };
            self.remember("rules", &text)?;
        }
        if let Some(kind) = self.plan.asks_at_the_start
            && !self.asks_first(kind, input)?
        {
            return Ok(1);
        }
        self.start_the_plugin()?;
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
                Ok(Input::Plugin(line)) => self.plugin_gets(line)?,
                Ok(Input::TestEnded) | Err(_) => return Ok(1),
            }
        }
        self.stop_the_plugin()?;
        self.event("ended", &json!({}))?;
        Ok(self.ended.unwrap_or(0))
    }

    /// A question of trust, before the agent does anything else. Gives whether the
    /// user said yes.
    fn asks_first(&mut self, kind: Wait, input: &mpsc::Receiver<Input>) -> io::Result<bool> {
        self.wait_for_the_user(kind)?;
        loop {
            match input.recv() {
                Ok(Input::Typed(text)) if text.contains(['y', '\r']) => {
                    self.wait = None;
                    self.set(Doing::Starting)?;
                    return Ok(true);
                }
                Ok(Input::Order(id, order)) => self.obey(id, order)?,
                Ok(Input::TestEnded) | Err(_) => return Ok(false),
                Ok(_) => {}
            }
        }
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
                self.has_a_turn()?;
                self.write(&json!({
                    "role": "user",
                    "text": "The earlier context is gone.",
                    "summary": true,
                }))?;
                let context = self.event("compacted", &json!({}))?;
                self.take_context(&context)?;
            }
            Order::SetContextTokens { tokens } => {
                self.has_a_turn()?;
                self.write(&json!({ "role": "usage", "usage": {
                    "total_tokens": tokens,
                    "new_tokens": tokens / 3,
                    "known_tokens": tokens - tokens / 3,
                } }))?;
            }
            Order::Step => {
                let context = self.event("step", &json!({}))?;
                self.take_context(&context)?;
            }
            Order::HoldTexts { on } => {
                self.plan.holds_texts = on;
                self.sender.done(id, result)?;
                return self.give_the_kept();
            }
            Order::OpenConversation { id } => {
                self.state.conversation = id.unwrap_or_else(new_id);
                let file = format!("{}.jsonl", self.state.conversation);
                self.file.set_file_name(file);
                self.set(Doing::Idle)?;
                // The title cuts the id, as an agent with a narrow title does.
                let id = &self.state.conversation[..29];
                print!("\x1b]2;{} {id}...\x07", self.name);
                io::stdout().flush()?;
            }
            Order::StopPlugin => self.stop_the_plugin()?,
            Order::RefuseTextsAfterAStop { notices } => self.plan.second_way = Some(notices),
            Order::LongTurns { on } => self.plan.long_turns = on,
            Order::LeaveNotices { on } => self.plan.leaves_notices = on,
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
                self.take(role, text)?;
                if role == "user" {
                    self.user_typed()?;
                }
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
        if self.plan.long_turns || self.state.doing != Doing::Working {
            return Ok(());
        }
        self.end_turn()
    }

    fn start_turn(&mut self, role: &str, text: &str) -> io::Result<()> {
        self.has_a_turn()?;
        self.set(Doing::Working)?;
        let context = self.event("prompt", &json!({ "prompt": text }))?;
        self.take(role, text)?;
        self.take_context(&context)?;
        if role == "user" {
            self.user_typed()?;
        }
        Ok(())
    }

    /// The agent takes texts of the plugin again. The plugin gives each one that it
    /// refused, unless the soldier read it already.
    fn user_typed(&mut self) -> io::Result<()> {
        if !std::mem::take(&mut self.stopped) || self.refused.is_empty() {
            return Ok(());
        }
        let argv = ["agents-army", "message", "list", "--json"].map(str::to_owned);
        let list = roles::run(&argv, "");
        let list: Value = serde_json::from_str(list["stdout"].as_str().unwrap_or_default())?;
        let messages = list["messages"].as_array().cloned().unwrap_or_default();
        for line in std::mem::take(&mut self.refused) {
            let read = |entry: &Value| entry["id"] == line["id"] && entry["delivered"] == true;
            if !messages.iter().any(read) {
                self.kept.push_back(line);
            }
        }
        self.give_the_kept()
    }

    /// The agent refused this text of the plugin, so the plugin sends its notice.
    fn refuse(&mut self, line: Value) -> io::Result<()> {
        let first = line["first_line"].as_str().unwrap_or_default();
        let first = first.trim_end_matches(']').to_owned();
        let id = line["id"].as_str().unwrap_or_default();
        let notice =
            format!("{first}, not shown yet]\nRead it with `agents-army message show {id}`.");
        self.refused.push(line);
        if self.plan.second_way == Some(true) {
            return self.receive("message", &notice);
        }
        Ok(())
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
            if !self.plan.long_turns {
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
            let result = roles::run_in_the_background(&argv);
            if result["code"] == WAKES_UP {
                let text = result["stdout"].as_str().unwrap_or_default().trim_end();
                // The agent can have ended.
                let _ = wake.send(Input::Woken(text.to_owned()));
            }
        });
        Ok(())
    }

    /// Start the command that the settings name for the plugin. Each of its lines
    /// is a text for the agent.
    fn start_the_plugin(&mut self) -> io::Result<()> {
        let argv = self.command_of("plugin")?;
        let Some((program, words)) = argv.split_first() else {
            return Ok(());
        };
        let mut child = Command::new(program)
            .args(words)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let lines = child.stdout.take().map(BufReader::new);
        self.plugin = Some(child);
        let wake = self.wake.clone();
        thread::spawn(move || {
            for line in lines
                .into_iter()
                .flat_map(BufRead::lines)
                .map_while(Result::ok)
            {
                let line = serde_json::from_str(&line).unwrap_or(Value::String(line));
                // The agent can have ended.
                let _ = wake.send(Input::Plugin(line));
            }
        });
        Ok(())
    }

    fn stop_the_plugin(&mut self) -> io::Result<()> {
        if let Some(mut plugin) = self.plugin.take() {
            // It can have ended by itself.
            let _ = plugin.kill();
            plugin.wait()?;
        }
        Ok(())
    }

    /// The plugin got a text. An order that cuts ends the turn, and comes before
    /// each text that the agent did not get yet.
    fn plugin_gets(&mut self, line: Value) -> io::Result<()> {
        self.write(&json!({ "role": "plugin", "text": line.to_string() }))?;
        if line["cut"] != true {
            if self.stopped {
                return self.refuse(line);
            }
            self.kept.push_back(line);
            return self.give_the_kept();
        }
        for dropped in &mut self.kept {
            let text = dropped["text"].as_str().unwrap_or_default();
            let first = dropped["first_line"].as_str().unwrap_or_default();
            if dropped["as_user"] == true && !text.starts_with(first) {
                let lines: Vec<String> = text.lines().map(|line| format!("> {line}")).collect();
                dropped["text"] = json!(format!("{first}\n{}", lines.join("\n")));
            }
        }
        self.kept.push_front(line);
        self.plan.holds_texts = false;
        self.interrupt()?;
        self.give_the_kept()
    }

    /// Give each text of the plugin to the agent, and tell the program so.
    fn give_the_kept(&mut self) -> io::Result<()> {
        if self.plan.holds_texts || self.state.doing == Doing::WaitingForTheUser {
            return Ok(());
        }
        let starts = self.state.doing != Doing::Working && !self.kept.is_empty();
        while let Some(line) = self.kept.pop_front() {
            let text = line["text"].as_str().unwrap_or_default();
            let role = if line["as_user"] == true {
                "user"
            } else {
                "message"
            };
            if self.state.doing == Doing::Working {
                self.take(role, text)?;
            } else {
                self.start_turn(role, text)?;
            }
            let id = line["id"].as_str().unwrap_or_default();
            let argv = ["agents-army", "message", "taken", id].map(str::to_owned);
            let result = roles::run(&argv, "");
            if result["code"] != 0 {
                self.remember("command", &format!("{}\n{result}", argv.join(" ")))?;
            }
            self.do_what_comes_next()?;
        }
        if starts && !self.plan.long_turns {
            return self.end_turn();
        }
        Ok(())
    }

    /// The turn ends before its end, as after the key Esc.
    fn interrupt(&mut self) -> io::Result<()> {
        if !matches!(self.state.doing, Doing::Working | Doing::WaitingForTheUser) {
            return Ok(());
        }
        self.wait = None;
        self.state.turns += 1;
        self.set(Doing::Idle)?;
        self.event("interrupted", &json!({})).map(drop)
    }

    /// A turn that nobody typed. No event tells its start.
    fn wake_up(&mut self, text: &str) -> io::Result<()> {
        if self.state.doing != Doing::Idle {
            return self.receive("message", text);
        }
        self.has_a_turn()?;
        self.set(Doing::Working)?;
        self.take("message", text)?;
        self.do_what_comes_next()?;
        if self.plan.long_turns {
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
                    // The turn ends too. Only a profile with `interrupted` tells it.
                    self.interrupt()?;
                }
            } else if key == '\x1b' {
                self.stopped = self.plan.second_way.is_some() && self.state.doing == Doing::Working;
                self.interrupt()?;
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
            self.take("message", &text)?;
        }
        self.give_the_kept()?;
        if self.plan.long_turns {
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
            .map_or(Ok(()), |text| self.take("message", text))
    }

    /// Add a text of the program or of the user. After a notice of a message, the
    /// agent runs the command of the notice, and so it reads the message. The
    /// output of the command is no text of the user, and so it has its own role.
    fn take(&self, role: &str, text: &str) -> io::Result<()> {
        let notices = if role == "message" {
            notices_in(text)
        } else {
            Vec::new()
        };
        if notices.is_empty() {
            return self.remember(role, text);
        }
        self.remember("notice", text)?;
        if self.plan.leaves_notices {
            return Ok(());
        }
        for id in notices {
            let argv = ["agents-army", "message", "show", id].map(str::to_owned);
            let result = roles::run(&argv, "");
            if result["code"] == 0 {
                let shown = result["stdout"].as_str().unwrap_or_default();
                self.remember("shown", shown.trim_end())?;
            } else {
                self.remember("command", &format!("{}\n{result}", argv.join(" ")))?;
            }
        }
        Ok(())
    }

    /// Add a text to the conversation.
    fn remember(&self, role: &str, text: &str) -> io::Result<()> {
        self.write(&json!({ "role": role, "text": text }))
    }

    fn write(&self, line: &Value) -> io::Result<()> {
        let mut line = line.clone();
        line["at"] = json!(jiff::Timestamp::now().to_string());
        let mut file =
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(if self.file.exists() {
                    self.file.clone()
                } else {
                    self.before()
                })?;
        file.write_all(format!("{line}\n").as_bytes())
    }

    /// The lines of a conversation with no turn.
    fn before(&self) -> PathBuf {
        let name = self.file.file_name().unwrap_or_default();
        self.settings.with_file_name("before").join(name)
    }

    /// From its first turn on, the conversation has its file.
    fn has_a_turn(&self) -> io::Result<()> {
        if self.file.exists() {
            return Ok(());
        }
        let before = self.before();
        if before.exists() {
            return fs::rename(before, &self.file);
        }
        fs::write(&self.file, "")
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

/// The id of each notice in a text of the program. A notice is one line of the
/// program in brackets, and one line with the command that reads the message.
fn notices_in(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let pairs = lines.windows(2);
    pairs
        .filter(|pair| pair[0].starts_with('[') && pair[0].ends_with(", not shown yet]"))
        .filter_map(|pair| {
            let id = pair[1].strip_prefix("Read it with `agents-army message show ")?;
            id.strip_suffix("`.")
        })
        .collect()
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
        "step" => "on_step",
        "interrupted" => "on_interrupt",
        _ => "on_compact",
    }
}
