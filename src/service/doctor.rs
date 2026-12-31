//! The checks of the agents. They change no file. The service makes them, and the
//! command makes them itself where no service answers.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;
use tokio::process::Command;
use tokio::task::JoinHandle;

use super::Service;
use super::agents::find_program;
use super::own_conversation;
use crate::adapters::action::own_file;
use crate::adapters::environment::{self, Variables};
use crate::adapters::folders::Folders;
use crate::adapters::{files, process};
use crate::config::profile::{
    self,
    agent::{Agent, Settings},
};
use crate::config::{Configuration, Context};
use crate::domain::check::{Finding, HostCheck, HostCheckName as Name, HostLook, Look};
use crate::domain::enabled::{Enabled, Surroundings};
use crate::domain::path_pattern::PathPattern;
use crate::domain::settings::{holds, holds_the_calls};
use crate::domain::text::{in_a_shell, visible};
use crate::domain::version;
use crate::protocol::{Answer, Exit, Failure, Reply};

/// How long one look at the host can take.
const LIMIT: Duration = Duration::from_secs(10);

/// The most characters of an output that a check shows.
const LONGEST_OUTPUT: usize = 2000;

const NOT_CHECKED: &str = "The agent was not checked.";

/// The name of this program on the `PATH` of the user.
const OWN_NAME: &str = "agents-army";

const CORRECT_THE_SHELL: &str = "Correct the files of your login shell.";

fn check(
    look: Look,
    name: Name,
    finding: Finding,
    text: String,
    next: Option<String>,
) -> HostCheck {
    HostCheck {
        name,
        result: look.result_of(finding),
        text,
        next,
        waits_for_the_configuration: finding == Finding::Waits,
    }
}

/// A check that needs a right configuration.
fn waits_for_the_configuration(name: Name, text: String) -> HostCheck {
    let next = Some("Run `agents-army doctor config`.".to_owned());
    check(Look::default(), name, Finding::Waits, text, next)
}

/// What the soldiers use.
#[derive(Debug, Default)]
struct InUse {
    /// The ids of their agents, also the ones that left `agents.list`.
    ids: BTreeSet<String>,
    /// The profiles of their agents that no entry has any more.
    profiles: BTreeSet<String>,
}

pub fn not_checked(error: &io::Error) -> Failure {
    let what = "The host was not checked.";
    Failure::new(Exit::Failed, "service/runtime", what, error.to_string())
}

/// The checks of the service, which knows each soldier and its own program.
pub async fn of_the_service(service: &Service, what: HostLook) -> Answer {
    let checks = match what {
        HostLook::Agents => {
            let soldiers = service.soldiers.all();
            let soldiers = soldiers.map(|soldiers| InUse {
                ids: soldiers.iter().map(|one| one.agent.clone()).collect(),
                profiles: soldiers.iter().map(|one| one.profile.clone()).collect(),
            });
            let soldiers = soldiers.map_err(|error| error.to_string());
            agents(&service.folders, soldiers, false).await
        }
        HostLook::LoginShell => match own_file() {
            Ok(program) => Ok(vec![login_shell(Look::default(), Ok(&program)).await]),
            Err(error) => Err(error),
        },
        HostLook::Conversations => {
            let notes = own_conversation::notes(service).await;
            notes.map_err(io::Error::other)
        }
    };
    checks
        .map(Reply::HostChecks)
        .map_err(|error| not_checked(&error))
}

/// The checks of the command itself, where the service gives no answer. `why` tells
/// the cause.
pub async fn of_the_command(
    folders: &Folders,
    what: HostLook,
    why: String,
    is_inside: bool,
) -> io::Result<Vec<HostCheck>> {
    let look = Look {
        is_inside,
        ..Look::default()
    };
    match what {
        HostLook::Agents => agents(folders, Err(why), is_inside).await,
        HostLook::LoginShell => Ok(vec![login_shell(look, Err(&why)).await]),
        // Only the service knows them, and another check tells that it gives no answer.
        HostLook::Conversations => Ok(Vec::new()),
    }
}

