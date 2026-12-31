//! One program that plays every fake of the tests.
//!
//! A test puts it into its own `bin/` folder under the name of the fake, such
//! as `claude` or `lark`. The file `roles/<name>` beside this folder says what
//! the program plays. In another folder, a link `<file>.plays` beside the
//! program leads to the name in `bin/`. With its own name, it starts a program
//! in a namespace.

// A fake reports to its caller through the standard streams, as the program
// that it plays does.
#![allow(clippy::print_stderr, clippy::print_stdout)]

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

mod agent;
mod isolate;
mod link;
#[path = "../protocol.rs"]
#[allow(dead_code, reason = "the test uses the other half")]
mod protocol;
mod roles;
mod unit;

fn main() {
    let code = play().unwrap_or_else(|error| {
        eprintln!("{error}");
        keep_the_cause(&error);
        1
    });
    std::process::exit(code);
}

/// Write why this program failed beside `bin/`. The test shows it when it fails,
/// because nobody sees the terminal or the log that got the error.
fn keep_the_cause(error: &io::Error) {
    let words: Vec<String> = std::env::args().collect();
    let Ok(program) = played_program() else {
        return;
    };
    if program.ends_with("fake-program") {
        return;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root_of(&program).join("causes"));
    // In a sandbox, or after the end of the test, the file can be out of reach.
    if let Ok(mut file) = file {
        let _ = writeln!(file, "`{}`: {error}", words.join(" "));
    }
}

fn root_of(program: &Path) -> PathBuf {
    program.ancestors().nth(2).unwrap_or(program).to_owned()
}

/// The place in `bin/` of the program that this one plays.
fn played_program() -> io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    let mut place = program.clone().into_os_string();
    place.push(".plays");
    Ok(std::fs::read_link(place).unwrap_or(program))
}

fn play() -> io::Result<i32> {
    let argv: Vec<OsString> = std::env::args_os().collect();
    let program = played_program()?;
    let name = program
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    // A fake that isolates a command starts its own file for the first process.
    let is_first = argv.get(1).is_some_and(|word| word == "first-process");
    if name == "fake-program" || is_first {
        // Its error goes to the output of the test, so it needs the words.
        return in_a_namespace(&argv).map_err(|error| {
            let words: Vec<_> = argv.iter().map(|word| word.to_string_lossy()).collect();
            io::Error::other(format!("`{}`: {error}", words.join(" ")))
        });
    }
    let root = root_of(&program);
    let words: Vec<String> = argv
        .iter()
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    roles::play(&root, &name, &words)
}

fn in_a_namespace(argv: &[OsString]) -> io::Result<i32> {
    let usage = || io::Error::other("fake-program: give an action and a program");
    let action = argv.get(1).ok_or_else(usage)?;
    let rest = &argv[2..];
    let words = match action.to_str() {
        Some("after-boot" | "unit" | "with-nix") => 3,
        _ => 1,
    };
    if rest.len() < words {
        return Err(usage());
    }
    match action.to_str() {
        Some("isolate") => isolate::isolate(rest),
        Some("first-process") => isolate::first_process(rest),
        Some("after-boot") => isolate::after_boot(rest),
        Some("with-nix") => isolate::with_nix(rest),
        Some("unit") => unit::unit(rest),
        Some("on-terminal") => isolate::on_terminal(rest),
        Some("beside-terminal") => isolate::beside_terminal(rest),
        Some("own-session") => isolate::own_session(rest),
        _ => Err(usage()),
    }
}
