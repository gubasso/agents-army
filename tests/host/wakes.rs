//! What Claude Code does when a command in its background ends with the exit code 2.
//! Each test starts a paid agent, and sends it three short messages.
//!
//! The answers stand in lines that start with `result:`. `--no-capture` shows them.
//! The events, the screens, and the conversation stay in `target/host-test-wakes/`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{fs, thread};

use serde_json::{Value, json};

use crate::agents::{Opened, SESSION, Watched, open, settings_for_the_test};
use crate::stage::{program, wait_for};

/// One turn of the agent.
const LIMIT: Duration = Duration::from_secs(70);

/// The time in which an effect of a wake shows.
const A_MOMENT: Duration = Duration::from_secs(5);

const UNSENT: &str = "a text that nobody sent";

/// The events, each in a line, in the order in which the agent started their hooks.
const LOG: &str = "events.log";

/// The folder of the test in the project, where an agent in a sandbox can write.
const FOLDER: &str = "notes";

/// The same folder in a hook.
const IN_A_HOOK: &str = "\"$CLAUDE_PROJECT_DIR\"/notes";

/// Write down each hook at its start. The first shell becomes the program, so the
/// agent still has only one process for each hook.
fn log_each_hook(settings: &mut Value) {
    let entries = settings["hooks"].as_object_mut().unwrap().values_mut();
    let hooks = entries.flat_map(|entry| entry[0]["hooks"].as_array_mut().unwrap());
    for hook in hooks {
        let command = hook["command"].as_str().unwrap();
        let words = command.rsplit_once('\'').unwrap().1.trim();
        let log = format!("echo '{words}' >> {IN_A_HOOK}/{LOG}");
        hook["command"] = json!(format!("mkdir -p {IN_A_HOOK}; {log}; exec {command}"));
    }
}

/// Commands of the start that wait in the background: two end with 2 when their file
/// is there, and the third one has a short limit. Each one ends without its folder.
fn add_the_commands_of_the_test(settings: &mut Value) {
    let hooks = settings["hooks"]["SessionStart"][0]["hooks"].as_array_mut();
    let hooks = hooks.unwrap();
    for name in ["at-the-prompt", "in-the-turn"] {
        let text = format!(
            "mkdir -p {IN_A_HOOK}; while [ ! -e {IN_A_HOOK}/{name} ]; do \
             [ -d {IN_A_HOOK} ] || exit 0; sleep 0.2; done; \
             echo 'A note of the test: {name}.'; exit 2"
        );
        hooks.push(json!({
            "type": "command", "command": text, "asyncRewake": true, "timeout": 2_000_000
        }));
    }
    let text = format!(
        "mkdir -p {IN_A_HOOK}; echo $$ > {IN_A_HOOK}/short; \
         while [ -d {IN_A_HOOK} ]; do sleep 1; done"
    );
    hooks.push(json!({
        "type": "command", "command": text, "asyncRewake": true, "timeout": 5
    }));
}

fn is_there(pid: u32) -> bool {
    fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| !line.is_empty())
}

/// The processes of `message wait` in one project. Another test has its own.
fn waits(project: &Path) -> Vec<u32> {
    let own = program();
    let entries = fs::read_dir("/proc").unwrap().flatten();
    let pids = entries.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
    pids.filter(|pid: &u32| {
        let line = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let line = String::from_utf8_lossy(&line);
        let place = fs::read_link(format!("/proc/{pid}/cwd"));
        place.is_ok_and(|place| place.starts_with(project))
            && line.starts_with(&*own.to_string_lossy())
            && line.contains("\0message\0wait\0")
    })
    .collect()
}

struct Trial<'a> {
    opened: &'a Opened,
    watched: Watched<'a>,
    /// Where the hooks and the looks of the test write.
    folder: PathBuf,
    /// Where the files stay after the test.
    kept: PathBuf,
}

