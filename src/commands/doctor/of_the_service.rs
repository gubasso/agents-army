//! `doctor service`.

use std::cell::RefCell;
use std::time::Duration;

use super::{Break, LIMIT, ask, find_folders, look, show};
use crate::adapters::history::LIMIT_OF_A_CHECK;
use crate::commands::client;
use crate::domain::check::{Check, CheckResult, HostLook};
use crate::protocol::{
    Damaged, Desktop, Exit, Failure, Health, Host, LostNumber, Reply, Request, StateFiles, Unit,
    Unknown,
};
use crate::{service, ui};

const NOT_CHECKED: &str = "The service was not checked.";

/// How long the check waits for the look at the files. The look stops first.
const LIMIT_OF_THE_FILES: Duration = LIMIT_OF_A_CHECK.saturating_add(Duration::from_secs(30));

/// How long the check waits for the looks at the host. They stop first.
const LIMIT_OF_THE_HOST: Duration = service::LIMIT_OF_A_LOOK.saturating_mul(3);

/// The version of this command.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Who looked at the host. The command looks only where the service gives no answer,
/// for the cause in the failure.
enum Looker {
    Service,
    User(Failure),
    /// The sandbox of a soldier can hide what is there.
    Soldier(Failure),
}

pub fn run(as_json: bool) -> Result<Exit, Failure> {
    let health = with_a_word(LIMIT, "the answer of the service", health);
    let (host, looker) = with_a_word(LIMIT_OF_THE_HOST, "the look at the host", || host(&health))?;
    let end = Break(RefCell::new(health.as_ref().err().cloned()));
    if let Looker::User(failure) | Looker::Soldier(failure) = &looker {
        end.keep(failure);
    }
    let mut checks = vec![of_the_version(&health)];
    checks.extend(of_the_files(&health, &end)?);
    checks.push(of_the_desktop(&host.desktop, &looker, &wants(&health)));
    let waits = "The command waits for your login shell.\n";
    checks.extend(look(HostLook::LoginShell, waits, &end)?);
    let waits = "The command waits for your terminal.\n";
    checks.extend(look(HostLook::Conversations, waits, &end)?);
    // The service can end after it told about itself.
    let last = end.0.into_inner().map_or(health, Err);
    let mut all = vec![of_the_unit(&host.unit, &looker)];
    all.extend(of_the_sockets(&last));
    all.extend(checks);
    let checks = all;
    show(&checks, as_json)
}

/// This answer needs no look, so a slow one tells that the service is stuck.
fn ask_for_the_health() -> Result<Reply, Failure> {
    ask(&Request::Health, LIMIT, NOT_CHECKED).map_err(|failure| {
        if *failure.code != *client::SLOW {
            return failure;
        }
        let socket = client::socket_of_the_caller(NOT_CHECKED);
        socket.map_or_else(
            |_| failure.clone(),
            |socket| failure.clone().next(client::step_after_a_loss(&socket)),
        )
    })
}

/// What the service tells about itself, or why it tells nothing.
fn health() -> Result<Health, Failure> {
    let Reply::Health(health) = ask_for_the_health()? else {
        return Err(client::wrong_answer(NOT_CHECKED));
    };
    Ok(health)
}

/// What somebody sees on the host.
fn host(health: &Result<Health, Failure>) -> Result<(Host, Looker), Failure> {
    let of_the_service = || match ask(&Request::Host, LIMIT_OF_THE_HOST, NOT_CHECKED)? {
        Reply::Host(host) => Ok(host),
        _ => Err(client::wrong_answer(NOT_CHECKED)),
    };
    let health = health.as_ref().map_err(Clone::clone);
    let failure = match health.and_then(|_| of_the_service()) {
        Ok(host) => return Ok((host, Looker::Service)),
        Err(failure) => failure,
    };
    let failed = |why| Failure::new(Exit::Failed, "service/runtime", NOT_CHECKED, why);
    let host = service::look_at_the_host().map_err(failed)?;
    let looker = if client::own_socket().is_some() {
        Looker::Soldier(failure)
    } else {
        Looker::User(failure)
    };
    Ok((host, looker))
}

