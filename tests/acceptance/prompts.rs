//! The rules of `docs/specs/SPEC-prompts.md`.

use std::cell::Cell;
use std::fmt::Write as _;
use std::fs;
use std::ops::Deref;
use std::os::unix::fs::MetadataExt;
use std::time::{Duration, Instant};

use rustix::process::{Resource, getrlimit, getuid, setrlimit};
use serde_json::Value;

use crate::dashboard::{end, focus_the_output, last_line_names, open_behind_a_summary};
use crate::support::{
    Agent, CommandRun, Pty, Size, World, family, never_within, processes, wait_for, wait_up_to,
};

const TOKEN: &str = "heron-7391-nest";
/// A plain terminal that shows the list and each prompt of a script at once.
const TALL: Size = (200, 140);
/// The checks of a script in Python run before its start.
const LONG: Duration = Duration::from_secs(60);

/// A project `shop` with a worker. The command `tell` ends at once, and `wait`
/// and `work` wait for the test. `wait` is the first command of each script.
#[track_caller]
fn worker_in_shop(world: &World) -> Agent {
    world.install_command_that_ends("tell", 0);
    world.install_command("wait");
    world.install_command("work");
    let shop = world.project("shop");
    world.open("worker-shop", "worker", &shop.dir)
}

/// Send a script in YAML with these steps after the first one, which waits for
/// the test.
#[track_caller]
fn send(worker: &Agent, slug: &str, steps: &[&str]) {
    let mut text = format!("version: 1\nreason: \"The test.\"\nsteps:\n  - run: [wait, {slug}]\n");
    for step in steps {
        writeln!(text, "  - {step}").unwrap();
    }
    let _ = worker
        .run_with_stdin(&["script", "new", slug, "-"], &text)
        .ok();
}

/// A world with the tools of a script in Python, and a worker in `shop`.
#[track_caller]
fn python_world() -> (World, Agent) {
    let world = World::without_service();
    let _ = world.install_python_scripts();
    world.start_service();
    let worker = worker_in_shop(&world);
    (world, worker)
}

/// Send a script in Python with this body of its one function, after a command
/// that waits for the test.
#[track_caller]
fn send_python(worker: &Agent, slug: &str, names: &str, body: &[&str]) {
    let text = format!(
        "# /// script\n# requires-python = \">=3.14\"\n# dependencies = []\n# ///\n\
         from agents_army import {names}\n\n\n\
         @script(reason=\"The test.\")\ndef main() -> None:\n    run([\"wait\", \"{slug}\"])\n    {}\n",
        body.join("\n    ")
    );
    let file = format!("{}.py", slug.replace('-', "_"));
    fs::write(worker.dir().join(&file), text).unwrap();
    let _ = worker.run(&["script", "new", slug, &file]).ok();
}

/// Wait for the first command of a script, and end it.
#[track_caller]
fn go_on(world: &World, slug: &str) {
    first_command(world, slug).end(0);
}

#[track_caller]
fn first_command(world: &World, slug: &str) -> CommandRun {
    wait_up_to(LONG, &format!("first command of `{slug}`"), || {
        let mut starts = world.command_starts("wait").into_iter();
        starts.find(|start| start.argv()[1..] == [slug])
    })
}

/// A script in a plain terminal. The list before the start can hold the texts of
/// the prompts too, so a prompt counts only below the list.
struct Talk {
    terminal: Pty,
    /// The end of what the test already saw.
    seen: Cell<usize>,
    /// How many lines stand above the output of the script.
    above: usize,
}

/// The user starts one script in a plain terminal, and its first command ends.
#[track_caller]
fn run(world: &World, slug: &str) -> Talk {
    let words = ["agents-army", "run", slug, "--yes"];
    let dir = world.path("~");
    let terminal = world.in_terminal_with(&words, &dir, TALL, &[("NO_COLOR", "1")]);
    let command = first_command(world, slug);
    let lines = terminal.lines();
    let above = lines.iter().rposition(|line| !line.is_empty());
    let talk = Talk {
        seen: Cell::new(terminal.raw().len()),
        above: above.map_or(0, |last| last + 1),
        terminal,
    };
    command.end(0);
    talk
}

impl Deref for Talk {
    type Target = Pty;

    fn deref(&self) -> &Pty {
        &self.terminal
    }
}

impl Talk {
    /// Wait for the next prompt, which has this text.
    #[track_caller]
    fn asks(&self, text: &str) -> &Pty {
        wait_for(&format!("prompt `{text}`"), || {
            let raw = self.terminal.raw();
            let place = raw[self.seen.get()..].find(text)?;
            self.seen.set(self.seen.get() + place + text.len());
            Some(())
        });
        &self.terminal
    }

    /// Type an answer that the prompt does not accept, and wait until it asks
    /// again. The result is the output after the Enter.
    #[track_caller]
    fn takes_no(&self, answer: &str, question: &str) -> String {
        let before = self.terminal.raw().len();
        self.terminal.keys(answer);
        // An echo that comes later is no answer to the Enter.
        wait_for("echo of the answer", || {
            self.terminal.raw()[before..].contains(answer).then_some(())
        });
        let before = self.terminal.raw().len();
        self.seen.set(before);
        self.terminal.keys("\r");
        self.asks(question);
        self.terminal.raw().split_off(before)
    }

    /// The lines of the script, without the list above them.
    fn lines(&self) -> Vec<String> {
        let mut lines = self.terminal.lines();
        lines.split_off(self.above.min(lines.len()))
    }
}

#[track_caller]
fn record(world: &World, slug: &str) -> Value {
    world.user(&["script", "show", slug, "--json"]).ok().json()
}

#[track_caller]
fn state(world: &World, slug: &str) -> String {
    record(world, slug)["state"].as_str().unwrap().to_owned()
}

/// The words of each run of `tell`, without its name.
fn told(world: &World) -> Vec<String> {
    let starts = world.command_starts("tell");
    starts
        .iter()
        .map(|start| start.argv()[1..].join(" "))
        .collect()
}

/// Type a secret, and look at the screen before the Enter. A dashboard can draw
/// it letter by letter, so only the screen holds the whole word.
#[track_caller]
fn type_hidden(terminal: &Pty, secret: &str) {
    terminal.keys(secret);
    never_within(Duration::from_millis(500), "secret on the screen", || {
        terminal.screen().contains(secret).then_some(())
    });
    terminal.keys("\r");
}

