//! The two shipped profiles that start Claude Code. Each test starts a paid
//! agent with the login of the person, and sends it one short message.
//!
//! At its end, a test removes the conversation of its temporary project, also
//! after a failure. The entry that trusts the folder of this project stays in the
//! file of Claude Code, because a running Claude Code of the person can write the
//! same file at that moment.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use serde_json::{Value, json};

use crate::stage::{Stage, program};

/// The start of an agent, or one short answer.
const LIMIT: Duration = Duration::from_secs(70);

const BRIEF: &str = "## Order\n\nWhich color does a clear sky have at noon? Answer with one word \
                     in capital letters.\n\n## Done when\n\nYou gave the word.\n";

const ANSWER: &str = "BLUE";

/// The agent must report its events to the program of the test.
fn write_the_project(stage: &Stage) {
    let project = stage.path("project");
    fs::create_dir_all(project.join(".claude")).unwrap();
    let profile = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/agents/claude.toml");
    let profile: toml::Table = fs::read_to_string(profile).unwrap().parse().unwrap();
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
        let profile = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/agents");
        let profile = fs::read_to_string(profile.join(format!("{agent}.toml"))).unwrap();
        let profile: toml::Table = profile.parse().unwrap();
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

    let mut open = stage.program();
    open.args([
        "open",
        "worker",
        "--tab",
        "--name=worker-host-test",
        "--agent",
        agent,
    ]);
    open.arg("--brief")
        .arg(&brief)
        .current_dir(stage.path("project"));
    let opened = open.output().unwrap();
    assert!(opened.status.success(), "{opened:?}");

    let tab = || {
        let windows = stage.windows();
        let mut tabs = windows.iter().flat_map(|window| {
            let tabs = window["tabs"].as_array().unwrap().iter();
            tabs.map(|tab| (window["window"].clone(), tab.clone()))
        });
        tabs.find(|(_, tab)| tab["session"] == "worker-host-test")
    };
    let screen = || {
        let (window, tab) = tab()?;
        let pid = tab["processes"][0]["pid"].clone();
        let input = json!({ "window": window, "tab": tab["tab"], "pid": pid });
        let text = stage.act("kitty", "screen", input)["text"].clone();
        Some((pid, text.as_str().unwrap().to_owned()))
    };
    let look = || {
        let list = stage.program().args(["list", "--json"]).output().unwrap();
        let list: Value = serde_json::from_slice(&list.stdout).unwrap();
        list["sessions"][0]["state"]
            .as_str()
            .unwrap_or("")
            .to_owned()
    };
    let conversation = || {
        let folder = fs::read_dir(stage.path("state/agents-army/sessions")).ok()?;
        let mut texts = folder
            .flatten()
            .filter_map(|file| fs::read(file.path().join("session.json")).ok());
        let session: Value = serde_json::from_slice(&texts.next()?).ok()?;
        session["conversation"].as_str().map(str::to_owned)
    };
    let shown = || screen().map_or_else(|| "no tab".to_owned(), |(_, text)| text);

    // Claude Code asks about each new folder, and its first choice is `No`. It
    // reads no key directly after its start, so a look follows each key.
    let start = Instant::now();
    let id = loop {
        if let Some(id) = conversation() {
            break id;
        }
        assert!(
            start.elapsed() < LIMIT,
            "no event of the start: {}",
            shown()
        );
        if let Some((pid, text)) = screen() {
            let mut chosen = text.lines().filter(|line| line.contains('❯'));
            if chosen
                .clone()
                .any(|line| line.contains("Yes, I trust this folder"))
            {
                stage.press(&pid, "\\r");
            } else if chosen.any(|line| line.contains("No, exit")) {
                stage.press(&pid, "\\e[B");
            }
        }
        thread::sleep(Duration::from_secs(1));
    };
    assert_ne!(id, "");

    // The event of the first message starts the work, and its end stops it.
    let mut seen = vec!["starting".to_owned()];
    let start = Instant::now();
    while !(seen.contains(&"working".to_owned()) && seen.last().unwrap() == "idle") {
        assert!(start.elapsed() < LIMIT, "{agent}, {seen:?}: {}", shown());
        let now = look();
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(shown().contains(ANSWER), "{agent}, {seen:?}:\n{}", shown());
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