async fn variables_of_a_login() -> Result<Variables, String> {
    let variables = environment::of_a_login_within(LIMIT).await;
    let mut variables = variables.map_err(|error| error.to_string())?;
    environment::remove_the_marks_of_a_wrapper(&mut variables);
    Ok(variables)
}

/// Check each agent that a key names or that a soldier has, and note each other one.
async fn agents(
    folders: &Folders,
    of_the_soldiers: Result<InUse, String>,
    is_inside: bool,
) -> io::Result<Vec<HostCheck>> {
    let configuration = Configuration::load(folders, &Context::General);
    let configuration = configuration.map_err(io::Error::other)?;
    let look = Look {
        is_inside,
        ..Look::default()
    };
    let mut checks = Vec::new();
    let mut of_the_keys = BTreeSet::new();
    let mut profiles_in_use = BTreeSet::new();
    let mut by_default = BTreeSet::new();
    if configuration.is_closed {
        let file = folders.config_file().display().to_string();
        let text =
            format!("nobody knows the agents that `{file}` names, because no one can read it");
        checks.push(waits_for_the_configuration(Name::InUse, text));
    } else {
        of_the_keys = configuration.agents_of_the_file();
        by_default = configuration.named_agents();
    }
    let knows_all = of_the_soldiers.is_ok() && !configuration.is_closed;
    match of_the_soldiers {
        Ok(found) => {
            of_the_keys.extend(found.ids);
            profiles_in_use = found.profiles;
        }
        Err(why) => {
            let text = format!("nobody knows the agents of the soldiers, because {why}");
            let next = Some("Run `agents-army doctor service`.".to_owned());
            checks.push(check(look, Name::InUse, Finding::Follows, text, next));
        }
    }
    let variables = Arc::new(variables_of_a_login().await);
    let enabled = configuration.agents().unwrap_or_default();
    let checked: BTreeSet<&String> = of_the_keys.union(&by_default).collect();
    // The agents answer at the same time, so many slow ones take no longer than one.
    let mut own = Vec::new();
    for name in &checked {
        let look = Look {
            is_by_default: !of_the_keys.contains(*name),
            ..look
        };
        own.push(match enabled.iter().find(|one| one.id == **name) {
            Some(one) => {
                let (folders, one, variables) = (folders.clone(), one.clone(), variables.clone());
                Checks::Later(tokio::spawn(async move {
                    of_an_agent(look, &folders, &one, (*variables).as_ref()).await
                }))
            }
            None => Checks::Now(of_an_unknown_one(look, &configuration, name)),
        });
    }
    for own in own {
        match own {
            Checks::Now(check) => checks.push(check),
            Checks::Later(task) => checks.extend(task.await.map_err(io::Error::other)?),
        }
    }
    if !configuration.is_closed {
        let user = if knows_all {
            "no key and no soldier uses it"
        } else {
            "no key uses it"
        };
        // A profile with no agent of its own stands here too.
        let profiles = profile::names::<Agent>(folders).into_iter();
        let alone = profiles.filter(|name| enabled.iter().all(|one| one.profile() != name));
        let alone = alone.filter(|name| !profiles_in_use.contains(name));
        let names: Vec<String> = enabled
            .iter()
            .map(|one| one.id.clone())
            .chain(alone)
            .collect();
        let others = names.iter().filter(|name| !checked.contains(name));
        checks.extend(others.map(|name| {
            let text = format!("{}: {user}", visible(name));
            check(look, Name::InUse, Finding::Fact, text, None)
        }));
    }
    Ok(checks)
}

/// The checks of one agent.
enum Checks {
    Now(HostCheck),
    Later(JoinHandle<Vec<HostCheck>>),
}