impl Trial<'_> {
    fn waits(&self) -> Vec<u32> {
        waits(&self.opened.stage.path("project"))
    }

    fn log(&self) -> Vec<String> {
        let text = fs::read_to_string(self.folder.join(LOG)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// The screen now, which also goes into a file.
    #[track_caller]
    fn look(&self, name: &str) -> String {
        let (_, text) = wait_for("nobody can read the screen", LIMIT, || {
            self.watched.screen()
        });
        fs::write(self.folder.join(format!("{name}.screen")), &text).unwrap();
        text
    }

    #[track_caller]
    fn press(&self, keys: &str) {
        let (pid, _) = wait_for("nobody can read the screen", LIMIT, || {
            self.watched.screen()
        });
        self.opened.stage.press(&pid, keys);
    }

    #[track_caller]
    fn send(&self, text: &str) {
        let mut send = self.opened.stage.program();
        let done = send.args(["message", SESSION, text]).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    }

    /// Wait until this event came again after the first `from` ones.
    #[track_caller]
    fn wait_for_event(&self, from: usize, event: &str) {
        let start = Instant::now();
        while !self.log()[from..].iter().any(|line| line == event) {
            assert!(
                start.elapsed() < LIMIT,
                "no `{event}` in {:?}. {}",
                &self.log()[from..],
                self.watched.seen()
            );
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// Whether the conversation holds a text.
    fn told(&self, text: &str) -> bool {
        let files = self.opened.conversation_files().into_iter();
        let mut texts = files.filter_map(|file| fs::read_to_string(file).ok());
        texts.any(|all| all.contains(text))
    }

    /// The waiting command of the last turn's end.
    #[track_caller]
    fn wait_for_the_command(&self) -> u32 {
        wait_for("no waiting command runs", LIMIT, || {
            let is_idle = self.watched.state() == "idle";
            self.waits().first().copied().filter(|_| is_idle)
        })
    }

    /// The questions a and c.
    fn wake_the_idle_agent(&self) {
        let _ = self.wait_for_the_command();
        self.press(UNSENT);
        wait_for("the input line shows no text", LIMIT, || {
            self.look("before-the-wake").contains(UNSENT).then_some(())
        });
        let from = self.log().len();
        self.send("Which color does fresh grass have? Answer with one word in capital letters.");
        self.wait_for_event(from, "event turn_ended");
        let events = self.log().split_off(from);
        let sends_prompt = events.iter().any(|one| one == "event prompt");
        report(
            "a",
            &format!("a wake sends `prompt`: {sends_prompt}. The events: {events:?}"),
        );
        thread::sleep(A_MOMENT);
        let screen = self.look("after-the-wake");
        let (stays, answers) = (screen.contains(UNSENT), screen.contains("GREEN"));
        let shows = screen.contains("fresh grass");
        report(
            "c",
            &format!(
                "the unsent text stays: {stays}. The screen shows the answer: {answers}, and \
                 the text of the message: {shows}. See after-the-wake.screen"
            ),
        );
        // Empty the input line.
        self.press("\\x15");
    }

    /// The question b.
    fn wake_a_turn(&self) {
        let _ = self.wait_for_the_command();
        let from = self.log().len();
        self.send(
            "Run this command with the Bash tool, in the foreground, exactly one time: \
             `touch made-by-the-agent && sleep 20`. Then answer with the word DONE.",
        );
        self.wait_for_event(from, "event needs_user");
        thread::sleep(A_MOMENT);
        let before = self.look("prompt-before");
        let at_the_prompt = self.log().len();
        fs::write(self.folder.join("at-the-prompt"), "").unwrap();
        thread::sleep(A_MOMENT);
        let after = self.look("prompt-after");
        let is_open =
            |screen: &str| screen.contains("made-by-the-agent") && screen.contains("❯ 1.");
        let made = self.opened.stage.path("project/made-by-the-agent");
        let events = self.log().split_off(at_the_prompt);
        report(
            "b1",
            &format!(
                "beside a permission prompt: open before {}, open after {}, the command ran: {}, \
                 the conversation has the text: {}. The events: {events:?}",
                is_open(&before),
                is_open(&after),
                made.exists(),
                self.told("A note of the test: at-the-prompt."),
            ),
        );
        self.press("\\r");
        wait_for("the command of the agent does not run", LIMIT, || {
            made.exists().then_some(())
        });
        let in_the_turn = self.log().len();
        fs::write(self.folder.join("in-the-turn"), "").unwrap();
        thread::sleep(A_MOMENT);
        let _ = self.look("in-the-turn");
        let at_once = self.told("A note of the test: in-the-turn.");
        let ended = self.log()[in_the_turn..]
            .iter()
            .any(|one| one == "event turn_ended");
        self.wait_for_event(in_the_turn, "event turn_ended");
        thread::sleep(A_MOMENT);
        let _ = self.look("after-the-turn");
        let events = self.log().split_off(in_the_turn);
        report(
            "b2",
            &format!(
                "during a turn: the turn ended at once: {ended}, the conversation has the text \
                 at once: {at_once}, and after the turn: {}. The events: {events:?}",
                self.told("A note of the test: in-the-turn."),
            ),
        );
    }

    /// The question e.
    fn compare_the_limits(&self) {
        let short = fs::read_to_string(self.folder.join("short")).unwrap();
        let short = is_there(short.trim().parse().unwrap());
        let long = self.waits().len();
        let version = Command::new("claude").arg("--version").output();
        let version = version.map(|done| String::from_utf8_lossy(&done.stdout).trim().to_owned());
        report(
            "e",
            &format!(
                "the command with `timeout` 5 still runs: {short}. Commands with `timeout` \
                 2000000 that still run: {long}. This does not show that one outlives 600 \
                 seconds. `claude --version` prints {version:?}"
            ),
        );
    }

    /// The question d.
    fn end_the_agent(&self) {
        let wait = self.wait_for_the_command();
        let (tab, _) = wait_for("nobody can read the screen", LIMIT, || {
            self.watched.screen()
        });
        let tab = u32::try_from(tab.as_u64().unwrap()).unwrap();
        self.press("/exit");
        thread::sleep(Duration::from_secs(1));
        self.press("\\r");
        wait_for("the agent does not end", LIMIT, || {
            (!is_there(tab)).then_some(())
        });
        let start = Instant::now();
        while is_there(wait) && start.elapsed() < A_MOMENT {
            thread::sleep(Duration::from_millis(20));
        }
        report(
            "d",
            &format!(
                "the waiting command ends with the agent: {}, after {:?}",
                !is_there(wait),
                start.elapsed()
            ),
        );
    }
}

fn report(question: &str, text: &str) {
    eprintln!("result: {question}. {text}");
}

/// Keep what the test wrote, also after a failure.
impl Drop for Trial<'_> {
    fn drop(&mut self) {
        let _ = fs::create_dir_all(&self.kept);
        let own = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let files = own.map(|file| file.path());
        for file in files.chain(self.opened.conversation_files()) {
            if let Some(name) = file.file_name() {
                let _ = fs::copy(&file, self.kept.join(name));
            }
        }
    }
}

fn wake(agent: &str) {
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/host-test-wakes");
    let kept = kept.join(agent);
    if kept.exists() {
        fs::remove_dir_all(&kept).unwrap();
    }
    let mut settings = settings_for_the_test(agent);
    log_each_hook(&mut settings);
    add_the_commands_of_the_test(&mut settings);
    // The person can have settings that allow the command with no prompt.
    let rules = json!({ "permissions": { "defaultMode": "default", "ask": ["Bash"] } });
    let opened = open(agent, &settings, rules);
    let trial = Trial {
        folder: opened.stage.path("project").join(FOLDER),
        watched: opened.watch(),
        opened: &opened,
        kept,
    };
    assert_ne!(trial.watched.wait_for_the_start(), "");
    trial.watched.wait_for_the_answer();
    trial.wake_the_idle_agent();
    trial.wake_a_turn();
    trial.compare_the_limits();
    trial.end_the_agent();
}

// VERIFIES messages:idle-session-wakes-up
#[test]
fn a_message_wakes_claude_code() {
    wake("claude");
}

// VERIFIES messages:idle-session-wakes-up
#[test]
fn a_message_wakes_claude_code_behind_claude_session() {
    wake("claude-session");
}