/// Whether the user wants notifications, or the mistake that hides it.
fn wants(health: &Result<Health, Failure>) -> Result<bool, String> {
    let own_look = |_: &Failure| {
        let own = find_folders(NOT_CHECKED).map_err(|failure| failure.why)?;
        service::wants_notifications(&own)
    };
    health
        .as_ref()
        .map_or_else(own_look, |health| health.notifies.clone())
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

fn of_the_unit(unit: &Unit, looker: &Looker) -> Check {
    let setup = "Install the unit with `agents-army setup`.";
    // Where no service runs, its own failure names what starts it on this host.
    let setup = match looker {
        Looker::User(failure) if *failure.code == *client::NOT_RUNNING => next_of(failure),
        _ => None,
    }
    .unwrap_or_else(|| setup.to_owned());
    let (text, next) = match unit {
        Unit::Installed(file) => {
            let text = format!("systemd has the unit `{file}`");
            return check("unit", CheckResult::Ok, text, None);
        }
        Unit::Missing(file) => (
            format!("the unit `{file}` is missing, so nothing starts the service"),
            setup,
        ),
        Unit::Closed(file, why) => (format!("nobody can read the unit `{file}`: {why}"), setup),
        Unit::NoFolder => (
            "nobody knows the folder of the unit, because `HOME` is not set".to_owned(),
            "Set `HOME`.".to_owned(),
        ),
    };
    if let Looker::Soldier(failure) = looker {
        return not_seen("unit", &text, failure);
    }
    check("unit", CheckResult::Failed, text, Some(next))
}

/// The check of something that a soldier did not find in its own look. Its sandbox can
/// hide it.
fn not_seen(name: &'static str, found: &str, failure: &Failure) -> Check {
    let text = format!(
        "only the service can tell this for a soldier, and {}. In this soldier, {found}",
        failure.why
    );
    check(name, CheckResult::Skipped, text, next_of(failure))
}

fn of_the_sockets(health: &Result<Health, Failure>) -> Vec<Check> {
    match health {
        Err(failure) => {
            let hangs = *failure.code == *client::HANGS;
            // A sandbox can hide the systemd of the user from a soldier.
            let next = if hangs && client::own_socket().is_some() {
                Some(client::RESTART.to_owned())
            } else {
                next_of(failure)
            };
            vec![check(
                "sockets",
                CheckResult::Failed,
                failure.why.clone(),
                next,
            )]
        }
        Ok(health) if health.closed.is_empty() => {
            let text = "the service answers, and the socket of each soldier is open";
            vec![check("sockets", CheckResult::Ok, text.to_owned(), None)]
        }
        Ok(health) => {
            let closed = health.closed.iter().map(|soldier| {
                let text = format!("the socket of `{soldier}` is not open, so it has no commands");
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
/// soldier can close the state. Without the service, the command of the user looks.
fn of_the_files(health: &Result<Health, Failure>, end: &Break) -> Result<Vec<Check>, Failure> {
    let look = || end.ask(files_of_the_service);
    let found = match with_a_word(LIMIT_OF_THE_FILES, "the check of the files", look) {
        Ok(found) => found,
        Err(failure) if client::own_socket().is_some() => {
            let text = format!(
                "only the service can read each file of the state for a soldier: {}",
                failure.why
            );
            let next = next_of(&failure);
            return Ok(vec![check("files", CheckResult::Skipped, text, next)]);
        }
        Err(_) => {
            let failed = |why| Failure::new(Exit::Failed, "service/runtime", NOT_CHECKED, why);
            let folders = find_folders(NOT_CHECKED)?;
            with_a_word(LIMIT_OF_THE_FILES, "the check of the files", || {
                service::check_files(&folders)
            })
            .map_err(failed)?
        }
    };
    let lost = health.as_ref().map_or(&[][..], |health| &health.lost);
    let mut checks: Vec<Check> = found.damaged.iter().map(of_a_file).collect();
    checks.extend(lost.iter().map(of_a_number));
    let is_new = |one: &Unknown| lost.iter().all(|lost| lost.record != one.place);
    checks.extend(found.unknown.into_iter().filter(is_new).map(|unknown| {
        let others = if found.damaged.is_empty() {
            "each other file of the state can be read"
        } else {
            "the look at the other files is complete"
        };
        let text = format!("{others}, and {}", unknown.text);
        check("files", CheckResult::Note, text, Some(unknown.next))
    }));
    if checks.is_empty() {
        let text = "each file of the state can be read";
        checks.push(check("files", CheckResult::Ok, text.to_owned(), None));
    }
    Ok(checks)
}

fn files_of_the_service() -> Result<StateFiles, Failure> {
    let Reply::Files(found) = ask(&Request::Files, LIMIT_OF_THE_FILES, NOT_CHECKED)? else {
        return Err(client::wrong_answer(NOT_CHECKED));
    };
    Ok(found)
}

/// Do a look that can take long, and say so where it takes more than a second.
fn with_a_word<T>(limit: Duration, what: &str, look: impl FnOnce() -> T) -> T {
    let tell = || {
        let seconds = limit.as_secs();
        ui::message(&format!(
            "The command waits up to {seconds} seconds for {what}.\n"
        ));
    };
    client::after_the_silence(tell, look)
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

/// The last number of a letter that the program does not know now.
fn of_a_number(lost: &LostNumber) -> Check {
    let LostNumber {
        letter,
        record,
        highest,
        closed,
    } = lost;
    let found = highest.map_or_else(
        || "No look for the highest number ended yet.".to_owned(),
        |highest| format!("The highest number that the program found is {highest}."),
    );
    let start =
        format!("`{record}` does not tell the last number of the ids with the letter `{letter}`");
    let (text, next) = match closed {
        None => (
            format!("{start}, and the program looks for it now"),
            format!(
                "Wait, and run the command again. The program writes `{record}` itself. \
                 {found}"
            ),
        ),
        Some((place, why)) if place == record => (
            format!("{start}, and nobody can write it: {why}"),
            format!("Make sure that this user can write `{record}`. {found}"),
        ),
        Some((place, why)) => (
            format!(
                "{start}, so nothing gets a new one. The program cannot read `{place}`: {why}. A \
                 number there can be higher"
            ),
            format!(
                "Repair `{place}`, or write the last number as one line into `{record}`. \
                 {found}"
            ),
        ),
    };
    check("files", CheckResult::Failed, text, Some(next))
}

/// What a look at the desktop means. The service looks, because it sends the
/// notifications.
fn of_the_desktop(desktop: &Desktop, looker: &Looker, wants: &Result<bool, String>) -> Check {
    let silent = "no service of the desktop shows a notification";
    let (result, text, next) = match (desktop, looker) {
        (Desktop::ShowsNotifications, _) => {
            let text = "a service of the desktop shows notifications";
            (CheckResult::Ok, text.to_owned(), None)
        }
        (Desktop::Silent(_), Looker::Soldier(failure)) => {
            return not_seen("notifications", silent, failure);
        }
        (Desktop::Silent(_), _) if *wants == Ok(false) => {
            (CheckResult::Note, silent.to_owned(), None)
        }
        (Desktop::Silent(Ok(true) | Err(_)), _) if let Err(mistake) = wants => {
            let text = format!("{silent}, and nobody knows if you want one: {mistake}");
            let next = "Run `agents-army doctor config`.";
            (CheckResult::Note, text, Some(next.to_owned()))
        }
        (Desktop::Silent(Ok(true)), _) => {
            let next = "Start one in your desktop session, or set `inbox.notify` to `false`.";
            (
                CheckResult::Failed,
                silent.to_owned(),
                Some(next.to_owned()),
            )
        }
        (Desktop::Silent(Ok(false)), _) => {
            let text = format!("{silent}, and the systemd of the user knows no desktop");
            (CheckResult::Note, text, None)
        }
        (Desktop::Silent(Err(why)), _) => {
            let text =
                format!("{silent}, and the program cannot tell whether a desktop runs: {why}");
            (CheckResult::Note, text, None)
        }
        (Desktop::NoBus(why), Looker::Service) => {
            let text = format!(
                "nobody saw whether a notification shows, because the service cannot reach the \
                 session bus: {why}"
            );
            (CheckResult::Note, text, None)
        }
        (Desktop::NoBus(why), Looker::User(failure) | Looker::Soldier(failure)) => {
            let text = format!(
                "nobody saw whether a notification shows, because {}, and this command cannot \
                 reach the session bus: {why}",
                failure.why
            );
            (CheckResult::Skipped, text, next_of(failure))
        }
    };
    check("notifications", result, text, next)
}
