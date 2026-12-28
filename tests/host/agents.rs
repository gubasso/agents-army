//! The two shipped profiles that start Claude Code. Each test starts a paid
//! agent with the login of the person, and sends it one short message.
//!
//! At its end, a test removes the conversation of its temporary project, also
//! after a failure. The entry that trusts the folder of this project stays in the
//! file of Claude Code, because a running Claude Code of the person can write the
//! same file at that moment.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use serde_json::{Value, json};

use crate::stage::{Stage, program};

/// The start of an agent, or one short answer.
const LIMIT: Duration = Duration::from_secs(70);

/// A short error shows only until the tab closes, so the looks follow each other
/// closely.
const PAUSE: Duration = Duration::from_millis(50);

/// The agent draws the effect of one key before the next one.
const BETWEEN_KEYS: Duration = Duration::from_secs(1);

const SESSION: &str = "worker-host-test";

const BRIEF: &str = "## Order\n\nWhich color does a clear sky have at noon? Answer with one word \
                     in capital letters.\n\n## Done when\n\nYou gave the word.\n";

const ANSWER: &str = "BLUE";

fn profile_of(agent: &str) -> toml::Table {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/agents");
    let text = fs::read_to_string(folder.join(format!("{agent}.toml"))).unwrap();
    text.parse().unwrap()
}

/// The agent must report its events to the program of the test.
fn write_the_project(stage: &Stage) {
    let project = stage.path("project");
    fs::create_dir_all(project.join(".claude")).unwrap();
    let profile = profile_of("claude");
    let settings = profile["settings"]["text"].as_str().unwrap();
    let mut settings: Value = serde_json::from_str(settings).unwrap();
    let program = program().display().to_string();
    let entries = settings["hooks"].as_object_mut().unwrap().values_mut();
    let hooks = entries.flat_map(|entry| entry[0]["hooks"].as_array_mut().unwrap());
    for hook in hooks {
        let command = hook["command"].as_str().unwrap();
        let event = command.strip_prefix("agents-army").unwrap();
        hook["command"] = json!(format!("'{program}'{event}"));
    }
    let file = project.join(".claude/settings.json");
    fs::write(file, settings.to_string()).unwrap();
    let mut git = Command::new("git");
    git.args(["init", "--quiet"]).arg(&project);
    assert!(git.status().unwrap().success());
}

/// The folder of the conversations of one project, which goes away with this
/// value. It drops after the stage, so no agent writes there any more.
struct Conversations {
    /// The parent of the folder of each project, which can hold `*`.
    projects: PathBuf,
    /// The name of the one folder that belongs to the temporary project.
    own: String,
}

impl Conversations {
    fn of(agent: &str, project: &Path) -> Self {
        let profile = profile_of(agent);
        let files = profile["conversation"]["files"].as_str().unwrap();
        let projects = files.strip_suffix("/*/{conversation}.jsonl").unwrap();
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        // Claude Code names the folder by the path, with a `-` for each other sign.
        let project = project.canonicalize().unwrap();
        let project = project.to_str().unwrap();
        Self {
            projects: home.join(projects.strip_prefix("~/").unwrap()),
            own: project.replace(|sign: char| !sign.is_ascii_alphanumeric(), "-"),
        }
    }

    fn folders(&self) -> Vec<PathBuf> {
        let mut places = vec![PathBuf::new()];
        for part in &self.projects {
            places = if part == "*" {
                let entries = places.iter().filter_map(|place| fs::read_dir(place).ok());
                entries.flatten().flatten().map(|one| one.path()).collect()
            } else {
                places.iter().map(|place| place.join(part)).collect()
            };
        }
        let own = places.iter().map(|place| place.join(&self.own));
        own.filter(|folder| folder.is_dir()).collect()
    }
}

