//! `doctor service`.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use super::{LIMIT, find_folders, show};
use crate::adapters::history::LIMIT_OF_A_CHECK;
use crate::adapters::{files, folders, notifications};
use crate::commands::client;
use crate::domain::check::{Check, CheckResult};
use crate::protocol::{Damaged, Exit, Failure, Health, Reply, Request, StateFiles};
use crate::{service, ui};

const NOT_CHECKED: &str = "The service was not checked.";

/// How long the check waits for the look at the files. The look stops first.
const LIMIT_OF_THE_FILES: Duration = LIMIT_OF_A_CHECK.saturating_add(Duration::from_secs(30));

/// After this time, the command says what it waits for.
const SILENCE: Duration = Duration::from_secs(1);

/// The version of this command.
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn run(as_json: bool) -> Result<Exit, Failure> {
    let health = health();
    let mut checks = vec![of_the_unit()];
    checks.extend(of_the_sockets(&health));
    checks.push(of_the_version(&health));
    checks.extend(of_the_files(&health)?);
    checks.push(of_the_notifications(&health));
    show(&checks, as_json)
}

/// What the service tells about itself, or why it tells nothing.
fn health() -> Result<Health, Failure> {
    let socket = client::socket_of_the_caller(NOT_CHECKED)?;
    let reply = client::call_once(&socket, &Request::Health, Some(LIMIT), NOT_CHECKED)?;
    let Reply::Health(health) = reply else {
        return Err(client::wrong_answer(NOT_CHECKED));
    };
    Ok(health)
}

const fn check(
    name: &'static str,
    result: CheckResult,
    text: String,
    next: Option<String>,
) -> Check {
    Check {
        category: "service",
        name,
        result,
        text,
        next,
        waits_for_the_configuration: false,
    }
}

fn of_the_unit() -> Check {
    let of =
        |result, text, next: Option<&str>| check("unit", result, text, next.map(str::to_owned));
    let setup = Some("Install the unit with `agents-army setup`.");
    let Some(unit) = folders::service_unit() else {
        let text = "nobody knows the folder of the unit, because `HOME` is not set";
        return of(CheckResult::Failed, text.to_owned(), Some("Set `HOME`."));
    };
    let shown = unit.display();
    match files::read(&unit, files::BY_HAND) {
        Ok(Some(_)) => of(
            CheckResult::Ok,
            format!("systemd has the unit `{shown}`"),
            None,
        ),
        Ok(None) => {
            let text = format!("the unit `{shown}` is missing, so nothing starts the service");
            of(CheckResult::Failed, text, setup)
        }
        Err(error) => {
            let text = format!("nobody can read the unit `{shown}`: {error}");
            of(CheckResult::Failed, text, setup)
        }
    }
}

fn of_the_sockets(health: &Result<Health, Failure>) -> Vec<Check> {
    match health {
        Err(failure) => {
            let next = failure.next.as_ref().map(ToString::to_string);
            vec![check(
                "sockets",
                CheckResult::Failed,
                failure.why.clone(),
                next,
            )]
        }
        Ok(health) if health.closed.is_empty() => {
            let text = "the service answers, and the socket of each session is open";
            vec![check("sockets", CheckResult::Ok, text.to_owned(), None)]
        }
        Ok(health) => {
            let closed = health.closed.iter().map(|session| {
                let text = format!("the socket of `{session}` is not open, so it has no commands");
                let next = "Restart the service, which opens each socket.".to_owned();
                check("sockets", CheckResult::Failed, text, Some(next))
            });
            closed.collect()
        }
    }
}

fn of_the_version(health: &Result<Health, Failure>) -> Check {
    let other = "Restart the service, so that it has the version of the command.";
    match health {
        Ok(health) if health.version == VERSION => {
            let text = format!("the service and this command have the version {VERSION}");
            check("version", CheckResult::Ok, text, None)
        }
        Ok(health) => {
            let text = format!(
                "the service has the version {}, and this command {VERSION}",
                health.version
            );
            check("version", CheckResult::Failed, text, Some(other.to_owned()))
        }
        Err(failure) => {
            let text = format!("nobody knows the version of the service: {}", failure.why);
            check("version", CheckResult::Skipped, text, next_of(failure))
        }
    }
}

fn next_of(failure: &Failure) -> Option<String> {
    failure.next.as_ref().map(ToString::to_string)
}

