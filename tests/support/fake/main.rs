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
use std::io;
use std::path::PathBuf;

mod agent;
mod isolate;
mod link;
#[path = "../protocol.rs"]
#[allow(dead_code, reason = "the test uses the other half")]
mod protocol;
mod roles;

fn main() {
    let code = play().unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    });
    std::process::exit(code);
}

fn play() -> io::Result<i32> {
    let argv: Vec<OsString> = std::env::args_os().collect();
    let mut program = std::env::current_exe()?;
    let mut place = program.clone().into_os_string();
    place.push(".plays");
    if let Ok(place) = std::fs::read_link(place) {
        program = place;
    }
    let name = program
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    if name == "fake-program" {
        return in_a_namespace(&argv);
    }
    let root: PathBuf = program.ancestors().nth(2).unwrap_or(&program).to_owned();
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
    let words = if action == "after-boot" || action == "on-terminal" {
        2
    } else {
        1
    };
    if rest.len() < words {
        return Err(usage());
    }
    match action.to_str() {
        Some("isolate") => isolate::isolate(rest),
        Some("first-process") => isolate::first_process(rest),
        Some("after-boot") => isolate::after_boot(rest),
        Some("on-terminal") => isolate::on_terminal(rest),
        _ => Err(usage()),
    }
}