/// The item of a script in the list of the waiting items.
fn item(world: &World, slug: &str) -> Option<Value> {
    let mut items = world.pending().into_iter();
    let title = format!("{slug}: The test.");
    items.find(|item| item["title"] == title)
}

/// The lines about a script in the text of `pending`.
#[track_caller]
fn pending_line(world: &World, slug: &str) -> String {
    let output = world.user(&["pending"]).ok();
    let lines = output.stdout.lines().filter(|line| line.contains(slug));
    lines.collect::<Vec<_>>().join("\n")
}

/// The mark of a script in `pending --json`, or `None` for a script that waits
/// for no input.
#[track_caller]
fn mark(world: &World, slug: &str) -> Option<String> {
    let item = item(world, slug)?;
    let mark = &item["mark"];
    assert!(mark.is_string() || mark.is_null(), "{item}");
    mark.as_str().map(str::to_owned)
}

const CERTAIN: Option<&str> = Some("needs input");
const GUESS: Option<&str> = Some("needs input?");

/// Whether a line has the certain mark, and not the guess.
fn line_is_certain(line: &str) -> bool {
    line.contains("needs input") && !line.contains("needs input?")
}

#[track_caller]
fn wait_for_mark(world: &World, slug: &str, wanted: Option<&str>) {
    wait_for(&format!("mark {wanted:?} of `{slug}`"), || {
        (mark(world, slug).as_deref() == wanted).then_some(())
    });
}

/// Open the dashboard with a script.
#[track_caller]
fn dashboard(world: &World, slug: &str) -> Pty {
    let item = wait_for(&format!("item of `{slug}`"), || item(world, slug));
    let id = item["id"].as_str().unwrap();
    open_behind_a_summary(world, id, slug)
}

/// The user starts a script in the dashboard, goes to its output, and its first
/// command ends. The script leaves the open box at its start, so the user opens
/// it again.
#[track_caller]
fn run_in_the_dashboard(world: &World, slug: &str) -> Pty {
    let inbox = dashboard(world, slug);
    inbox.keys("r");
    let command = first_command(world, slug);
    end(&inbox);
    let inbox = dashboard(world, slug);
    focus_the_output(&inbox);
    command.end(0);
    inbox
}

// VERIFIES prompts:secret-stays-hidden
#[test]
#[ignore = "A secret stays hidden: needs `agents-army script` and `agents-army run`"]
fn secret_stays_hidden() {
    this_host_keeps_core_dumps();
    let (world, worker) = python_world();
    world.install_command("gh");
    // The command that gets the secret works one time, and fails one time.
    for (slug, python, code) in [
        ("log-in", false, 0),
        ("python", true, 0),
        ("log-in-fails", false, 1),
        ("python-fails", true, 1),
    ] {
        if python {
            send_python(
                &worker,
                slug,
                "run, script, secret",
                &[
                    "token = secret(\"A new forge token.\")",
                    "run([\"gh\", \"auth\", \"login\", \"--with-token\"], input=token)",
                    "run([\"tell\", \"done\"])",
                ],
            );
        } else {
            send(
                &worker,
                slug,
                &[
                    "secret: { save: token, text: \"A new forge token.\" }",
                    "{ run: [gh, auth, login, --with-token], input: token }",
                    "run: [tell, done]",
                ],
            );
        }
        no_place_holds_the_token(&world, &worker, slug, python, code);
    }
    assert_eq!(told(&world), ["done", "done"]);

    // A command that prints the secret itself still shows it.
    send(
        &worker,
        "print",
        &[
            "secret: { save: token, text: \"Another token.\" }",
            "{ run: [gh], input: token }",
        ],
    );
    let terminal = run(&world, "print");
    terminal.asks("Another token.").keys("crow-55\r");
    let gh = wait_for("run of `gh`", || {
        let mut starts = world.command_starts("gh").into_iter();
        starts.find(|start| start.argv().len() == 1)
    });
    gh.print(&format!("got {}\n", gh.read_stdin()));
    terminal.shows("got crow-55");
    gh.end(0);
    assert_eq!(terminal.wait_for_the_end(), 0);
}

/// From now on, each process that the test starts can leave a core dump, as far
/// as it does not change that itself. No process crashes here.
#[track_caller]
fn this_host_keeps_core_dumps() {
    let mut limit = getrlimit(Resource::Core);
    assert_ne!(limit.maximum, Some(0), "this host allows no core dump");
    limit.current = limit.maximum;
    setrlimit(Resource::Core, limit).unwrap();
}

/// Whether a crash of this process can leave a core dump. The kernel writes none
/// with a limit of 0, and none of a process that is not dumpable, whose files in
/// `/proc` then belong to another user.
#[track_caller]
fn can_leave_a_core_dump(pid: i32) -> bool {
    let file = format!("/proc/{pid}/limits");
    let limits = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file}: {error}"));
    let mut lines = limits.lines();
    let limit = lines.find_map(|line| line.strip_prefix("Max core file size"));
    let soft = limit.unwrap().split_whitespace().next().unwrap();
    let is_dumpable = fs::metadata(&file).unwrap().uid() == getuid().as_raw();
    soft != "0" && is_dumpable
}

/// Neither the program nor a script in Python leaves the secret in a core dump.
/// The host decides about the command that gets it.
#[track_caller]
fn no_core_dump_holds_the_token(world: &World, terminal: &Pty, slug: &str, python: bool, gh: i32) {
    let service = world.service.pid().unwrap();
    let viewers = family(terminal.pid).into_iter();
    let mut holders: Vec<_> = viewers
        .filter(|one| {
            one.argv
                .ends_with(&["run", slug, "--yes"].map(str::to_owned))
        })
        .filter(|one| {
            one.argv
                .iter()
                .rev()
                .nth(3)
                .is_some_and(|word| word.ends_with("agents-army"))
        })
        .map(|one| (one.pid, "agents-army run"))
        .collect();
    assert!(!holders.is_empty(), "no `agents-army run {slug}`");
    holders.push((service, "the service"));
    if python {
        let is_python = |word: &String| {
            let name = word.rsplit('/').next().unwrap();
            name.starts_with("python")
        };
        let before = holders.len();
        let scripts = family(service).into_iter();
        let scripts = scripts.filter(|one| one.pid != service && one.pid != gh);
        let scripts = scripts.filter(|one| one.argv.first().is_some_and(is_python));
        holders.extend(scripts.map(|one| (one.pid, "the script")));
        assert!(holders.len() > before, "no process of the script `{slug}`");
    }
    for (pid, what) in holders {
        assert!(!can_leave_a_core_dump(pid), "{what} of `{slug}`");
    }
    assert!(can_leave_a_core_dump(gh), "`gh` of `{slug}`");
}

