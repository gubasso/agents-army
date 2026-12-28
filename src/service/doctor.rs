//! The checks of the agents. They change no file, and they need no service.

use std::collections::BTreeSet;
use std::io;
use std::time::Duration;

use tokio::process::Command;

use super::agents::find_program;
use crate::adapters::environment::{self, Variables};
use crate::adapters::folders::Folders;
use crate::adapters::{files, process};
use crate::config::profile::{
    self,
    agent::{Agent, Settings, Version},
};
use crate::config::{Configuration, Context};
use crate::domain::check::{Check, CheckResult};
use crate::domain::gap::Gap;
use crate::domain::path_pattern::PathPattern;
use crate::domain::settings::holds;
use crate::domain::text::visible;
use crate::domain::version;

/// How long an agent can take to print its version.
const LIMIT: Duration = Duration::from_secs(10);

/// The most characters of an output that a check shows.
const LONGEST_OUTPUT: usize = 2000;

const NOT_CHECKED: &str = "The agent was not checked.";

const fn check(
    name: &'static str,
    result: CheckResult,
    text: String,
    next: Option<String>,
) -> Check {
    Check {
        category: "agents",
        name,
        result,
        text,
        next,
        waits_for_the_configuration: false,
    }
}

/// A check that needs a right configuration.
fn waits_for_the_configuration(name: &'static str, text: String) -> Check {
    let next = Some("Run `agents-army doctor config`.".to_owned());
    Check {
        waits_for_the_configuration: true,
        ..check(name, CheckResult::Skipped, text, next)
    }
}

/// Check each agent that a key names or that a live session has, and note each
/// other one.
pub async fn agents(
    folders: &Folders,
    of_the_sessions: Result<BTreeSet<String>, String>,
) -> io::Result<Vec<Check>> {
    let configuration = Configuration::load(folders, &Context::General);
    let configuration = configuration.map_err(io::Error::other)?;
    let mut checks = Vec::new();
    let mut in_use = BTreeSet::new();
    if configuration.is_closed {
        let file = folders.config_file().display().to_string();
        let text =
            format!("nobody knows the agents that `{file}` names, because no one can read it");
        checks.push(waits_for_the_configuration("in-use", text));
    } else {
        in_use.extend(configuration.named_agents());
    }
    let knows_all = of_the_sessions.is_ok() && !configuration.is_closed;
    match of_the_sessions {
        Ok(names) => in_use.extend(names),
        Err(why) => {
            let text = format!("nobody knows the agents of the live sessions, because {why}");
            let next = Some("Run `agents-army doctor service`.".to_owned());
            checks.push(check("in-use", CheckResult::Skipped, text, next));
        }
    }
    let variables = environment::of_a_login().await.map(|mut variables| {
        environment::remove_the_marks_of_a_wrapper(&mut variables);
        variables
    });
    let variables = variables.map_err(|error| error.to_string());
    for name in &in_use {
        checks.extend(of_an_agent(folders, name, variables.as_ref()).await);
    }
    if !configuration.is_closed {
        let user = if knows_all {
            "no key and no live session uses it"
        } else {
            "no key uses it"
        };
        let names = profile::names::<Agent>(folders);
        let others = names.iter().filter(|name| !in_use.contains(*name));
        checks.extend(others.map(|name| {
            let text = format!("{}: {user}", visible(name));
            check("in-use", CheckResult::Note, text, None)
        }));
    }
    Ok(checks)
}

async fn of_an_agent(
    folders: &Folders,
    name: &str,
    variables: Result<&Variables, &String>,
) -> Vec<Check> {
    let shown = visible(name);
    // The check of the configuration names each mistake with its line.
    let loaded = profile::load::<Agent>(folders, name);
    let Some(agent) = loaded.and_then(|loaded| loaded.content.ok()) else {
        let text = format!("{shown}: the configuration holds no right profile with this name");
        return vec![waits_for_the_configuration("profile", text)];
    };
    let mut checks = match variables {
        Ok(variables) => of_the_program(name, &agent, variables).await,
        Err(why) => {
            let next = Some("Correct the files of your login shell.".to_owned());
            let text = format!("{shown}: its program was not looked for, because {why}");
            vec![check("program", CheckResult::Skipped, text, next)]
        }
    };
    checks.extend(
        agent
            .settings
            .as_ref()
            .map(|settings| of_the_settings(folders, name, settings)),
    );
    checks.extend(agent.gaps().iter().map(|gap| of_a_gap(&shown, gap)));
    checks
}