/// Whether a new login shell finds the program of the service, or why nobody knows that
/// program.
async fn login_shell(look: Look, program: Result<&Path, &str>) -> HostCheck {
    let variables = variables_of_a_login().await;
    let check = |finding, text, next| check(look, Name::LoginShell, finding, text, next);
    let path = match &variables {
        Ok(variables) => variables.get("PATH").map_or("", String::as_str),
        Err(why) => {
            let text = format!("nobody knows if a login shell finds `{OWN_NAME}`: {why}");
            return check(Finding::Unknown, text, Some(CORRECT_THE_SHELL.to_owned()));
        }
    };
    let found = process::find_program(OWN_NAME, path);
    let shown = |file: &Path| visible(&file.display().to_string());
    match (found, program) {
        (None, program) => {
            let folder = program.ok().and_then(Path::parent);
            let folder = folder.map_or_else(
                || "the folder of the program".to_owned(),
                |folder| format!("`{}`", shown(folder)),
            );
            let text = format!("a new login shell finds no `{OWN_NAME}` on its `PATH`");
            let next = format!("Add {folder} to the `PATH` in the files of your login shell.");
            check(Finding::Absent, text, Some(next))
        }
        (Some(found), Err(why)) => {
            let text = format!(
                "a new login shell finds `{}`, and nobody knows the program of the service: {why}",
                shown(&found)
            );
            let next = "Run the command again when the service answers.".to_owned();
            check(Finding::Follows, text, Some(next))
        }
        (Some(found), Ok(own)) => {
            let real = |file: &Path| file.canonicalize().unwrap_or_else(|_| file.to_owned());
            let (shown_own, shown_found) = (shown(own), shown(&found));
            if real(&found) == real(own) {
                let text = format!("a new login shell finds `{shown_found}`, as the service does");
                return check(Finding::Right, text, None);
            }
            let text = format!(
                "a new login shell finds `{shown_found}`, and the service is `{shown_own}`"
            );
            let next = format!(
                "Remove `{shown_found}`, or let `{shown_own}` stand first on the `PATH` in the \
                 files of your login shell."
            );
            check(Finding::Wrong, text, Some(next))
        }
    }
}

/// A key or a soldier names an agent that the user did not enable.
fn of_an_unknown_one(look: Look, configuration: &Configuration, name: &str) -> HostCheck {
    let shown = visible(name);
    if configuration.agents().is_none() || configuration.named_agents().contains(name) {
        let text = format!("{shown}: the configuration enables no agent with this id");
        // Outside its project, `doctor config` shows no mistake of a section. A
        // mistake in the list comes first, because the entry can be there.
        if configuration.agents().is_some()
            && let Some(place) = configuration.only_in_a_project(name)
        {
            let next = format!(
                "Name an agent of `agents.list` at {place}, or add an entry with the id \
                 `{shown}`."
            );
            return HostCheck {
                next: Some(next),
                ..waits_for_the_configuration(Name::Profile, text)
            };
        }
        return waits_for_the_configuration(Name::Profile, text);
    }
    let text = format!(
        "{shown}: a soldier has this agent, and `agents.list` holds no entry with its id, so the \
         soldier cannot start again"
    );
    let next = format!("Add an entry with the id `{shown}` to `agents.list`.");
    check(look, Name::Profile, Finding::Wrong, text, Some(next))
}

async fn of_an_agent(
    look: Look,
    folders: &Folders,
    enabled: &Enabled,
    variables: Result<&Variables, &String>,
) -> Vec<HostCheck> {
    let name = enabled.id.as_str();
    let shown = visible(name);
    // The check of the configuration names each mistake with its line.
    let loaded = profile::load::<Agent>(folders, enabled.profile());
    let Some(agent) = loaded.and_then(|loaded| loaded.content.ok()) else {
        let text = format!("{shown}: the configuration holds no right profile for this agent");
        return vec![waits_for_the_configuration(Name::Profile, text)];
    };
    let mut checks = match variables {
        Ok(variables) => of_the_program(look, folders, enabled, &agent, variables).await,
        Err(why) => {
            let next = Some(CORRECT_THE_SHELL.to_owned());
            let text = format!("{shown}: its program was not looked for, because {why}");
            vec![check(look, Name::Program, Finding::Unknown, text, next)]
        }
    };
    checks.extend(
        agent
            .settings
            .as_ref()
            .map(|settings| of_the_settings(look, folders, name, settings)),
    );
    checks.extend(agent.gaps().iter().map(|gap| {
        let text = format!("{shown}: it has no `{}`: {}", gap.ability, gap.effect);
        check(look, Name::Gap, Finding::Fact, text, None)
    }));
    checks
}

