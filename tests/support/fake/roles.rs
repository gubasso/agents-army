//! The fakes that are smaller than an agent.

use std::fs;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use rustix::fs::{Mode, OFlags};
use rustix::process::WaitOptions;
use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
use serde_json::{Value, json};

use crate::link::{self, Receiver, Sender};
use crate::protocol::{Order, Role, ToFake, ToWorld};
use crate::{agent, isolate, unit};

pub fn play(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    let role = fs::read_to_string(root.join("roles").join(name))?;
    let role: Role = serde_json::from_str(&role)?;
    match role {
        Role::Agent => agent::play(root, name, argv),
        Role::Cage => {
            // The test sees the start, and the sandbox then becomes its command.
            if argv.get(1).is_some_and(|word| word == "--version") {
                println!("{name} 1.0.0");
                return Ok(0);
            }
            drop(link::connect(root, role, name, argv)?);
            isolate::cage(argv)
        }
        Role::Command => command(root, name, argv),
        Role::Editor => editor(root, name, argv),
        Role::Terminal if argv.get(1).is_some_and(|word| word == "session") => {
            session(root, name, argv)
        }
        Role::Desktop | Role::Systemctl | Role::Terminal => call(root, role, name, argv),
        Role::SystemdRun => unit::systemd_run(root, name, argv),
        // The program of a terminal plays it.
        Role::Session => session(root, name, argv),
        Role::Interpreter => {
            let no_script = || io::Error::other(format!("{name}: no script"));
            let script = fs::read_to_string(argv.get(1).ok_or_else(no_script)?)?;
            play(root, script.lines().last().unwrap_or_default(), &argv[1..])
        }
        Role::Sudo => sudo(root, name, argv),
    }
}

/// Ask the test, print its answer, and end.
pub fn call(root: &Path, role: Role, name: &str, argv: &[String]) -> io::Result<i32> {
    let (sender, mut receiver, _) = link::connect(root, role, name, argv)?;
    let mut stdin = String::new();
    if !io::stdin().is_terminal() {
        io::stdin().read_to_string(&mut stdin)?;
    }
    let opens = role == Role::Terminal && argv.get(1).is_some_and(|word| word == "open");
    if opens && root.join("sessions-are-programs").exists() {
        let input: Value = serde_json::from_str(&stdin)?;
        if input["session"].is_null() {
            start_a_session(name)?;
        }
    }
    sender.send(&ToWorld::Call { stdin })?;
    match receiver.next()? {
        Some(ToFake::Answer(answer)) => {
            print!("{}", answer.stdout);
            eprint!("{}", answer.stderr);
            Ok(answer.code)
        }
        other => Err(io::Error::other(format!("no answer, but {other:?}"))),
    }
}

/// Start the program of a new session, in the background.
fn start_a_session(name: &str) -> io::Result<()> {
    Command::new(std::env::current_exe()?)
        .arg0(name)
        .args(["session", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    Ok(())
}

/// The program of one session. Each program in its tabs is a child of it, and it
/// ends with the last one.
fn session(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    let (sender, mut receiver, _) = link::connect(root, Role::Session, name, argv)?;
    let mut waits = false;
    follow(&sender, &mut receiver, |order| match order {
        Order::Start {
            argv,
            dir,
            env,
            terminal,
        } => {
            let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
            let terminal = rustix::fs::open(&terminal, flags, Mode::empty())?;
            let child = Command::new(&argv[0])
                .args(&argv[1..])
                .current_dir(dir)
                .env_clear()
                .envs(env)
                .stdin(terminal)
                .spawn()?;
            if !waits {
                waits = true;
                thread::spawn(|| {
                    while rustix::process::wait(WaitOptions::empty()).is_ok() {}
                    #[expect(
                        clippy::exit,
                        reason = "the session ends with its last program, while the main thread still waits for orders"
                    )]
                    std::process::exit(0);
                });
            }
            Ok(json!(child.id()))
        }
        other => Err(io::Error::other(format!("a session cannot do {other:?}"))),
    })
}