/// Run a script that gives a token to `gh`, which ends with this code, and search
/// every place.
#[track_caller]
fn no_place_holds_the_token(world: &World, worker: &Agent, slug: &str, python: bool, code: i32) {
    let terminal = run(world, slug);
    terminal.asks("A new forge token.");
    // The field hides the keys from now on.
    wait_for_mark(world, slug, CERTAIN);
    type_hidden(&terminal, TOKEN);
    let gh = wait_for("run of `gh`", || {
        let mut starts = world.command_starts("gh").into_iter();
        starts.find(CommandRun::runs)
    });
    assert_eq!(gh.argv()[1..], ["auth", "login", "--with-token"]);
    // Without this, an environment that is not there yet would hide a token.
    wait_for("words and environment of `gh`", || {
        let environment = fs::read(format!("/proc/{}/environ", gh.pid())).ok()?;
        let gh = processes().into_iter().find(|one| one.pid == gh.pid())?;
        (holds(&environment, "HOME=") && gh.argv.ends_with(&["--with-token".to_owned()]))
            .then_some(())
    });
    for process in processes() {
        assert!(!process.argv.join(" ").contains(TOKEN), "{process:?}");
    }
    // Only the world of the test started these, with an environment of its own.
    // Each other process, such as the test itself, holds the one of a person.
    let service = world.service.pid().unwrap();
    let mut started = family(service);
    started.extend(family(terminal.pid));
    for tab in world.terminal.tabs() {
        started.extend(tab.panes.iter().flat_map(|pane| family(pane.pid)));
    }
    for needed in [service, terminal.pid, gh.pid()] {
        assert!(started.iter().any(|one| one.pid == needed), "{started:?}");
    }
    for process in started {
        let environment = fs::read(format!("/proc/{}/environ", process.pid));
        let environment = environment.unwrap_or_default();
        assert!(
            !holds(&environment, TOKEN),
            "a token in the environment of {} `{}`",
            process.pid,
            process.argv.join(" ")
        );
    }
    assert_eq!(gh.read_stdin(), TOKEN);
    no_core_dump_holds_the_token(world, &terminal, slug, python, gh.pid());
    gh.end(code);
    assert_eq!(terminal.wait_for_the_end() == 0, code == 0);

    assert!(!terminal.raw().contains(TOKEN));
    let script = record(world, slug);
    let mut steps = script["steps"].as_array().unwrap().iter();
    let step = steps.find(|step| step["text"] == "A new forge token.");
    assert_eq!(step.unwrap()["answer"], "received, hidden", "{script}");
    let _ = world
        .user(&["script", "show", slug])
        .ok()
        .says("received, hidden")
        .never_says(TOKEN);
    assert!(!script.to_string().contains(TOKEN), "{script}");
    for step in ["1", "2", "3", "4"] {
        let words = ["script", "show", slug, "--output", step];
        let _ = world.user(&words).never_says(TOKEN);
    }
    let message = worker.wait_for_message(slug);
    assert!(!message.contains(TOKEN), "{message}");
    // The state holds the log of the service.
    let mut files = world.snapshot(&world.state_dir().display().to_string());
    // The data can hold nothing yet.
    let data = world.snapshot_if_any("~/.local/share/agents-army");
    files.extend(data.unwrap_or_default());
    for (path, (_, content)) in files {
        assert!(!holds(&content, TOKEN), "{}", path.display());
    }
}

fn holds(content: &[u8], text: &str) -> bool {
    content
        .windows(text.len())
        .any(|part| part == text.as_bytes())
}

// VERIFIES prompts:secret-goes-to-one-command
#[test]
#[ignore = "A secret goes to the input of one command: needs `agents-army script` and `agents-army run`"]
fn secret_goes_to_one_command() {
    let (world, worker) = python_world();
    world.install_shell_program("store", "cat > \"$HOME/stored-$1\"\n");
    let secret = "a \\b$'{c}\"é ";
    send(
        &worker,
        "steps",
        &[
            "secret: { save: token, text: \"The first secret.\" }",
            "secret: { save: other, text: \"The second secret.\" }",
            "{ run: [store, plain], input: token }",
            "{ run: [store, line], input: token, line_end: true }",
            "{ run: [store, no-line], input: token, line_end: false }",
            "{ run: [store, bytes], input: other }",
        ],
    );
    send_python(
        &worker,
        "python",
        "run, script, secret",
        &[
            "token = secret(\"The first secret.\")",
            "other = secret(\"The second secret.\")",
            "run([\"store\", \"plain\"], input=token)",
            "run([\"store\", \"line\"], input=token, line_end=True)",
            "run([\"store\", \"no-line\"], input=token, line_end=False)",
            "run([\"store\", \"bytes\"], input=other)",
        ],
    );
    for slug in ["steps", "python"] {
        let terminal = run(&world, slug);
        terminal.asks("The first secret.").keys("abc\r");
        terminal.asks("The second secret.");
        terminal.keys(&format!("{secret}\r"));
        assert_eq!(terminal.wait_for_the_end(), 0, "{}", terminal.screen());
        for (name, text) in [
            ("plain", "abc"),
            ("line", "abc\n"),
            ("no-line", "abc"),
            ("bytes", secret),
        ] {
            let file = world.path(&format!("~/stored-{name}"));
            assert_eq!(fs::read_to_string(&file).unwrap(), text, "{slug}: {name}");
            fs::remove_file(file).unwrap();
        }
    }
}

