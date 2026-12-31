//! The two shipped profiles that start Claude Code. Each test starts a paid
//! agent with the login of the person, and sends it one short message.
//!
//! At its end, a test removes the conversation of its temporary project, also
//! after a failure. The entry that trusts the folder of this project stays in the
//! file of Claude Code, because a running Claude Code of the person can write the
//! same file at that moment. Each step has a limit of its own, as in `stage.rs`. Where
//! somebody kills a test, its output names what can stay, and how to remove it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use serde_json::{Value, json};

use crate::real_places::some_profile_has_the_layer;
use crate::stage::{LOOK, Stage, TO_OPEN, home, program, within};

/// The start of an agent, or one short answer.
const LIMIT: Duration = Duration::from_secs(70);

/// The start of a login shell.
const TO_LOG_IN: Duration = Duration::from_secs(15);

/// The first answer of a program that possibly starts a sandbox.
const VERSION: Duration = Duration::from_secs(20);

/// A short error shows only until the tab closes, so the looks follow each other
/// closely.
const PAUSE: Duration = Duration::from_millis(50);

/// The agent draws the effect of one key before the next one.
const BETWEEN_KEYS: Duration = Duration::from_secs(1);

pub const SOLDIER: &str = "worker-host-test";

const BRIEF: &str = "## Order\n\nWhich color does a clear sky have at noon? Answer with one word \
                     in capital letters.\n\n## Done when\n\nYou gave the word.\n";

const ANSWER: &str = "BLUE";

fn profile_of(agent: &str) -> toml::Table {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/agents");
    let text = fs::read_to_string(folder.join(format!("{agent}.toml"))).unwrap();
    text.parse().unwrap()
}

/// The path of a profile that starts in the home of the user.
fn in_the_home(path: &str) -> PathBuf {
    home().join(path.strip_prefix("~/").unwrap())
}

/// The settings of the profile. The agent must report its events to the program of
/// the test, which is on no `PATH`.
fn settings_for_the_test(agent: &str) -> Value {
    let profile = profile_of(agent);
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
    settings
}

fn write_the_project(stage: &Stage, mut settings: Value) {
    let project = stage.path("project");
    fs::create_dir_all(project.join(".claude")).unwrap();
    // The project stands inside this repository. Claude Code reads the instructions of
    // each folder above, and asks about an import in them.
    let names = [
        "CLAUDE.md",
        "CLAUDE.local.md",
        "AGENTS.md",
        ".claude/CLAUDE.md",
    ];
    let above = project.ancestors().skip(1);
    let files = above.flat_map(|folder| names.map(|name| json!(folder.join(name))));
    settings["claudeMdExcludes"] = files.collect();
    let file = project.join(".claude/settings.json");
    fs::write(file, settings.to_string()).unwrap();
    let mut git = within(LOOK, "git");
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
    /// What stood there before the run, which stays.
    before: BTreeSet<PathBuf>,
}

impl Conversations {
    fn of(agent: &str, project: &Path) -> Self {
        let profile = profile_of(agent);
        let files = profile["conversation"]["files"].as_str().unwrap();
        let projects = files.strip_suffix("/*/{conversation}.jsonl").unwrap();
        // Claude Code names the folder by the path, with a `-` for each other sign.
        // A longer name ends with a hash, which this test does not know.
        let project = project.canonicalize().unwrap();
        let project = project.to_str().unwrap();
        let own = project.replace(|sign: char| !sign.is_ascii_alphanumeric(), "-");
        assert!(own.len() <= 200, "the path of the build is too long: {own}");
        let mut new = Self {
            projects: in_the_home(projects),
            own,
            before: BTreeSet::new(),
        };
        // nextest shows this text when the test fails or gets killed.
        eprintln!(
            "If this test gets killed, this command removes its conversation:\n  rm -r {}",
            new.projects.join(&new.own).display()
        );
        new.before = new.entries().into_iter().chain(new.folders()).collect();
        new
    }

    /// What stands in each folder.
    fn entries(&self) -> Vec<PathBuf> {
        let folders = self.folders().into_iter();
        let all = folders.filter_map(|folder| fs::read_dir(folder).ok());
        all.flatten().flatten().map(|one| one.path()).collect()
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
        let is_new = |place: &PathBuf| !self.before.contains(place);
        for entry in self.entries().into_iter().filter(is_new) {
            let _ = fs::remove_file(&entry).or_else(|_| fs::remove_dir_all(&entry));
        }
        // One that is not empty now holds something of another run.
        for folder in self.folders().into_iter().filter(is_new) {
            let _ = fs::remove_dir(folder);
        }
    }
}