/// The files that nobody can read. The service looks, because the limits of a
/// session can close the state. Without the service, the command of the user looks.
fn of_the_files(health: &Result<Health, Failure>) -> Result<Vec<Check>, Failure> {
    let look = || match health {
        Ok(_) => files_of_the_service(),
        Err(failure) => Err(failure.clone()),
    };
    let found = match with_a_word(look) {
        Ok(found) => found,
        Err(failure) if client::own_socket().is_some() => {
            let text = format!(
                "only the service can read each file of the state for a session: {}",
                failure.why
            );
            let next = next_of(&failure);
            return Ok(vec![check("files", CheckResult::Skipped, text, next)]);
        }
        Err(_) => {
            let failed = |why| Failure::new(Exit::Failed, "service/runtime", NOT_CHECKED, why);
            let folders = find_folders(NOT_CHECKED)?;
            with_a_word(|| service::check_files(&folders)).map_err(failed)?
        }
    };
    let mut checks: Vec<Check> = found.damaged.iter().map(of_a_file).collect();
    checks.extend(found.unknown.map(|unknown| {
        let text = format!("nobody checked `{}`: {}", unknown.place, unknown.why);
        check("files", CheckResult::Skipped, text, Some(unknown.next))
    }));
    if checks.is_empty() {
        let text = "each file of the state can be read";
        checks.push(check("files", CheckResult::Ok, text.to_owned(), None));
    }
    Ok(checks)
}

fn files_of_the_service() -> Result<StateFiles, Failure> {
    let socket = client::socket_of_the_caller(NOT_CHECKED)?;
    let reply = client::call_once(
        &socket,
        &Request::Files,
        Some(LIMIT_OF_THE_FILES),
        NOT_CHECKED,
    )?;
    let Reply::Files(found) = reply else {
        return Err(client::wrong_answer(NOT_CHECKED));
    };
    Ok(found)
}

/// Do a long look, and say so where it takes more than a second.
fn with_a_word<T>(look: impl FnOnce() -> T) -> T {
    let (done, is_done) = mpsc::channel::<()>();
    thread::scope(|scope| {
        scope.spawn(move || {
            if is_done.recv_timeout(SILENCE) == Err(RecvTimeoutError::Timeout) {
                let minutes = LIMIT_OF_THE_FILES.as_secs().div_ceil(60);
                ui::message(&format!(
                    "The check of the files can take up to {minutes} minutes.\n"
                ));
            }
        });
        let found = look();
        drop(done);
        found
    })
}

fn of_a_file(damaged: &Damaged) -> Check {
    let (text, next) = damaged.owner.as_ref().map_or_else(
        || {
            (
                format!(
                    "`{}` is damaged, and only its own part stops",
                    damaged.place
                ),
                "Put the file back from a backup, or move it away, and restart the service."
                    .to_owned(),
            )
        },
        |owner| {
            (
                format!(
                    "the task file `{}` of `{owner}` holds a problem",
                    damaged.place
                ),
                format!("Run `agents-army task validate --owner {owner}`, which names each one."),
            )
        },
    );
    check("files", CheckResult::Failed, text, Some(next))
}

fn of_the_notifications(health: &Result<Health, Failure>) -> Check {
    let why = match notifications::has_a_service(LIMIT) {
        Ok(true) => {
            let text = "a service of the desktop notification runs".to_owned();
            return check("notifications", CheckResult::Ok, text, None);
        }
        Ok(false) => "no service of the desktop notification runs".to_owned(),
        Err(error) => format!("the session bus of the desktop does not answer: {error}"),
    };
    let own_look = |_: &Failure| {
        let own = find_folders(NOT_CHECKED).map_err(|failure| failure.why)?;
        service::wants_notifications(&own)
    };
    let wants = health
        .as_ref()
        .map_or_else(own_look, |health| health.notifies.clone());
    let text = format!("no notification shows: {why}");
    match wants {
        Ok(true) => {
            let next = "Start one in your desktop session, or set `inbox.notify` to `false`.";
            check(
                "notifications",
                CheckResult::Failed,
                text,
                Some(next.to_owned()),
            )
        }
        Ok(false) => check("notifications", CheckResult::Note, text, None),
        Err(mistake) => {
            let text = format!("{text}, and nobody knows if you want one: {mistake}");
            let next = Some("Run `agents-army doctor config`.".to_owned());
            Check {
                waits_for_the_configuration: true,
                ..check("notifications", CheckResult::Skipped, text, next)
            }
        }
    }
}