// VERIFIES prompts:enter-is-the-safe-answer
#[test]
#[ignore = "Enter gives the safe answer: needs `agents-army script` and `agents-army run`"]
fn enter_is_the_safe_answer() {
    let (world, worker) = python_world();
    world.install_command_that_ends("delete", 0);
    send(
        &worker,
        "clean",
        &[
            "confirm: { text: \"Delete 12 branches?\" }",
            "run: [delete]",
        ],
    );
    let terminal = run(&world, "clean");
    terminal.asks("Delete 12 branches?").keys("\r");
    assert_eq!(terminal.wait_for_the_end(), 1);

    send(
        &worker,
        "steps",
        &[
            "pause: { text: \"Look at the forge.\" }",
            "ask: { save: version, text: \"Which version?\", default: \"1.4.0\" }",
            "choose: { save: target, text: \"Which target?\", default: staging, \
             options: [testing, staging] }",
            "confirm: { text: \"Delete it?\", else: skip }",
            "run: [delete]",
            "ask: { save: name, text: \"Which name?\" }",
            "secret: { save: token, text: \"Which token?\" }",
            "run: [tell, \"{version}\", \"{target}\", \"{name}\"]",
        ],
    );
    send_python(
        &worker,
        "python",
        "ask, choose, confirm, pause, run, script, secret",
        &[
            "pause(\"Look at the forge.\")",
            "version = ask(\"Which version?\", default=\"1.4.0\")",
            "target = choose(\"Which target?\", [\"testing\", \"staging\"], default=\"staging\")",
            "if confirm(\"Delete it?\", stop=False):",
            "    run([\"delete\"])",
            "name = ask(\"Which name?\")",
            "token = secret(\"Which token?\")",
            "run([\"tell\", version, target, name], input=token)",
        ],
    );
    for (number, slug) in ["steps", "python"].into_iter().enumerate() {
        let terminal = run(&world, slug);
        for text in [
            "Look at the forge.",
            "Which version?",
            "Which target?",
            "Delete it?",
        ] {
            terminal.asks(text).keys("\r");
        }
        terminal.asks("Which name?");
        let _ = terminal.takes_no("", "Which name?");
        assert_eq!(state(&world, slug), "running");
        terminal.keys("heron\r");
        terminal.asks("Which token?");
        let _ = terminal.takes_no("", "Which token?");
        assert_eq!(state(&world, slug), "running");
        assert_eq!(told(&world).len(), number);
        terminal.keys("crow\r");
        assert_eq!(terminal.wait_for_the_end(), 0, "{}", terminal.screen());
        assert_eq!(told(&world).pop().unwrap(), "1.4.0 staging heron");
    }
    assert_eq!(world.command_starts("delete").len(), 0);
}