/// The environment that the service gives to an agent: the one of a login shell
/// with the variables of `run.variables`. The two variables of the soldier itself
/// are missing, because no soldier is there yet.
fn environment(stage: &Stage) -> BTreeMap<String, String> {
    const MARK: &str = "the environment follows";
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
    // `env` clears the environment, so the `PATH` of the test still finds `timeout`.
    let mut command = within(TO_LOG_IN, "env");
    command.args(["-i", "PATH=/usr/local/bin:/usr/bin:/bin"]);
    for (name, value) in env::vars() {
        let of_a_login = ["HOME", "USER", "LOGNAME", "SHELL", "LANG"];
        if of_a_login.contains(&name.as_str()) || name.starts_with("LC_") {
            command.arg(format!("{name}={value}"));
        }
    }
    let runtime = stage.home_of("XDG_RUNTIME_DIR").display();
    command.arg(format!("XDG_RUNTIME_DIR={runtime}"));
    command.arg(&shell).current_dir(home());
    let text = format!("echo '{MARK}'; exec cat /proc/self/environ");
    let done = command.args(["-l", "-c", &text]).stdin(Stdio::null());
    let done = done.output().unwrap();
    let text = String::from_utf8_lossy(&done.stdout);
    let found = text.split_once(&format!("{MARK}\n"));
    let (_, all) = found.unwrap_or_else(|| panic!("{shell} gives no environment, {}", done.status));
    let own = all.split('\0').filter_map(|one| one.split_once('='));
    let own = own.filter(|(name, _)| !["PWD", "OLDPWD", "SHLVL", "_"].contains(name));
    let mut own: BTreeMap<String, String> = own
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();

    let get = ["config", "get", "run.variables", "--json"];
    let variables = stage.program(LOOK).args(get).output().unwrap();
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
    let arguments = profile["version"]["args"].as_array().unwrap().iter();
    let mut command = vec![agent];
    command.extend(arguments.map(|word| word.as_str().unwrap()));
    let mut version = within(VERSION, agent);
    version.args(&command[1..]).stdin(Stdio::null());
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

/// The soldier of the test in its tab.
pub struct Watched<'a> {
    stage: &'a Stage,
    /// The file with the settings that report the events.
    settings: &'a Path,
    /// The last text on its screen. It stays when the tab is gone.
    last: RefCell<String>,
}

impl Watched<'_> {
    /// Look at the screen, and fail with the last text where the tab is gone. A
    /// screen that nobody can read at this moment gives nothing.
    #[track_caller]
    pub fn screen(&self) -> Option<([Value; 2], String)> {
        let sessions = self.stage.sessions();
        let mut tabs = sessions.iter().flat_map(|session| {
            let tabs = session["tabs"].as_array().unwrap().iter();
            tabs.map(|tab| (&session["session"], tab))
        });
        let own = tabs.find(|(_, tab)| tab["soldier"] == SOLDIER);
        // Without any session, kitty did not answer, and the tab can be there.
        assert!(
            own.is_some() || sessions.is_empty(),
            "the tab is gone. {}",
            self.seen()
        );
        let (session, tab) = own?;
        let pid = tab["processes"][0]["pid"].clone();
        let input = json!({ "session": session, "tab": tab["tab"], "pid": pid });
        // The tab or its program can end after the look at the sessions.
        let output = self.stage.try_to_act(LOOK, "kitty", "screen", input);
        let output = output.status.success().then_some(output.stdout)?;
        let text: Value = serde_json::from_slice(&output).ok()?;
        let text = text["text"].as_str()?.to_owned();
        if !text.trim().is_empty() {
            self.last.replace(text.clone());
        }
        Some(([session.clone(), pid], text))
    }

    /// What a failure tells.
    pub fn seen(&self) -> String {
        let (state, last) = (self.state(), self.last.borrow());
        format!(
            "`list` gives the state `{state}`. {} The last text on the screen:\n{last}",
            self.settings()
        )
    }

    /// Whether the settings name a program that exists. It can still be missing inside
    /// the sandbox of an agent.
    fn settings(&self) -> String {
        let settings = fs::read(self.settings).unwrap_or_default();
        let settings: Value = serde_json::from_slice(&settings).unwrap_or_default();
        let command = &settings["hooks"]["SessionStart"][0]["hooks"][0]["command"];
        let program = command.as_str().and_then(|text| text.rsplit('\'').nth(1));
        let program = program.unwrap_or("");
        let is_there = if Path::new(program).is_file() {
            "exists"
        } else {
            "does not exist"
        };
        let file = self.settings.display();
        format!("`{file}` names the program `{program}`, which {is_there} outside a sandbox.")
    }

    pub fn state(&self) -> String {
        let list = self.stage.program(LOOK).args(["list", "--json"]).output();
        let list = list.unwrap();
        let list: Value = serde_json::from_slice(&list.stdout).unwrap_or_default();
        let state = list["soldiers"][0]["state"].as_str();
        state.unwrap_or("").to_owned()
    }

    fn conversation(&self) -> Option<String> {
        let state = self.stage.home_of("XDG_STATE_HOME");
        let folder = fs::read_dir(state.join("agents-army/soldiers")).ok()?;
        let mut texts = folder
            .flatten()
            .filter_map(|file| fs::read(file.path().join("soldier.json")).ok());
        let soldier: Value = serde_json::from_slice(&texts.next()?).ok()?;
        soldier["conversation"].as_str().map(str::to_owned)
    }

    /// Claude Code asks about each new folder, and its first choice is `No`. It
    /// reads no key directly after its start, so a look follows each key.
    #[track_caller]
    pub fn wait_for_the_start(&self) -> String {
        let start = Instant::now();
        let mut key = Instant::now();
        loop {
            if let Some(id) = self.conversation() {
                return id;
            }
            let screen = self.screen();
            assert!(
                start.elapsed() < LIMIT,
                "no event of the start. If the agent runs in a sandbox, its program or its \
                 socket can be out of reach there, which this test cannot see from outside. \
                 If the agent has profiles, the one in use can leave these settings out. {}",
                self.seen()
            );
            if let Some(([session, pid], text)) = screen
                && key.elapsed() > BETWEEN_KEYS
            {
                key = Instant::now();
                let mut chosen = text.lines().filter(|line| line.contains('❯'));
                if chosen
                    .clone()
                    .any(|line| line.contains("Yes, I trust this folder"))
                {
                    self.stage.press(&session, &pid, "\\r");
                } else if chosen.any(|line| line.contains("No, exit")) {
                    self.stage.press(&session, &pid, "\\e[B");
                }
            }
            thread::sleep(PAUSE);
        }
    }
}