async fn of_the_program(
    look: Look,
    folders: &Folders,
    enabled: &Enabled,
    agent: &Agent,
    variables: &Variables,
) -> Vec<HostCheck> {
    let name = enabled.id.as_str();
    let shown = visible(name);
    let outside = match Outside::new() {
        Ok(outside) => outside,
        Err(error) => {
            let text = format!("{shown}: no empty folder for its command can be made: {error}");
            let next = "Make sure that this user can write in the folder for temporary files.";
            let next = Some(next.to_owned());
            return vec![check(look, Name::Program, Finding::Absent, text, next)];
        }
    };
    let command = outside.words(enabled, folders);
    let program = find_program(name, &command[0], variables, NOT_CHECKED);
    let is_there = program.is_ok();
    let mut checks = vec![match program {
        Ok(file) => {
            let text = format!("{shown}: its program is `{}`", file.display());
            check(look, Name::Program, Finding::Right, text, None)
        }
        Err(failure) => {
            let text = format!("{shown}: {}", failure.why);
            let next = failure.next.map(Into::into);
            check(look, Name::Program, Finding::Absent, text, next)
        }
    }];
    let Some(version) = &agent.version else {
        return checks;
    };
    let Some(lowest) = &version.lowest else {
        return checks;
    };
    checks.push(if is_there {
        let command = [command, version.args.clone()].concat();
        let (words, next) = if enabled.needs_a_soldier() {
            let next = format!(
                "Correct the `command` of the entry `{shown}` in `agents.list`, or the tool that \
                 it starts."
            );
            let words = [&enabled.command[..], &version.args].concat();
            (in_a_shell(&words), next)
        } else {
            let words = in_a_shell(&command);
            let next = format!("Run `{}` in a terminal.", visible(&words));
            (words, next)
        };
        let own = print_the_version(name, &words, &command, &outside, variables).await;
        of_the_version(look, &shown, next, own, lowest)
    } else {
        let text = format!("{shown}: its version is not known, because its program is missing");
        check(look, Name::Version, Finding::Follows, text, None)
    });
    checks
}

/// The place of a command that belongs to no soldier: one new empty folder, which
/// goes away with this value.
struct Outside {
    _folder: TempDir,
    path: PathBuf,
    program: PathBuf,
}

impl Outside {
    fn new() -> io::Result<Self> {
        let folder = tempfile::tempdir()?;
        Ok(Self {
            path: folder.path().canonicalize()?,
            program: own_file()?,
            _folder: folder,
        })
    }

    fn words(&self, enabled: &Enabled, folders: &Folders) -> Vec<String> {
        let folder = self.path.display().to_string();
        let around = Surroundings {
            dir: &folder,
            socket_dir: &folder,
            scratch: &folder,
            program: &self.program.display().to_string(),
        };
        enabled.words(&around, &folders.home.display().to_string())
    }
}

/// The check of a version. `next` helps where the command printed none.
fn of_the_version(
    look: Look,
    shown: &str,
    next: String,
    own: Result<version::Version, NoVersion>,
    lowest: &version::Version,
) -> HostCheck {
    let check = |finding, why: String, next| {
        let text = format!("{shown}: {why}");
        check(look, Name::Version, finding, text, next)
    };
    match own {
        Err(NoVersion { finding, why }) => check(finding, why, Some(next)),
        Ok(own) if own.is_at_least(lowest) => {
            let why = format!("its version is {own}, and the lowest one is {lowest}");
            check(Finding::Right, why, None)
        }
        Ok(own) => {
            let why = format!("its version is {own}, and it needs {lowest}");
            let next = format!("Install the version {lowest} or a later one.");
            check(Finding::Wrong, why, Some(next))
        }
    }
}