// VERIFIES prompts:only-yes-confirms
#[test]
#[ignore = "Only y and yes confirm: needs `agents-army script` and `agents-army run`"]
fn only_yes_confirms() {
    let (world, worker) = python_world();
    let yes = ["y", "Y", "yes", "YES", "Yes", " y", "yes  ", "  Y "];
    let texts: Vec<String> = (0..yes.len())
        .map(|number| format!("confirm: {{ text: \"Is word {number} a yes?\" }}"))
        .collect();
    let mut steps: Vec<&str> = texts.iter().map(String::as_str).collect();
    steps.push("run: [tell, all]");
    send(&worker, "each-yes", &steps);
    let terminal = run(&world, "each-yes");
    for (number, word) in yes.iter().enumerate() {
        terminal.asks(&format!("Is word {number} a yes?"));
        terminal.keys(&format!("{word}\r"));
    }
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(told(&world), ["all"]);

    let question = ["confirm: { text: \"Publish now?\" }", "run: [tell, no]"];
    for (slug, word) in [("first-word", "sure"), ("second-word", "yep")] {
        send(&worker, slug, &question);
        let terminal = run(&world, slug);
        terminal.asks("Publish now?");
        // The question itself holds `[y/N]` each time.
        let again = terminal.takes_no(word, "Publish now?");
        let again = again.replace("[y/N]", "").to_lowercase();
        let words: Vec<&str> = again.split(|sign: char| !sign.is_alphanumeric()).collect();
        assert!(words.contains(&"y") && words.contains(&"n"), "{again}");
        assert_eq!(state(&world, slug), "running");
        terminal.keys("n\r");
        assert_eq!(terminal.wait_for_the_end(), 1);
    }
    send(&worker, "stop", &question);
    let terminal = run(&world, "stop");
    terminal.asks("Publish now?").keys(" No \r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert_ne!(state(&world, "stop"), "ok");
    assert_eq!(told(&world), ["all"]);

    let skip = |other: &str| {
        [
            format!("confirm: {{ text: \"Publish now?\", else: {other} }}"),
            "run: [tell, skipped]".to_owned(),
            "run: [tell, next]".to_owned(),
        ]
    };
    for (other, code) in [("skip", 0), ("stop", 1)] {
        let slug = format!("else-{other}");
        send(&worker, &slug, &skip(other).each_ref().map(String::as_str));
        let terminal = run(&world, &slug);
        terminal.asks("Publish now?").keys("n\r");
        assert_eq!(terminal.wait_for_the_end(), code);
        assert_eq!(told(&world), ["all", "next"]);
    }

    a_script_in_python_takes_the_answer(&world, &worker);
}

#[track_caller]
fn a_script_in_python_takes_the_answer(world: &World, worker: &Agent) {
    send_python(
        worker,
        "values",
        "confirm, run, script",
        &[
            "first = confirm(\"The first one?\", stop=False)",
            "second = confirm(\"The second one?\", stop=False)",
            "run([\"tell\", str(first), str(second)])",
            "confirm(\"The last one?\")",
            "run([\"tell\", \"after\"])",
        ],
    );
    let terminal = run(world, "values");
    terminal.asks("The first one?").keys("yes\r");
    terminal.asks("The second one?").keys("n\r");
    terminal.asks("The last one?").keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert_eq!(told(world), ["all", "next", "True False"]);
}

// VERIFIES prompts:three-wrong-answers-end-a-prompt
#[test]
#[ignore = "Three wrong answers end a prompt safely: needs `agents-army script` and `agents-army run`"]
fn three_wrong_answers_end_a_prompt() {
    let world = World::new();
    let worker = worker_in_shop(&world);
    let value = "ask: { save: word, text: \"The question?\" }";
    let secret = "secret: { save: word, text: \"The question?\" }";
    let confirm = "confirm: { text: \"The question?\", else: skip }";
    let choice = "choose: { save: word, text: \"The question?\", default: staging, \
                  options: [testing, staging] }";
    let kinds = [
        ("value", value, "", "", false),
        ("secret", secret, "", "", false),
        ("question", confirm, "sure", "", true),
        ("choice", choice, "9", "staging", true),
    ];
    for (kind, prompt, answer, default, goes_on) in kinds {
        let last = if kind == "choice" {
            "run: [tell, last, \"{word}\"]"
        } else {
            "run: [tell, last]"
        };
        for (way, times) in [("three", 3), ("end", 0)] {
            let slug = format!("{kind}-{way}");
            let mut steps = vec![prompt];
            if kind == "question" {
                steps.push("run: [tell, wrong]");
            }
            steps.push(last);
            send(&worker, &slug, &steps);
            let before = told(&world).len();
            let terminal = run(&world, &slug);
            terminal.asks("The question?");
            for _ in 1..times {
                let _ = terminal.takes_no(answer, "The question?");
                assert_eq!(state(&world, &slug), "running");
            }
            // The end of the input ends the prompt at once.
            terminal.keys(&if times == 0 {
                "\x04".to_owned()
            } else {
                format!("{answer}\r")
            });
            assert_eq!(terminal.wait_for_the_end(), i32::from(!goes_on), "{slug}");
            let new = told(&world).split_off(before);
            if goes_on {
                assert_eq!(new, [format!("last {default}").trim()], "{slug}");
            } else {
                assert!(new.is_empty(), "{slug}: {new:?}");
                let script = record(&world, &slug);
                let reason = script["reason"].as_str().unwrap().to_lowercase();
                assert!(
                    reason.contains("value") || reason.contains(kind),
                    "{script}"
                );
            }
        }
    }
}

// VERIFIES prompts:three-wrong-answers-end-a-prompt
#[test]
#[ignore = "Three wrong answers end a prompt safely: needs `agents-army script` and `agents-army run`"]
fn the_end_of_the_input_ends_a_pause() {
    let world = World::new();
    let worker = worker_in_shop(&world);
    let pause = "pause: { text: \"Look at the forge.\" }";
    send(&worker, "deploy", &[pause, "run: [tell, deployed]"]);
    let terminal = run(&world, "deploy");
    terminal.asks("Look at the forge.").keys("\x04");
    assert_eq!(terminal.wait_for_the_end(), 1);
    assert!(told(&world).is_empty());
    let script = record(&world, "deploy");
    assert_ne!(script["state"], "ok");
    let reason = script["reason"].as_str().unwrap().to_lowercase();
    assert!(reason.contains("input"), "{script}");
}

// VERIFIES prompts:choice-shows-every-option
#[test]
#[ignore = "A choice shows every option: needs `agents-army script` and `agents-army run`"]
fn choice_shows_every_option() {
    let world = World::new();
    let worker = worker_in_shop(&world);
    let mut lines = Vec::new();
    for (slug, default) in [("first", "staging"), ("second", "testing")] {
        let choice = format!(
            "choose: {{ save: target, text: \"Where do we deploy?\", default: {default}, options: \
             [staging, {{ value: production, impossible: \"the tests failed\" }}, testing] }}"
        );
        send(&worker, slug, &[&choice, "run: [tell, \"{target}\"]"]);
        let terminal = run(&world, slug);
        terminal.asks("Where do we deploy?");
        // The last option comes with the whole prompt.
        wait_for_mark(&world, slug, CERTAIN);
        let line_of = |word: &str| {
            let lines = terminal.lines();
            let line = lines.iter().find(|line| line.contains(word));
            line.unwrap_or_else(|| panic!("no `{word}` in {}", terminal.screen()))
                .replace(slug, "")
        };
        for (number, option) in ["staging", "production", "testing"].iter().enumerate() {
            let line = line_of(option);
            assert!(line.contains(&(number + 1).to_string()), "{line}");
        }
        assert!(line_of("production").contains("the tests failed"));
        lines.push([line_of("staging"), line_of("testing")]);

        for answer in ["2", "production"] {
            let _ = terminal.takes_no(answer, "Where do we deploy?");
            assert_eq!(state(&world, slug), "running");
        }
        terminal.keys(if slug == "first" { "3\r" } else { "1\r" });
        assert_eq!(terminal.wait_for_the_end(), 0);
    }
    assert_eq!(told(&world), ["testing", "staging"]);
    // Only the mark of the default differs.
    assert_ne!(lines[0][0], lines[1][0]);
    assert_ne!(lines[0][1], lines[1][1]);
}

/// One prompt of each kind.
const EACH_KIND: [&str; 7] = [
    "pause: { text: \"Revoke the old token.\" }",
    "ask: { save: version, text: \"The version to release.\", default: \"1.4.0\" }",
    "secret: { save: token, text: \"A new forge token.\" }",
    "choose: { save: target, text: \"Where do we deploy?\", default: staging, \
     options: [staging, production] }",
    "confirm: { text: \"Publish it now?\" }",
    "{ run: [gh, auth, login], input: token }",
    "run: [tell, \"{version}\", \"{target}\"]",
];

/// The kind, the text, more words that the prompt shows, and the answer.
const EACH_FORM: [(&str, &str, &[&str], &str); 5] = [
    ("pause", "Revoke the old token.", &[], ""),
    ("value", "The version to release.", &["1.4.0"], "2.0.0"),
    ("secret", "A new forge token.", &["gh"], TOKEN),
    (
        "choice",
        "Where do we deploy?",
        &["staging", "production"],
        "2",
    ),
    ("yes or no", "Publish it now?", &[], "y"),
];

// VERIFIES prompts:each-kind-is-clear
#[test]
#[ignore = "Each kind of prompt says what to do: needs `agents-army script`, `agents-army run`, and the dashboard"]
fn each_kind_is_clear() {
    let world = World::new();
    let worker = worker_in_shop(&world);
    world.install_command_that_ends("gh", 0);
    send(&worker, "plain", &EACH_KIND);
    let terminal = run(&world, "plain");
    let mut above = 0;
    for (kind, text, words, answer) in EACH_FORM {
        terminal.asks(text);
        // The text of the prompt is complete when the program waits.
        wait_for_mark(&world, "plain", CERTAIN);
        terminal.wait_until(kind, |_| {
            let part = terminal.lines().split_off(above).join("\n");
            is_clear(&part, kind, words)
        });
        let lines = terminal.lines();
        let last = lines.iter().rfind(|line| !line.is_empty()).unwrap();
        assert_eq!(last.ends_with(':'), kind == "value", "{last}");
        assert_eq!(last.ends_with("[y/N]"), kind == "yes or no", "{last}");
        above = lines.iter().rposition(|line| !line.is_empty()).unwrap() + 1;
        type_answer(&terminal, kind, answer);
    }
    assert_eq!(terminal.wait_for_the_end(), 0);

    // In the dashboard, the same prompts are forms over the output.
    let mut steps = vec!["run: [work]"];
    steps.extend(EACH_KIND);
    send(&worker, "board", &steps);
    let inbox = run_in_the_dashboard(&world, "board");
    let command = world.running_command("work");
    command.print("the output before\n");
    inbox.shows("the output before");
    command.end(0);
    for (kind, text, words, answer) in EACH_FORM {
        inbox.shows(text);
        inbox.wait_until(kind, |screen| is_clear(screen, kind, words));
        wait_for_mark(&world, "board", CERTAIN);
        type_answer(&inbox, kind, answer);
    }
    wait_for("end of the script", || {
        (told(&world).len() == 2).then_some(())
    });
    assert_eq!(told(&world), ["2.0.0 production"; 2]);
    assert!(!inbox.raw().contains(TOKEN));
}

#[track_caller]
fn type_answer(terminal: &Pty, kind: &str, answer: &str) {
    if kind == "secret" {
        type_hidden(terminal, answer);
        return;
    }
    terminal.keys(answer);
    if kind == "value" {
        terminal.shows(answer);
    }
    terminal.keys("\r");
}

/// Whether a prompt shows its kind, its own words, and the keys that work.
fn is_clear(screen: &str, kind: &str, words: &[&str]) -> bool {
    let text = screen.to_lowercase();
    let holds = |words: &[&str]| words.iter().any(|word| text.contains(word));
    // Of a question, `y` and `n` work too.
    let mut words_of_it = text.split(|sign: char| !sign.is_alphanumeric());
    let keys = text.contains("enter")
        && text.contains("ctrl-c")
        && (kind != "yes or no"
            || words_of_it.clone().any(|word| word == "y") && words_of_it.any(|word| word == "n"));
    // A hidden field says that nothing shows.
    let hidden = kind != "secret" || holds(&["nothing", "hidden", "not show"]);
    keys && hidden && text.contains(kind) && words.iter().all(|word| screen.contains(word))
}

// VERIFIES prompts:script-that-waits-is-marked
#[test]
#[ignore = "A script that waits is marked: needs `agents-army script`, `agents-army run`, and the dashboard"]
fn script_that_waits_is_marked() {
    let (world, worker) = python_world();
    send(&worker, "copy", &["run: [work]"]);
    send(
        &worker,
        "release",
        &[
            "ask: { save: word, text: \"Which version?\" }",
            "run: [work]",
        ],
    );
    send_python(
        &worker,
        "announce",
        "ask, run, script",
        &["word = ask(\"Which channel?\")", "run([\"work\", word])"],
    );
    let copy = world.command(&["run", "copy", "--yes"]).start();
    go_on(&world, "copy");
    let running = world.running_command("work");
    for (slug, answer) in [("release", "1.4.0"), ("announce", "news")] {
        let terminal = run(&world, slug);
        terminal.asks(if slug == "release" {
            "Which version?"
        } else {
            "Which channel?"
        });
        wait_for_mark(&world, slug, CERTAIN);
        assert!(line_is_certain(&pending_line(&world, slug)));
        assert_eq!(mark(&world, "copy"), None);
        assert!(!pending_line(&world, "copy").contains("needs input"));

        let list = dashboard(&world, "copy");
        list.wait_until("mark in the dashboard", |screen| {
            screen
                .lines()
                .any(|line| line.contains(slug) && line_is_certain(line))
        });
        // The output can stand beside the list, on the same line.
        let marked = |line: &String| {
            let (_, rest) = line.split_once("copy").unwrap_or_default();
            let own = rest.split(slug).next().unwrap_or_default();
            own.contains("needs input")
        };
        assert!(!list.lines().iter().any(marked), "{}", list.screen());

        // The mark ends with the wait.
        terminal.keys(&format!("{answer}\r"));
        let command = wait_for("next step", || {
            let mut starts = world.command_starts("work").into_iter();
            starts.rfind(|start| start.pid() != running.pid() && start.runs())
        });
        wait_for_mark(&world, slug, None);
        assert!(!pending_line(&world, slug).contains("needs input"));
        list.wait_until("end of the mark", |screen| !screen.contains("needs input"));
        list.close();
        command.end(0);
        assert_eq!(terminal.wait_for_the_end(), 0);
    }
    running.end(0);
    let _ = copy.wait().ok();
}

// VERIFIES prompts:foreign-prompt-works
#[test]
#[ignore = "A prompt of another program works: needs `agents-army script`, `agents-army run`, and the dashboard"]
fn foreign_prompt_works() {
    let world = World::new();
    let worker = worker_in_shop(&world);
    world.install_sudo();
    world.install_command_that_ends("restart-shop", 0);
    world.install_shell_program(
        "terminals",
        "if [ -t 0 ] && [ -t 1 ]; then tell terminal; fi\n",
    );

    send(
        &worker,
        "restart",
        &["run: [terminals]", "run: [sudo, restart-shop, now]"],
    );
    let terminal = run(&world, "restart");
    terminal.shows("password for me");
    wait_for_mark(&world, "restart", GUESS);
    assert!(pending_line(&world, "restart").contains("needs input?"));
    assert_eq!(world.command_starts("restart-shop").len(), 0);
    terminal.keys("heron\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(world.command_starts("restart-shop").len(), 1);
    assert_eq!(told(&world), ["terminal"]);
    assert!(!terminal.raw().contains("heron"));

    // A command that hides its input, and one that reads for more than a second.
    for (slug, hidden) in [("hides", true), ("reads", false)] {
        send(&worker, slug, &["run: [work]"]);
        let inbox = run_in_the_dashboard(&world, slug);
        let command = world.running_command("work");
        never_within(
            Duration::from_millis(1500),
            "mark of a working command",
            || mark(&world, slug),
        );
        let start = Instant::now();
        let answer = command.ask("Its own question: ", hidden);
        if !hidden {
            // A command that reads for a shorter time gets no mark. A slow look
            // can get its answer after the second.
            never_within(Duration::from_millis(600), "early guess", || {
                let mark = mark(&world, slug);
                mark.filter(|_| start.elapsed() < Duration::from_secs(1))
            });
        }
        inbox.shows("Its own question:");
        wait_up_to(Duration::from_secs(5), "guess", || {
            (mark(&world, slug).as_deref() == GUESS).then_some(())
        });
        inbox.shows("needs input?");
        inbox.keys("crow");
        if !hidden {
            inbox.shows("crow");
        }
        inbox.keys("\r");
        assert_eq!(answer.wait(), "crow");
        wait_for_mark(&world, slug, None);
        command.print("the output after it\n");
        inbox.shows("the output after it");
        assert_eq!(inbox.screen().contains("crow"), !hidden);
        command.end(0);
        wait_for("end of the script", || {
            (state(&world, slug) == "ok").then_some(())
        });
        inbox.close();
    }

    // A prompt of the program itself keeps the certain mark.
    send(
        &worker,
        "own",
        &["secret: { save: word, text: \"Which token?\" }"],
    );
    let terminal = run(&world, "own");
    terminal.asks("Which token?");
    wait_for_mark(&world, "own", CERTAIN);
    never_within(Duration::from_secs(2), "guess", || {
        let mark = mark(&world, "own");
        (mark.as_deref() != CERTAIN).then_some(mark)
    });
}

// VERIFIES prompts:stop-restores-the-terminal
#[test]
#[ignore = "A stop at a prompt restores the terminal: needs `agents-army script`, `agents-army run`, and the dashboard"]
fn stop_restores_the_terminal() {
    let world = World::new();
    let worker = worker_in_shop(&world);
    let shell = world.in_terminal(&["bash"]);
    for (slug, prompt) in [
        (
            "secret",
            "secret: { save: word, text: \"The word of secret?\" }",
        ),
        ("value", "ask: { save: word, text: \"The word of value?\" }"),
        ("question", "confirm: { text: \"The word of question?\" }"),
    ] {
        send(&worker, slug, &[prompt, "run: [tell]"]);
        shell.keys(&format!("agents-army run {slug} --yes\r"));
        let command = first_command(&world, slug);
        let list = shell.raw().len();
        command.end(0);
        let question = format!("The word of {slug}?");
        wait_for(&question, || {
            shell.raw()[list..].contains(&question).then_some(())
        });
        shell.keys("half\x03");
        wait_for("stop of the script", || {
            (state(&world, slug) == "interrupted").then_some(())
        });
        // The shell reads the keys again when the program is gone.
        wait_for("end of `agents-army run`", || {
            let mut all = processes().into_iter();
            let runs = |argv: &[String]| {
                ["run", slug, "--yes"]
                    .iter()
                    .all(|word| argv.iter().any(|one| one == word))
            };
            (!all.any(|process| runs(&process.argv))).then_some(())
        });
        // `cat` leaves the terminal as it is, so only the terminal shows this.
        shell.keys(&format!("echo \"code of {slug}: $?\"; cat\r"));
        let code = format!("code of {slug}: 1");
        shell.wait_until(&code, |_| shell.lines().contains(&code));
        shell.keys(&format!("typed after {slug}"));
        shell.shows(&format!("typed after {slug}"));
        // The keys show before `cat` runs too, and then ctrl-c does not end it.
        let cat_runs = || processes().iter().any(|process| process.argv == ["cat"]);
        wait_for("start of `cat`", || cat_runs().then_some(()));
        shell.keys("\x03");
        wait_for("end of `cat`", || (!cat_runs()).then_some(()));
    }

    // In the dashboard, it stops the script in the same way.
    let steps = [
        "secret: { save: word, text: \"The word of the board?\" }",
        "run: [tell]",
    ];
    send(&worker, "board", &steps);
    let inbox = run_in_the_dashboard(&world, "board");
    inbox.shows("The word of the board?");
    wait_for_mark(&world, "board", CERTAIN);
    inbox.keys("half\x03");
    wait_for("stop of the script", || {
        (state(&world, "board") == "interrupted").then_some(())
    });
    assert!(told(&world).is_empty());
}

// VERIFIES prompts:prompt-waits-for-the-dashboard
#[test]
#[ignore = "A prompt waits for the user: needs the desktop notification, `agents-army script`, `agents-army run`, and the dashboard"]
fn prompt_waits_for_the_dashboard() {
    let world = World::without_service();
    let desktop = world.notifications();
    let _ = world.install_python_scripts();
    world.start_service();
    let worker = worker_in_shop(&world);
    let steps = [
        "run: [work]",
        "secret: { save: token, text: \"A new forge token.\" }",
        "{ run: [tell, done], input: token }",
    ];
    let waits = |slug: &str| {
        wait_for_mark(&world, slug, CERTAIN);
        wait_for("notification with the count", || {
            let shown = desktop.shown();
            let one = shown.first()?;
            let text = format!("{} {}", one.title, one.text);
            (shown.len() == 1 && text.contains('1')).then_some(())
        });
        never_within(Duration::from_secs(2), "end of the wait", || {
            (mark(&world, slug).as_deref() != CERTAIN).then_some(())
        });
        assert_eq!(state(&world, slug), "running");
    };

    send(&worker, "in-the-dashboard", &steps);
    let inbox = dashboard(&world, "in-the-dashboard");
    inbox.keys("r");
    go_on(&world, "in-the-dashboard");
    let command = world.running_command("work");
    inbox.close();
    let _ = inbox.wait_for_the_end();
    wait_for("empty desktop", || desktop.shown().is_empty().then_some(()));
    command.end(0);
    waits("in-the-dashboard");
    let inbox = dashboard(&world, "in-the-dashboard");
    inbox.shows("A new forge token.");
    last_line_names(&inbox, "enter");
    focus_the_output(&inbox);
    type_hidden(&inbox, "heron");
    wait_for("end of the script", || {
        (state(&world, "in-the-dashboard") == "ok").then_some(())
    });
    inbox.close();
    let _ = inbox.wait_for_the_end();

    send(&worker, "in-the-terminal", &steps[1..]);
    let terminal = run(&world, "in-the-terminal");
    terminal.asks("A new forge token.");
    waits("in-the-terminal");
    terminal.keys("heron\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    assert_eq!(told(&world), ["done", "done"]);

    a_prompt_in_a_test_ends_at_once(&worker);
}

/// In the test of a script, a prompt of the library fails at once and names its
/// kind, by the YAML field or by the word on the screen, unless the test
/// replaces the prompt.
#[track_caller]
fn a_prompt_in_a_test_ends_at_once(worker: &Agent) {
    let write = |file: &str, text: &str| fs::write(worker.dir().join(file), text).unwrap();
    write(
        "each_kind.py",
        "# /// script\n# requires-python = \">=3.14\"\n# dependencies = []\n# ///\n\
         from agents_army import ask, choose, confirm, pause, run, script, secret\n\n\n\
         def of_kind(kind: str) -> None:\n    if kind == \"pause\":\n        \
         pause(\"Look at it.\")\n    if kind == \"ask\":\n        \
         run([\"tell\", ask(\"Which one?\")])\n    if kind == \"secret\":\n        \
         run([\"tell\"], input=secret(\"Which one?\"))\n    if kind == \"confirm\":\n        \
         confirm(\"This one?\")\n    if kind == \"choose\":\n        \
         run([\"tell\", choose(\"Which one?\", [\"a\", \"b\"], default=\"a\")])\n\n\n\
         def version() -> str:\n    return ask(\"Which one?\")\n\n\n\
         @script(reason=\"The test.\")\ndef main() -> None:\n    of_kind(\"ask\")\n",
    );
    write(
        "test_each_kind.py",
        "import each_kind\nimport pytest\n\n\n\
         @pytest.mark.parametrize((\"kind\", \"word\"), [(\"pause\", \"pause\"), \
         (\"ask\", \"value\"), (\"secret\", \"secret\"), (\"confirm\", \"yes or no\"), \
         (\"choose\", \"choice\")])\n\
         def test_kind(kind: str, word: str) -> None:\n    \
         with pytest.raises(BaseException) as error:\n        each_kind.of_kind(kind)\n    \
         assert kind in str(error.value) or word in str(error.value)\n\n\n\
         def test_version(monkeypatch: pytest.MonkeyPatch) -> None:\n    \
         monkeypatch.setattr(each_kind, \"ask\", lambda text: \"heron\")\n    \
         assert each_kind.version() == \"heron\"\n",
    );
    let _ = worker.run(&["script", "check", "each_kind.py"]).ok();
}

/// The record holds a question with its answer, for a person and as data.
#[track_caller]
fn is_recorded(worker: &Agent, slug: &str, kind: &str, question: &str, answer: &str) {
    let ends_with_it = |text: &str| {
        let before = text.trim_end().strip_suffix(answer);
        before.is_some_and(|before| !before.ends_with(char::is_alphanumeric))
    };
    let output = worker.run(&["script", "show", slug]).ok();
    let mut lines = output.stdout.lines();
    let line = lines.any(|line| line.contains(question) && ends_with_it(line));
    assert!(line, "no `{question}` with `{answer}` in {output}");

    let script = worker.run(&["script", "show", slug, "--json"]).ok().json();
    let mut steps = script["steps"].as_array().unwrap().clone();
    steps.retain(|step| step["text"] == question);
    assert_eq!(steps.len(), 1, "{script}");
    assert_eq!(steps[0]["answer"], answer, "{script}");
    assert_eq!(steps[0]["kind"], kind, "{script}");
}

// VERIFIES prompts:answers-are-recorded
#[test]
#[ignore = "Each answer is recorded: needs `agents-army script` and `agents-army run`"]
fn answers_are_recorded() {
    let (world, worker) = python_world();
    world.install_command_that_ends("gh", 0);
    let mut steps = EACH_KIND.to_vec();
    steps.insert(5, "confirm: { text: \"Tell it to all?\", else: skip }");
    steps.insert(6, "run: [tell, all]");
    send(&worker, "release", &steps);
    let terminal = run(&world, "release");
    for (_, text, _, answer) in EACH_FORM {
        terminal.asks(text).keys(&format!("{answer}\r"));
    }
    terminal.asks("Tell it to all?").keys("n\r");
    assert_eq!(terminal.wait_for_the_end(), 0);
    for (kind, question, answer) in [
        ("pause", "Revoke the old token.", "continued"),
        ("ask", "The version to release.", "2.0.0"),
        ("secret", "A new forge token.", "received, hidden"),
        ("choose", "Where do we deploy?", "production"),
        ("confirm", "Publish it now?", "yes"),
        ("confirm", "Tell it to all?", "no"),
    ] {
        is_recorded(&worker, "release", kind, question, answer);
    }
    // The rules hold for a script in Python too, also after a wrong answer.
    send_python(
        &worker,
        "python",
        "ask, choose, run, script",
        &[
            "version = ask(\"The version to release.\")",
            "target = choose(\"Where do we deploy?\", [\"staging\", \"production\"], \
             default=\"staging\")",
            "run([\"tell\", version, target])",
        ],
    );
    let terminal = run(&world, "python");
    terminal.asks("The version to release.");
    let _ = terminal.takes_no("", "The version to release.");
    terminal.keys("3.0.0\r");
    terminal.asks("Where do we deploy?");
    let _ = terminal.takes_no("9", "Where do we deploy?");
    terminal.keys("2\r");
    assert_eq!(terminal.wait_for_the_end(), 0, "{}", terminal.screen());
    assert_eq!(told(&world).pop().unwrap(), "3.0.0 production");
    is_recorded(&worker, "python", "ask", "The version to release.", "3.0.0");
    is_recorded(
        &worker,
        "python",
        "choose",
        "Where do we deploy?",
        "production",
    );
}