impl Drop for Conversations {
    fn drop(&mut self) {
        for folder in self.folders() {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// The environment that the service gives to an agent: the one of a login shell
/// with the variables of `run.variables`. The two variables of the session itself
/// are missing, because no session is there yet.
fn environment(stage: &Stage) -> BTreeMap<String, String> {
    const MARK: &str = "the environment follows";
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
    let mut command = Command::new(&shell);
    command
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin");
    for (name, value) in env::vars() {
        let of_a_login = ["HOME", "USER", "LOGNAME", "SHELL", "LANG"];
        if of_a_login.contains(&name.as_str()) || name.starts_with("LC_") {
            command.env(name, value);
        }
    }
    command.env("XDG_RUNTIME_DIR", stage.path("run"));
    command.current_dir(env::var_os("HOME").unwrap());
    let text = format!("echo '{MARK}'; exec cat /proc/self/environ");
    let done = command.args(["-l", "-c", &text]).stdin(Stdio::null());
    let done = done.output().unwrap();
    let text = String::from_utf8_lossy(&done.stdout);
    let found = text.split_once(&format!("{MARK}\n"));
    let (_, all) = found.unwrap_or_else(|| panic!("{shell} gives no environment: {done:?}"));
    let own = all.split('\0').filter_map(|one| one.split_once('='));
    let own = own.filter(|(name, _)| !["PWD", "OLDPWD", "SHLVL", "_"].contains(name));
    let mut own: BTreeMap<String, String> = own
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();

    let get = ["config", "get", "run.variables", "--json"];
    let variables = stage.program().args(get).output().unwrap();
    let variables: Value = serde_json::from_slice(&variables.stdout).unwrap();
    for name in variables["settings"][0]["value"].as_array().unwrap() {
        let name = name.as_str().unwrap();
        if let Ok(value) = env::var(name) {
            own.insert(name.to_owned(), value);
        }
    }
    own
}

/// Without a program that starts, the test ends before it sends a paid message.
#[track_caller]
fn the_program_must_start(stage: &Stage, agent: &str) {
    let profile = profile_of(agent);
    let command = profile["version"]["command"].as_array().unwrap();
    let command: Vec<&str> = command.iter().map(|word| word.as_str().unwrap()).collect();
    // A program that hangs ends too, and its output shows.
    let mut version = Command::new("timeout");
    version.arg("30").args(&command).stdin(Stdio::null());
    version.env_clear().envs(environment(stage));
    let done = version.current_dir(stage.path("project")).output().unwrap();
    assert!(
        done.status.success(),
        "{command:?} ends with {}\nstdout: {}\nstderr: {}",
        done.status,
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );
}

/// The session of the test in its tab.
struct Watched<'a> {
    stage: &'a Stage,
    /// The last text on its screen. It stays when the tab is gone.
    last: RefCell<String>,
}

impl Watched<'_> {
    /// Look at the screen, and fail with the last text where the tab is gone. A
    /// screen that nobody can read at this moment gives nothing.
    #[track_caller]
    fn screen(&self) -> Option<(Value, String)> {
        let windows = self.stage.windows();
        let mut tabs = windows.iter().flat_map(|window| {
            let tabs = window["tabs"].as_array().unwrap().iter();
            tabs.map(|tab| (&window["window"], tab))
        });
        let own = tabs.find(|(_, tab)| tab["session"] == SESSION);
        // Without any window, kitty did not answer, and the tab can be there.
        assert!(
            own.is_some() || windows.is_empty(),
            "the tab is gone. {}",
            self.seen()
        );
        let (window, tab) = own?;
        let pid = tab["processes"][0]["pid"].clone();
        let input = json!({ "window": window, "tab": tab["tab"], "pid": pid });
        // The tab or its program can end after the look at the windows.
        let output = self.stage.try_to_act("kitty", "screen", input);
        let output = output.status.success().then_some(output.stdout)?;
        let text: Value = serde_json::from_slice(&output).ok()?;
        let text = text["text"].as_str()?.to_owned();
        if !text.trim().is_empty() {
            self.last.replace(text.clone());
        }
        Some((pid, text))
    }

    /// What a failure tells.
    fn seen(&self) -> String {
        let (state, last) = (self.state(), self.last.borrow());
        format!("`list` gives the state `{state}`. The last text on the screen:\n{last}")
    }

    fn state(&self) -> String {
        let list = self.stage.program().args(["list", "--json"]).output();
        let list = list.unwrap();
        let list: Value = serde_json::from_slice(&list.stdout).unwrap_or_default();
        let state = list["sessions"][0]["state"].as_str();
        state.unwrap_or("").to_owned()
    }

    fn conversation(&self) -> Option<String> {
        let folder = fs::read_dir(self.stage.path("state/agents-army/sessions")).ok()?;
        let mut texts = folder
            .flatten()
            .filter_map(|file| fs::read(file.path().join("session.json")).ok());
        let session: Value = serde_json::from_slice(&texts.next()?).ok()?;
        session["conversation"].as_str().map(str::to_owned)
    }

    /// Claude Code asks about each new folder, and its first choice is `No`. It
    /// reads no key directly after its start, so a look follows each key.
    #[track_caller]
    fn wait_for_the_start(&self) -> String {
        let start = Instant::now();
        let mut key = Instant::now();
        loop {
            if let Some(id) = self.conversation() {
                return id;
            }
            let screen = self.screen();
            assert!(
                start.elapsed() < LIMIT,
                "no event of the start. {}",
                self.seen()
            );
            if let Some((pid, text)) = screen
                && key.elapsed() > BETWEEN_KEYS
            {
                key = Instant::now();
                let mut chosen = text.lines().filter(|line| line.contains('❯'));
                if chosen
                    .clone()
                    .any(|line| line.contains("Yes, I trust this folder"))
                {
                    self.stage.press(&pid, "\\r");
                } else if chosen.any(|line| line.contains("No, exit")) {
                    self.stage.press(&pid, "\\e[B");
                }
            }
            thread::sleep(PAUSE);
        }
    }
}

fn one_answer_of(agent: &str) {
    // The first value drops last.
    let conversations = OnceCell::new();
    let mut stage = Stage::new();
    write_the_project(&stage);
    let own = Conversations::of(agent, &stage.path("project"));
    let conversations = conversations.get_or_init(|| own);
    let folder = stage.path("config/agents-army");
    fs::create_dir(&folder).unwrap();
    let text = "[places]\nterminal = \"kitty\"\nfirst_tab = []\n\
                [ranks.worker]\nsandbox = \"none\"\nargs = [\"--model=haiku\"]\n";
    fs::write(folder.join("config.toml"), text).unwrap();
    let brief = stage.path("brief.md");
    fs::write(&brief, BRIEF).unwrap();
    stage.start_the_service();
    the_program_must_start(&stage, agent);

    let mut open = stage.program();
    open.args([
        "open",
        "worker",
        "--tab",
        &format!("--name={SESSION}"),
        "--agent",
        agent,
    ]);
    open.arg("--brief")
        .arg(&brief)
        .current_dir(stage.path("project"));
    let opened = open.output().unwrap();
    assert!(opened.status.success(), "{opened:?}");

    let watched = Watched {
        stage: &stage,
        last: RefCell::default(),
    };
    let id = watched.wait_for_the_start();
    assert_ne!(id, "");

    // The event of the first message starts the work, and its end stops it.
    let mut seen = vec!["starting".to_owned()];
    let start = Instant::now();
    while !(seen.contains(&"working".to_owned()) && seen.last().unwrap() == "idle") {
        let now = watched.state();
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        let _ = watched.screen();
        assert!(
            start.elapsed() < LIMIT,
            "{agent}, {seen:?}. {}",
            watched.seen()
        );
        thread::sleep(PAUSE);
    }
    let _ = watched.screen();
    let shown = watched.last.borrow().contains(ANSWER);
    assert!(shown, "{agent}, {seen:?}. {}", watched.seen());
    // Without this folder, the end of the test would leave the conversation.
    assert_eq!(conversations.folders().len(), 1);
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn claude_code_reports_its_start_and_its_answer() {
    one_answer_of("claude");
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn claude_code_behind_claude_session_reports_its_start_and_its_answer() {
    one_answer_of("claude-session");
}