fn of_a_gap(agent: &str, gap: &Gap) -> Check {
    let text = format!("{agent}: it has no `{}`: {}", gap.ability, gap.effect);
    check("gap", CheckResult::Note, text, None)
}

async fn of_the_program(name: &str, agent: &Agent, variables: &Variables) -> Vec<Check> {
    let shown = visible(name);
    let program = find_program(name, &agent.start[0], variables, NOT_CHECKED);
    let is_there = program.is_ok();
    let mut checks = vec![match program {
        Ok(file) => {
            let text = format!("{shown}: its program is `{}`", file.display());
            check("program", CheckResult::Ok, text, None)
        }
        Err(failure) => {
            let text = format!("{shown}: {}", failure.why);
            check(
                "program",
                CheckResult::Failed,
                text,
                failure.next.map(Into::into),
            )
        }
    }];
    let Some(version) = &agent.version else {
        return checks;
    };
    let Some(lowest) = &version.lowest else {
        return checks;
    };
    checks.push(if is_there {
        of_the_version(name, version, lowest, variables).await
    } else {
        let text = format!("{shown}: its version is not known, because its program is missing");
        check("version", CheckResult::Skipped, text, None)
    });
    checks
}

async fn of_the_version(
    name: &str,
    version: &Version,
    lowest: &version::Version,
    variables: &Variables,
) -> Check {
    let shown = visible(name);
    let words = version.command.join(" ");
    let failed = |why: String, next: String| {
        let text = format!("{shown}: {why}");
        check("version", CheckResult::Failed, text, Some(next))
    };
    let own = match print_the_version(name, &version.command, variables).await {
        Ok(own) => own,
        Err(why) => {
            let next = format!("Run `{}` in a terminal.", visible(&words));
            return failed(why, next);
        }
    };
    if own.is_at_least(lowest) {
        let text = format!("{shown}: its version is {own}, and the lowest one is {lowest}");
        check("version", CheckResult::Ok, text, None)
    } else {
        let why = format!("its version is {own}, and it needs {lowest}");
        failed(why, format!("Install the version {lowest} or a later one."))
    }
}

/// The version that a program prints, or why nobody knows it.
async fn print_the_version(
    name: &str,
    command: &[String],
    variables: &Variables,
) -> Result<version::Version, String> {
    let program = find_program(name, &command[0], variables, NOT_CHECKED);
    let program = program.map_err(|failure| failure.why)?;
    let mut run = Command::new(program);
    run.args(&command[1..]).env_clear().envs(variables);
    run.current_dir(variables.get("HOME").map_or("/", String::as_str));
    let words = visible(&command.join(" "));
    let done = process::run(run, b"", LIMIT).await;
    let done = done.map_err(|error| {
        let why = error.get_ref();
        let slow = why.and_then(|why| why.downcast_ref::<process::TooSlow>());
        let end = slow.map_or_else(String::new, |slow| {
            format!(". {}", shown_output(&slow.stdout, &slow.stderr))
        });
        format!("`{words}` did not work: {error}{end}")
    })?;
    let output = shown_output(&done.stdout, &done.stderr);
    if !done.is_ok {
        return Err(format!("`{words}` failed. {output}"));
    }
    version::Version::find(&String::from_utf8_lossy(&done.stdout))
        .ok_or_else(|| format!("`{words}` printed no version. {output}"))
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
        |(end, _)| format!("It printed: {}…", &text[..end]),
    )
}

fn of_the_settings(folders: &Folders, name: &str, settings: &Settings) -> Check {
    let shown = visible(name);
    let home = folders.home.display().to_string();
    let path = PathPattern::parse(&settings.file);
    let path = path.map_or_else(|_| settings.file.clone(), |path| path.expand(&home));
    let missing = |why: String| {
        let text = format!("{shown}: {why}, so its events can be missing");
        let next = format!(
            "Run `agents-army agent settings {shown}`, and add the text to `{}`.",
            visible(&path)
        );
        check("settings", CheckResult::Failed, text, Some(next))
    };
    let file = visible(&path);
    match files::read(path.as_ref(), files::BY_HAND) {
        Ok(Some(own)) if holds(&String::from_utf8_lossy(&own), &settings.text) => {
            let text = format!("{shown}: `{file}` holds its settings");
            check("settings", CheckResult::Ok, text, None)
        }
        Ok(Some(_)) => missing(format!("`{file}` does not hold its settings")),
        Ok(None) => missing(format!("`{file}` is missing")),
        Err(error) => missing(format!("`{file}` cannot be read: {error}")),
    }
}
