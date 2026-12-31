//! The environment of a new login shell of the user.

use std::collections::BTreeMap;
use std::env;
use std::io;
use std::time::Duration;

use tokio::process::Command;

use super::process;
use crate::domain::text::in_a_shell;

/// The variables of a soldier, in the order of the alphabet.
pub type Variables = BTreeMap<String, String>;

/// How long the files of the login shell can take.
const LIMIT: Duration = Duration::from_secs(20);

/// The line before the variables. The files of the shell can print something
/// before it.
const MARK: &str = "agents-army: the environment follows";

/// The `PATH` before the shell reads its files.
const PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// The variables that a login gives to its shell.
const OF_A_LOGIN: [&str; 6] = [
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "XDG_RUNTIME_DIR",
];

/// The variables of the shell itself, which mean nothing to another program.
const OF_THE_SHELL: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

/// Each one stops a wrapper that starts inside a session of its own.
const OF_A_WRAPPER: [&str; 2] = ["CLAUDE_SESSION_REENTRY", "CODEX_SESSION_REENTRY"];

/// Take out what stops the command of a profile, wherever it came from.
pub fn remove_the_marks_of_a_wrapper(variables: &mut Variables) {
    for name in OF_A_WRAPPER {
        variables.remove(name);
    }
}

/// Start the login shell of the user, and take the variables that it gives to a
/// program. A variable that is no UTF-8 is left out.
pub async fn of_a_login() -> io::Result<Variables> {
    of_a_login_within(LIMIT).await
}

/// The same with a limit of its own.
pub async fn of_a_login_within(limit: Duration) -> io::Result<Variables> {
    let shell = env::var("SHELL")
        .ok()
        .filter(|shell| shell.starts_with('/'));
    let shell = shell.unwrap_or_else(|| "/bin/sh".to_owned());
    let mut command = Command::new(&shell);
    command.env_clear().env("PATH", PATH);
    for (name, value) in env::vars() {
        if OF_A_LOGIN.contains(&name.as_str()) || name.starts_with("LC_") {
            command.env(name, value);
        }
    }
    let home = env::var_os("HOME").filter(|home| !home.is_empty());
    command.current_dir(home.unwrap_or_else(|| "/".into()));
    // The files of the shell can leave a `PATH` that finds no program at all.
    let own = env::var("PATH").unwrap_or_default();
    let cat = process::find_program("cat", &format!("{PATH}:{own}"));
    let cat = cat.map_or_else(|| "cat".to_owned(), |file| file.display().to_string());
    // Each shell knows these two commands, and no value goes into the text.
    let cat = in_a_shell(&[cat]);
    let text = format!("echo '{MARK}'; exec {cat} /proc/self/environ");
    command.args(["-l", "-c", &text]);
    let done = process::run(command, b"", limit, process::Ends::TheGroup).await;
    let done = done.map_err(|error| {
        let why = format!("the login shell `{shell}` did not work: {error}");
        io::Error::new(error.kind(), why)
    })?;
    variables(&done.stdout).ok_or_else(|| {
        let cause = String::from_utf8_lossy(&done.stderr);
        let cause = cause.trim();
        io::Error::other(format!(
            "the login shell `{shell}` gave no environment: {cause}"
        ))
    })
}

/// Read what the shell printed, or `None` where the mark or the end is missing.
fn variables(output: &[u8]) -> Option<Variables> {
    let mark = format!("{MARK}\n");
    let start = output
        .windows(mark.len())
        .position(|part| part == mark.as_bytes())?;
    let all = output[start + mark.len()..].strip_suffix(b"\0")?;
    let own = all.split(|byte| *byte == 0).filter_map(|variable| {
        let (name, value) = std::str::from_utf8(variable).ok()?.split_once('=')?;
        (!OF_THE_SHELL.contains(&name)).then(|| (name.to_owned(), value.to_owned()))
    });
    Some(own.collect())
}

/// Add these variables of this process. The service has the ones of the desktop session,
/// and a command has the ones of its terminal.
pub fn add_own(variables: &mut Variables, names: &[String]) {
    for name in names {
        // A name with one of these signs is no variable, and the read of it fails.
        if name.is_empty() || name.contains(['=', '\0']) {
            continue;
        }
        if let Ok(value) = env::var(name) {
            variables.insert(name.clone(), value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_before_the_mark_does_not_count() {
        let text = format!("Welcome\nA=1\n{MARK}\nPATH=/bin\0SHLVL=1\0TEXT=a\nb=c\0EMPTY=\0");
        let found = variables(text.as_bytes()).unwrap();
        let expected = [("EMPTY", ""), ("PATH", "/bin"), ("TEXT", "a\nb=c")];
        let expected = expected.map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(found, expected.into());
        assert_eq!(variables(b"PATH=/bin\0"), None);
        assert_eq!(variables(format!("{MARK}\n").as_bytes()), None);
    }
}