/// A soldier in its tab. The fields drop in this order.
pub struct Opened {
    pub stage: Stage,
    conversations: Conversations,
    /// The file with the settings that report the events.
    settings: PathBuf,
}

/// Open a soldier with this agent and these settings. The project has more settings
/// of its own.
pub fn open(agent: &str, settings: &Value, mut of_the_project: Value) -> Opened {
    let mut stage = Stage::new();
    let profile = profile_of(agent);
    let file = if agent == "claude-session" {
        let file = in_the_home(profile["settings"]["file"].as_str().unwrap());
        // The settings count only in a profile beside their folder.
        let profiles = file.parent().unwrap().with_file_name("profiles");
        some_profile_has_the_layer(&profiles).unwrap_or_else(|why| panic!("{why}"));
        stage.use_the_real_places();
        let created = stage.created.file(&file, &settings.to_string());
        created.unwrap_or_else(|why| panic!("{why}"));
        file
    } else {
        of_the_project["hooks"] = settings["hooks"].clone();
        stage.path("project/.claude/settings.json")
    };
    write_the_project(&stage, of_the_project);
    let conversations = Conversations::of(agent, &stage.path("project"));
    let mut opened = Opened {
        stage,
        conversations,
        settings: file,
    };
    let stage = &mut opened.stage;
    let folder = stage.path("config/agents-army");
    fs::create_dir(&folder).unwrap();
    let text = format!(
        "[places]\nterminal = \"kitty\"\nfirst_tab = []\n\
         [[agents.list]]\nid = \"{agent}\"\ncommand = [\"{agent}\"]\n\
         args = [\"--model=haiku\"]\n"
    );
    fs::write(folder.join("config.toml"), text).unwrap();
    let brief = stage.path("brief.md");
    fs::write(&brief, BRIEF).unwrap();
    stage.start_the_service();
    the_program_must_start(stage, agent);
    // While this session is in the list, a tab that is missing there closed.
    stage.open_the_first_session();

    let name = format!("--name={SOLDIER}");
    let words = ["open", "worker", "--tab", &name, "--agent", agent];
    let mut open = stage.program(TO_OPEN);
    open.args(words).arg("--brief").arg(&brief);
    let done = open.current_dir(stage.path("project")).output().unwrap();
    assert!(done.status.success(), "{done:?}");
    opened
}

impl Opened {
    pub fn watch(&self) -> Watched<'_> {
        Watched {
            stage: &self.stage,
            settings: &self.settings,
            last: RefCell::default(),
        }
    }
}

impl Watched<'_> {
    /// Wait until the first message has its answer.
    #[track_caller]
    pub fn wait_for_the_answer(&self) {
        // The event of the first message starts the work, and its end stops it.
        let mut seen = vec!["starting".to_owned()];
        let start = Instant::now();
        while !(seen.contains(&"working".to_owned()) && seen.last().unwrap() == "idle") {
            let now = self.state();
            if seen.last() != Some(&now) {
                seen.push(now);
            }
            let _ = self.screen();
            assert!(start.elapsed() < LIMIT, "{seen:?}. {}", self.seen());
            thread::sleep(PAUSE);
        }
        let _ = self.screen();
        let shown = self.last.borrow().contains(ANSWER);
        assert!(shown, "{seen:?}. {}", self.seen());
    }
}

fn one_answer_of(agent: &str) {
    let opened = open(agent, &settings_for_the_test(agent), json!({}));
    let watched = opened.watch();
    assert_ne!(watched.wait_for_the_start(), "");
    watched.wait_for_the_answer();
    // Without this folder, the end of the test would leave the conversation.
    assert_eq!(opened.conversations.folders().len(), 1);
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