/// A command that does what the test says, and waits for it.
fn command(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    let (sender, mut receiver, plan) = link::connect(root, Role::Command, name, argv)?;
    if let Some(answer) = plan.end_at_once {
        print!("{}", answer.stdout);
        eprint!("{}", answer.stderr);
        return Ok(answer.code);
    }
    follow(&sender, &mut receiver, |order| match order {
        Order::Print { stdout, stderr } => {
            print!("{stdout}");
            eprint!("{stderr}");
            io::stdout().flush()?;
            Ok(Value::Null)
        }
        Order::ReadStdin => {
            let mut bytes = Vec::new();
            io::stdin().read_to_end(&mut bytes)?;
            Ok(json!(String::from_utf8_lossy(&bytes)))
        }
        Order::AskOnTheTerminal { prompt, hidden } => Ok(json!(ask(&prompt, hidden)?)),
        other => Err(io::Error::other(format!("a command cannot do {other:?}"))),
    })
}

/// An editor that shows the first lines of its file. The test writes the file.
fn editor(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    let (sender, mut receiver, _) = link::connect(root, Role::Editor, name, argv)?;
    let file = argv.last().filter(|_| argv.len() > 1);
    let text = file
        .and_then(|file| fs::read_to_string(file).ok())
        .unwrap_or_default();
    let title = file.map_or("no file", String::as_str);
    draw(&format!("{name}: {title}\n{text}"))?;
    let result = follow(&sender, &mut receiver, |order| match order {
        Order::Draw { text } => draw(&text).map(|()| Value::Null),
        other => Err(io::Error::other(format!("an editor cannot do {other:?}"))),
    });
    print!("\x1b[2J\x1b[H");
    result
}

/// Take the orders of the test until it says how the program ends.
fn follow(
    sender: &Sender,
    receiver: &mut Receiver,
    mut act: impl FnMut(Order) -> io::Result<Value>,
) -> io::Result<i32> {
    while let Some(message) = receiver.next()? {
        let ToFake::Do { id, order } = message else {
            return Err(io::Error::other("the test sent no order"));
        };
        if let Order::End { code } = order {
            sender.done(id, Value::Null)?;
            return Ok(code);
        }
        sender.done(id, act(order)?)?;
    }
    Err(io::Error::other("the test let this program go"))
}

pub fn draw(text: &str) -> io::Result<()> {
    let mut out = io::stdout();
    write!(out, "\x1b[2J\x1b[H{}", text.replace('\n', "\r\n"))?;
    out.flush()
}

/// Read one line from the terminal itself, as `sudo` and `ssh` do.
fn ask(prompt: &str, hidden: bool) -> io::Result<String> {
    let mut terminal = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")?;
    let before = tcgetattr(&terminal)?;
    if hidden {
        let mut quiet = before.clone();
        quiet.local_modes &= !LocalModes::ECHO;
        tcsetattr(&terminal, OptionalActions::Flush, &quiet)?;
    }
    write!(terminal, "{prompt}")?;
    let mut line = String::new();
    BufReader::new(&terminal).read_line(&mut line)?;
    tcsetattr(&terminal, OptionalActions::Now, &before)?;
    if hidden {
        writeln!(terminal)?;
    }
    Ok(line.trim_end_matches('\n').to_owned())
}

/// `sudo` asks for a password on the terminal, and then becomes its command.
/// It accepts each password and gives no rights.
fn sudo(root: &Path, name: &str, argv: &[String]) -> io::Result<i32> {
    drop(link::connect(root, Role::Sudo, name, argv)?);
    let Some(program) = argv.get(1) else {
        return Err(io::Error::other("sudo: no command"));
    };
    ask("[sudo] password for me: ", true)?;
    Err(Command::new(program).args(&argv[2..]).exec())
}

/// Run a program and wait for it.
pub fn run(argv: &[String], stdin: &str) -> Value {
    finish(argv, &mut Command::new(&argv[0]), stdin)
}

/// Run a command that stays when the terminal of its agent closes.
pub fn run_in_the_background(argv: &[String]) -> Value {
    finish(argv, Command::new(&argv[0]).process_group(0), "")
}

fn finish(argv: &[String], command: &mut Command, stdin: &str) -> Value {
    let started = command
        .args(&argv[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let output = started.and_then(|mut child| {
        if let Some(mut pipe) = child.stdin.take() {
            // A program that reads no input closes the pipe early.
            let _ = pipe.write_all(stdin.as_bytes());
        }
        child.wait_with_output()
    });
    match output {
        Ok(output) => json!({
            "code": output.status.code().unwrap_or(-1),
            "stdout": String::from_utf8_lossy(&output.stdout),
            "stderr": String::from_utf8_lossy(&output.stderr),
        }),
        Err(error) => json!({
            "code": 127,
            "stdout": "",
            "stderr": format!("{}: {error}", argv[0]),
        }),
    }
}