/// Why nobody knows a version.
struct NoVersion {
    finding: Finding,
    why: String,
}

/// The version that a program prints, or why nobody knows it.
async fn print_the_version(
    name: &str,
    words: &str,
    command: &[String],
    outside: &Outside,
    variables: &Variables,
) -> Result<version::Version, NoVersion> {
    let program = find_program(name, &command[0], variables, NOT_CHECKED);
    let failed = |why| NoVersion {
        finding: Finding::Absent,
        why,
    };
    let program = program.map_err(|failure| failed(failure.why))?;
    let mut run = Command::new(program);
    run.args(&command[1..]).env_clear().envs(variables);
    run.current_dir(&outside.path);
    // A tool around the agent can read them in place of the words in braces.
    for name in ["AGENTS_ARMY_SOCKET_DIR", "AGENTS_ARMY_SCRATCH"] {
        run.env(name, &outside.path);
    }
    let words = visible(words);
    let done = process::run(run, b"", LIMIT, process::Ends::TheGroup).await;
    let done = done.map_err(|error| {
        let why = error.get_ref();
        let slow = why.and_then(|why| why.downcast_ref::<process::TooSlow>());
        let end = slow.map_or_else(String::new, |slow| {
            format!(". {}", shown_output(&slow.stdout, &slow.stderr))
        });
        NoVersion {
            // Nobody saw an answer, and it can still come.
            finding: slow.map_or(Finding::Absent, |_| Finding::Unknown),
            why: format!("`{words}` did not work: {error}{end}"),
        }
    })?;
    let output = shown_output(&done.stdout, &done.stderr);
    if !done.is_ok {
        return Err(failed(format!("`{words}` failed. {output}")));
    }
    version::Version::find(&String::from_utf8_lossy(&done.stdout))
        .ok_or_else(|| failed(format!("`{words}` printed no version. {output}")))
}

/// What a command printed, in one line.
fn shown_output(stdout: &[u8], stderr: &[u8]) -> String {
    let all = [stdout, stderr].map(String::from_utf8_lossy);
    let lines = all.iter().flat_map(|text| text.lines()).map(str::trim);
    let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        return "It printed nothing".to_owned();
    }
    let text = visible(&lines.join(" "));
    let end = text.char_indices().nth(LONGEST_OUTPUT);
    end.map_or_else(
        || format!("It printed: {text}"),
        |(end, _)| format!("It printed: {}...", &text[..end]),
    )
}

fn of_the_settings(look: Look, folders: &Folders, name: &str, settings: &Settings) -> HostCheck {
    let shown = visible(name);
    let home = folders.home.display().to_string();
    let path = PathPattern::parse(&settings.file);
    let path = path.map_or_else(|_| settings.file.clone(), |path| path.expand(&home));
    let file = visible(&path);
    let own = |finding, why: String| {
        let text = format!("{shown}: {why}");
        let next =
            format!("Run `agents-army agent settings {shown}`, and add the text to `{file}`.");
        check(look, Name::Settings, finding, text, Some(next))
    };
    let absent = |why: String| {
        own(
            Finding::Absent,
            format!("{why}, so its events can be missing"),
        )
    };
    match files::read(path.as_ref(), files::BY_HAND) {
        Ok(Some(text)) => {
            let text = String::from_utf8_lossy(&text);
            if holds(&text, &settings.text) {
                let text = format!("{shown}: `{file}` holds its settings");
                check(look, Name::Settings, Finding::Right, text, None)
            } else if holds_the_calls(&text, &settings.text) {
                let why =
                    format!("`{file}` holds each call of an event, and not all other settings");
                own(Finding::Fact, why)
            } else {
                let why = format!(
                    "`{file}` does not hold each call of `agents-army event`, so its events can \
                     be missing"
                );
                own(Finding::Wrong, why)
            }
        }
        Ok(None) => absent(format!("`{file}` is missing")),
        Err(error) => absent(format!("`{file}` cannot be read: {error}")),
    }
}
