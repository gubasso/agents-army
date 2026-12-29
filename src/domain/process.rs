//! Which agent a process is, by its command line.

use serde::{Deserialize, Serialize};

use super::path_pattern::{PathPattern, fits};

/// A program that runs a script, with the options that stand before the script.
struct Interpreter {
    /// A version can follow a name, as in `python3.14`.
    names: &'static [&'static str],
    /// The options that take the place of a script, such as a text to run.
    instead: &'static [&'static str],
    /// The options whose value is the rest of the word, or else the next word.
    with_a_value: &'static [&'static str],
    /// The options whose value is only the rest of the word. It can be missing.
    with_a_value_inside: &'static [&'static str],
    /// Whether the letters of a word go on after a letter with a value, as in
    /// `-oe pipefail`.
    letters_go_on: bool,
    /// Whether an option can start with `+`.
    has_plus: bool,
    /// The command that can stand before the script.
    command: Option<&'static str>,
}

/// The decision record about the command line names the source of each entry.
const INTERPRETERS: [Interpreter; 10] = [
    Interpreter {
        names: &["bash", "dash", "sh"],
        instead: &["-c", "-s"],
        with_a_value: &["-o", "-O", "--rcfile", "--init-file"],
        with_a_value_inside: &[],
        letters_go_on: true,
        has_plus: true,
        command: None,
    },
    Interpreter {
        names: &["zsh"],
        instead: &["-c", "-s"],
        with_a_value: &["-o", "--emulate"],
        with_a_value_inside: &[],
        letters_go_on: false,
        has_plus: true,
        command: None,
    },
    Interpreter {
        names: &["ksh"],
        instead: &["-c", "-s"],
        with_a_value: &["-o", "-R", "-T"],
        with_a_value_inside: &[],
        letters_go_on: false,
        has_plus: true,
        command: None,
    },
    Interpreter {
        names: &["fish"],
        instead: &["-c", "--command"],
        with_a_value: &[
            "-C",
            "-D",
            "-d",
            "-f",
            "-o",
            "-p",
            "--debug",
            "--debug-output",
            "--debug-stack-frames",
            "--features",
            "--init-command",
            "--profile",
            "--profile-startup",
        ],
        with_a_value_inside: &[],
        letters_go_on: false,
        has_plus: false,
        command: None,
    },
    Interpreter {
        names: &["python"],
        instead: &["-c", "-m"],
        with_a_value: &["-W", "-X", "--check-hash-based-pycs"],
        with_a_value_inside: &[],
        letters_go_on: false,
        has_plus: false,
        command: None,
    },
    Interpreter {
        names: &["node", "nodejs"],
        instead: &["-e", "-p", "-pe", "--eval", "--print", "--run"],
        with_a_value: &[
            "-C",
            "-r",
            "--conditions",
            "--cpu-prof-dir",
            "--cpu-prof-interval",
            "--cpu-prof-name",
            "--debug-port",
            "--diagnostic-dir",
            "--disable-proto",
            "--disable-warning",
            "--dns-result-order",
            "--env-file",
            "--env-file-if-exists",
            "--experimental-config-file",
            "--experimental-default-config-file",
            "--config-file",
            "--experimental-loader",
            "--experimental-package-map",
            "--experimental-test-isolation",
            "--experimental-test-tag-filter",
            "--heap-prof-dir",
            "--heap-prof-interval",
            "--heap-prof-name",
            "--heapsnapshot-near-heap-limit",
            "--heapsnapshot-signal",
            "--icu-data-dir",
            "--import",
            "--input-type",
            "--inspect-port",
            "--inspect-publish-uid",
            "--loader",
            "--localstorage-file",
            "--max-http-header-size",
            "--max-old-space-size-percentage",
            "--network-family-autoselection-attempt-timeout",
            "--openssl-config",
            "--process-timeout",
            "--redirect-warnings",
            "--report-dir",
            "--report-directory",
            "--report-filename",
            "--report-signal",
            "--require",
            "--secure-heap",
            "--secure-heap-min",
            "--snapshot-blob",
            "--test-concurrency",
            "--test-coverage-branches",
            "--test-coverage-exclude",
            "--test-coverage-functions",
            "--test-coverage-include",
            "--test-coverage-lines",
            "--test-global-setup",
            "--test-isolation",
            "--test-name-pattern",
            "--test-random-seed",
            "--test-reporter",
            "--test-reporter-destination",
            "--test-rerun-failures",
            "--test-shard",
            "--test-skip-pattern",
            "--test-timeout",
            "--title",
            "--tls-cipher-list",
            "--tls-keylog",
            "--trace-event-categories",
            "--trace-event-file-pattern",
            "--trace-require-module",
            "--unhandled-rejections",
            "--use-largepages",
            "--v8-pool-size",
            "--vfs-load",
            "--watch-kill-signal",
            "--watch-path",
        ],
        with_a_value_inside: &[],
        letters_go_on: false,
        has_plus: false,
        command: None,
    },
    Interpreter {
        names: &["bun"],
        instead: &["-e", "-p", "--eval", "--print"],
        with_a_value: &[
            "-F",
            "-d",
            "-l",
            "-r",
            "--conditions",
            "--console-depth",
            "--cpu-prof-dir",
            "--cpu-prof-interval",
            "--cpu-prof-name",
            "--cron-period",
            "--cron-title",
            "--cwd",
            "--define",
            "--disable-warning",
            "--dns-result-order",
            "--drop",
            "--elide-lines",
            "--env-file",
            "--extension-order",
            "--feature",
            "--fetch-preconnect",
            "--filter",
            "--heap-prof-dir",
            "--heap-prof-interval",
            "--heap-prof-name",
            "--import",
            "--install",
            "--jsx-factory",
            "--jsx-fragment",
            "--jsx-import-source",
            "--jsx-runtime",
            "--loader",
            "--main-fields",
            "--max-http-header-size",
            "--port",
            "--preload",
            "--redirect-warnings",
            "--require",
            "--shell",
            "--title",
            "--tsconfig-override",
            "--unhandled-rejections",
            "--user-agent",
            "--watch-kill-signal",
        ],
        with_a_value_inside: &[],
        letters_go_on: false,
        has_plus: false,
        command: Some("run"),
    },
    Interpreter {
        names: &["deno"],
        instead: &[],
        with_a_value: &[
            "-L",
            "-c",
            "--cert",
            "--conditions",
            "--config",
            "--ext",
            "--import-map",
            "--inspect-publish-uid",
            "--location",
            "--lock",
            "--log-level",
            "--min-dep-age",
            "--node-modules-linker",
            "--preload",
            "--require",
            "--seed",
        ],
        with_a_value_inside: &[],
        letters_go_on: false,
        has_plus: false,
        command: Some("run"),
    },
    Interpreter {
        names: &["perl"],
        instead: &["-e", "-E"],
        with_a_value: &["-I", "-M", "-m"],
        with_a_value_inside: &["-C", "-D", "-F", "-V", "-i", "-x", "-:"],
        letters_go_on: false,
        has_plus: false,
        command: None,
    },
    Interpreter {
        names: &["ruby"],
        instead: &["-e"],
        with_a_value: &[
            "-C",
            "-E",
            "-I",
            "-X",
            "-r",
            "--backtrace-limit",
            "--crash-report",
            "--disable",
            "--dump",
            "--enable",
            "--encoding",
            "--external-encoding",
            "--internal-encoding",
            "--parser",
        ],
        with_a_value_inside: &["-F", "-K", "-i", "-x", "-:"],
        letters_go_on: false,
        has_plus: false,
        command: None,
    },
];

impl Interpreter {
    fn of(program: &str) -> Option<&'static Self> {
        let is_version = |sign: char| sign.is_ascii_digit() || sign == '.';
        let name = last_part(program).trim_end_matches(is_version);
        INTERPRETERS.iter().find(|one| one.names.contains(&name))
    }

    /// The script in these arguments, or `None` where the program runs another
    /// text.
    fn script<'a>(&self, arguments: &'a [String]) -> Option<&'a str> {
        let mut words = arguments.iter().map(String::as_str);
        let mut command = self.command;
        while let Some(word) = words.next() {
            if word == "--" || (word == "-" && self.has_plus) {
                return words.next();
            }
            if word == "-" {
                return None;
            }
            let is_option = word.starts_with('-') || (self.has_plus && word.starts_with('+'));
            if !is_option {
                if command.take() == Some(word) {
                    continue;
                }
                return Some(word);
            }
            match self.meaning(word) {
                Meaning::Instead => return None,
                Meaning::Takes(values) => {
                    for _ in 0..values {
                        words.next();
                    }
                }
            }
        }
        None
    }

    fn meaning(&self, word: &str) -> Meaning {
        if self.instead.contains(&word) {
            return Meaning::Instead;
        }
        if self.with_a_value.contains(&word) {
            return Meaning::Takes(1);
        }
        if word.starts_with("--") {
            let name = word.split('=').next().unwrap_or(word);
            return if self.instead.contains(&name) {
                Meaning::Instead
            } else {
                Meaning::Takes(0)
            };
        }
        // Several letters can share one `-`.
        let has = |options: &[&str], letter: char| {
            let mut short = options.iter().filter(|option| option.len() == 2);
            short.any(|option| option.ends_with(letter))
        };
        let mut values = 0;
        for (place, letter) in word.char_indices().skip(1) {
            if has(self.instead, letter) {
                return Meaning::Instead;
            }
            if has(self.with_a_value, letter) {
                let is_last = place + letter.len_utf8() == word.len();
                if self.letters_go_on || is_last {
                    values += 1;
                }
                if !self.letters_go_on {
                    // The rest of the word is the value.
                    return Meaning::Takes(values);
                }
            }
            if has(self.with_a_value_inside, letter) {
                return Meaning::Takes(values);
            }
        }
        Meaning::Takes(values)
    }
}

/// What an option means for the words after it.
enum Meaning {
    /// So many words after it are values.
    Takes(usize),
    /// No script follows.
    Instead,
}

/// A process, which no later one can be: its id, and its start in ticks after the
/// start of the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProcessId {
    pub pid: u32,
    pub started: u64,
}

/// A running agent above a process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub id: ProcessId,
    pub parent: u32,
    pub program: Program,
    /// The names of the profiles whose `process` names this program.
    pub profiles: Vec<String>,
}

/// What a process runs: a program, or a script of an interpreter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    pub is_script: bool,
}

impl Program {
    /// The program of a command line.
    pub fn of(command: &[String]) -> Self {
        let programs = programs_of(command);
        Self {
            name: programs
                .last()
                .map_or("", |path| last_part(path))
                .to_owned(),
            is_script: programs.len() > 1,
        }
    }

    /// Whether this program can be the agent that the outer one starts. A script and
    /// its binary can have the same name.
    fn is_started_by(&self, outer: &Self) -> bool {
        self.name != outer.name || (outer.is_script && !self.is_script)
    }
}

impl Sender {
    /// Whether this agent and the one that started it are one agent. A program can
    /// start its agent as its child, with no process between them, and one profile
    /// then names both programs.
    fn is_one_with(&self, outer: &Self) -> bool {
        self.parent == outer.id.pid
            && self.program.is_started_by(&outer.program)
            && self
                .profiles
                .iter()
                .any(|name| outer.profiles.contains(name))
    }
}

/// Whether a caller outlived its agent: none stands above it, and the known one of the
/// session, the first of `line`, runs somewhere else. With no known one, nobody can
/// tell, for example where the variables of the agent are out of reach.
pub fn is_an_orphan(agents: &[Sender], line: &[ProcessId], above: &[ProcessId]) -> bool {
    agents.is_empty() && line.first().is_some_and(|known| !above.contains(known))
}

/// Whether the innermost of these agents works for another one of them. They
/// stand from the innermost to the outermost. `last` sent the last event of the
/// session. `line` holds the agent that is known to run there, and each process
/// above it.
///
/// An agent can lose its parent, for example when a shell starts it in the
/// background. It is in no line with the known one, and works for it.
pub fn is_inside_another(agents: &[Sender], last: Option<ProcessId>, line: &[ProcessId]) -> bool {
    let is_apart = agents.first().is_some_and(|sender| {
        let runs_beside = |last: &ProcessId| agents.iter().all(|agent| agent.id != *last);
        line.first().is_some_and(runs_beside) && !line.contains(&sender.id)
    });
    if is_apart {
        return true;
    }
    let place = agents.iter().position(|agent| Some(agent.id) == last);
    place.map_or_else(
        || {
            let mut pairs = agents.windows(2);
            pairs.any(|pair| !pair[0].is_one_with(&pair[1]))
        },
        |place| place > 0,
    )
}

/// The name of an agent profile, with the names of its running program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub agent: String,
    pub process: Vec<String>,
}

/// The profile of a process, among the ones that count for it: the first one in
/// `order`, and else the first one in the alphabet.
pub fn choice<'a>(counting: &[&'a str], order: &[String]) -> Option<&'a str> {
    let place = |agent: &str| {
        let place = order.iter().position(|one| one == agent);
        place.unwrap_or(order.len())
    };
    let keyed = counting.iter().map(|agent| (place(agent), *agent));
    keyed.min().map(|(_, agent)| agent)
}

/// The profiles that count for a process. Where several match, the ones that find
/// its conversation count, and all of them where none does. A name with a `/` is a
/// path below `home`.
pub fn counting<'a>(
    command: &[String],
    known: &'a [Known],
    home: &str,
    finds_the_conversation: impl Fn(&str) -> bool,
) -> Vec<&'a str> {
    let fitting = agents_with(command, known, home);
    if fitting.len() < 2 {
        return fitting;
    }
    let finding = fitting.iter().copied();
    let finding: Vec<&str> = finding
        .filter(|agent| finds_the_conversation(agent))
        .collect();
    if finding.is_empty() { fitting } else { finding }
}

/// The name of each profile whose `process` names the program of a command line.
pub fn agents_with<'a>(command: &[String], known: &'a [Known], home: &str) -> Vec<&'a str> {
    let programs = programs_of(command);
    let is_one = |own: &String| {
        programs.iter().any(|program| {
            if own.contains('/') {
                PathPattern::parse(own).is_ok_and(|path| fits(&path.expand(home), program))
            } else {
                !own.is_empty() && last_part(program) == own
            }
        })
    };
    let fitting = known.iter().filter(|one| one.process.iter().any(is_one));
    fitting.map(|one| one.agent.as_str()).collect()
}

/// The programs that a command line names: its first entry, and for an
/// interpreter also the script.
fn programs_of(command: &[String]) -> Vec<&str> {
    let Some((program, arguments)) = command.split_first() else {
        return Vec::new();
    };
    let mut programs = vec![program.as_str()];
    programs.extend(Interpreter::of(program).and_then(|one| one.script(arguments)));
    programs
}

/// The name of a program without its folder.
pub fn last_part(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(all: &[(&str, &str)]) -> Vec<Known> {
        let one = |(agent, process): &(&str, &str)| Known {
            agent: (*agent).to_owned(),
            process: vec!["other".to_owned(), (*process).to_owned()],
        };
        all.iter().map(one).collect()
    }

    fn words(command: &[&str]) -> Vec<String> {
        command.iter().map(|word| (*word).to_owned()).collect()
    }

    fn agent(command: &[&str], first: &str, with_the_conversation: &str) -> Option<String> {
        let known = known(&[
            ("robin", "bird"),
            ("heron", "bird"),
            ("claude", "claude"),
            ("wren", "~/.wren/versions/*"),
            ("swift", "/opt/swift/bin/swift"),
        ]);
        let finds = |agent: &str| agent == with_the_conversation;
        choice(
            &counting(&words(command), &known, "/home/me", finds),
            &words(&[first]),
        )
        .map(str::to_owned)
    }

    #[test]
    fn a_caller_is_an_orphan_only_beside_the_known_agent() {
        let [one, other] = [4, 9].map(|pid| ProcessId { pid, started: 7 });
        assert!(is_an_orphan(&[], &[one], &[other]));
        // The agent stands above the caller, although nobody can read its variables.
        assert!(!is_an_orphan(&[], &[one], &[other, one]));
        assert!(!is_an_orphan(&[], &[], &[other]));
    }

    #[test]
    fn the_last_part_of_the_program_names_the_agent() {
        for command in [
            &["claude"][..],
            &["/usr/bin/claude", "--resume=x"],
            &["node", "/opt/claude", "x"],
            &["/usr/bin/python3.14", "-u", "bin/claude"],
        ] {
            assert_eq!(
                agent(command, "", "").as_deref(),
                Some("claude"),
                "{command:?}"
            );
        }
        for command in [
            &[][..],
            &[""],
            &["vim", "claude"],
            &["claude-code"],
            &["node", "--claude", "/opt/claude.js"],
            &["node", "/opt/x", "claude"],
            &["/claude/bin/x"],
        ] {
            assert_eq!(agent(command, "", ""), None, "{command:?}");
        }
    }

    #[test]
    fn only_the_script_of_an_interpreter_names_an_agent() {
        for command in [
            &["node", "-r", "/x/hook.js", "/opt/claude"][..],
            &["node", "--import=/x/hook.js", "--inspect", "/opt/claude"],
            &["node", "--", "/opt/claude", "-e"],
            &["python3", "-W", "ignore", "/opt/claude"],
            &["python3", "-uWignore", "/opt/claude", "-c"],
            &["python3", "-uX", "dev", "/opt/claude"],
            &["bash", "-eo", "pipefail", "/opt/claude"],
            &["bash", "-oO", "pipefail", "extglob", "/opt/claude"],
            &["bash", "-oe", "pipefail", "+o", "posix", "/opt/claude"],
            &["sh", "-", "/opt/claude"],
            &["bun", "run", "/opt/claude"],
            &["deno", "run", "-A", "--config", "x.json", "/opt/claude"],
            &["perl", "-w", "-I", "/lib", "/opt/claude"],
            &["perl", "-Mstrict", "-MList::Util=sum", "/opt/claude"],
            &["perl", "-M", "strict", "/opt/claude"],
            &["perl", "-i.back", "-F/e/", "-CSE", "/opt/claude"],
            &["perl", "-d:Trace", "-De", "-x/dev", "/opt/claude"],
            &["ruby", "-rjson", "/opt/claude"],
            &["ruby", "-W:experimental", "-W1", "/opt/claude"],
            &["ruby", "-Fe", "-ie", "-Ke", "-xe", "/opt/claude"],
            &["ruby", "--enable", "gems", "/opt/claude"],
            &["zsh", "-oerrexit", "/opt/claude"],
            &["zsh", "-eo", "errexit", "/opt/claude"],
            &["zsh", "--emulate", "sh", "+O", "/opt/claude"],
            &["ksh", "-T", "1", "-oerrexit", "/opt/claude"],
            &["fish", "-p", "/x/times", "/opt/claude"],
            &["fish", "-NP", "/opt/claude"],
            &["node", "--watch-path", "/x", "--watch", "/opt/claude"],
            &["node", "--cpu-prof-dir", "/x", "/opt/claude"],
            &["node", "--test-reporter", "spec", "/opt/claude"],
            &["node", "--localstorage-file", "/x", "/opt/claude"],
            &["bun", "--require", "x", "--import", "y", "/opt/claude"],
            &["bun", "-c", "--port", "80", "/opt/claude"],
            &[
                "bun",
                "-d",
                "A:1",
                "--tsconfig-override",
                "x",
                "/opt/claude",
            ],
            &["bun", "run", "--conditions", "x", "/opt/claude"],
            &["bun", "--inspect", "/opt/claude"],
            &["deno", "run", "-r", "/opt/claude"],
            &["deno", "run", "--env-file", "--reload=x", "/opt/claude"],
            &["deno", "-L", "info", "run", "--ext", "js", "/opt/claude"],
        ] {
            let found = agent(command, "", "");
            assert_eq!(found.as_deref(), Some("claude"), "{command:?}");
        }
        for command in [
            &["sh", "-c", "claude"][..],
            &["bash", "-lc", "claude"],
            &["bash", "-s", "claude"],
            &["fish", "--command=x", "claude"],
            &["python3", "-m", "claude"],
            &["python3", "-Im", "claude"],
            &["python3", "-", "claude"],
            &["node", "-r", "/x/claude", "app.js"],
            &["node", "--require", "/x/claude", "app.js"],
            &["node", "-e", "1", "claude"],
            &["node", "--eval=1", "claude"],
            &["node", "-r", "/x/claude"],
            &["bun", "/x/run", "claude"],
            &["perl", "-ne", "1", "claude"],
            &["perl", "-m", "/x/claude", "app.pl"],
            &["ruby", "-W1e", "1", "claude"],
            &["ruby", "-le", "1", "claude"],
            &["fish", "-p", "/x/claude", "app.fish"],
            &["node", "--test-reporter", "/x/claude", "app.js"],
            &["bun", "--preload", "/x/claude", "app.js"],
            &["deno", "run", "-c", "/x/claude", "app.js"],
        ] {
            assert_eq!(agent(command, "", ""), None, "{command:?}");
        }
    }

    #[test]
    fn a_name_with_a_slash_fits_the_whole_path() {
        for command in [
            &["/home/me/.wren/versions/2.1.7", "--x"][..],
            &["bun", "/home/me/.wren/versions/2.1.7"],
        ] {
            assert_eq!(
                agent(command, "", "").as_deref(),
                Some("wren"),
                "{command:?}"
            );
        }
        let swift = agent(&["/opt/swift/bin/swift"], "", "");
        assert_eq!(swift.as_deref(), Some("swift"));
        for command in [
            &["2.1.7"][..],
            &["/home/me/.wren/versions/2.1.7/bin"],
            &["/home/you/.wren/versions/2.1.7"],
            &["swift"],
            &["/usr/bin/swift"],
        ] {
            assert_eq!(agent(command, "", ""), None, "{command:?}");
        }
    }

    #[test]
    fn of_two_profiles_the_conversation_counts_then_the_default_then_the_alphabet() {
        let of = |default: &str, conversation: &str| agent(&["bird"], default, conversation);
        assert_eq!(of("heron", "robin").as_deref(), Some("robin"));
        assert_eq!(of("robin", "claude").as_deref(), Some("robin"));
        assert_eq!(of("claude", "").as_deref(), Some("heron"));
    }

    /// The default agent wins only among those that find the conversation.
    #[test]
    fn a_default_agent_that_finds_no_conversation_does_not_win() {
        let known = known(&[("finch", "heron"), ("heron", "heron"), ("ibis", "heron")]);
        let of = |order: &[&str], finds: &[&str]| {
            let finds = |agent: &str| finds.contains(&agent);
            let all = counting(&words(&["heron"]), &known, "/home/me", finds);
            choice(&all, &words(order)).map(str::to_owned)
        };
        assert_eq!(of(&["finch"], &["heron", "ibis"]).as_deref(), Some("heron"));
        assert_eq!(of(&["ibis"], &["heron", "ibis"]).as_deref(), Some("ibis"));
        assert_eq!(of(&["finch"], &["ibis"]).as_deref(), Some("ibis"));
        assert_eq!(of(&["ibis"], &[]).as_deref(), Some("ibis"));
        // The list of the user goes before the alphabet.
        assert_eq!(of(&["wren", "ibis", "heron"], &[]).as_deref(), Some("ibis"));
        assert_eq!(of(&["wren"], &[]).as_deref(), Some("finch"));
    }

    // VERIFIES agents:event-counts-for-its-own-session
    #[test]
    fn an_agent_inside_another_one_is_known() {
        // Each one is a process with its parent and its program.
        let is_inside = |line: &[(u32, u32, &str)], last: Option<u32>| {
            let id = |pid| ProcessId { pid, started: 1 };
            let sender = |(pid, parent, program): &(u32, u32, &str)| Sender {
                id: id(*pid),
                parent: *parent,
                program: Program::of(&words(&program.split(' ').collect::<Vec<_>>())),
                profiles: match *program {
                    "codex" | "node codex" | "node codex.js" => {
                        vec!["codex".to_owned(), "codex-session".to_owned()]
                    }
                    other => vec![other.to_owned()],
                },
            };
            let line: Vec<Sender> = line.iter().map(sender).collect();
            is_inside_another(&line, last.map(id), &[])
        };
        assert!(!is_inside(&[], None));
        assert!(!is_inside(&[(2, 1, "claude")], None));
        assert!(!is_inside(&[(2, 1, "claude")], Some(2)));
        // Between the two, a shell stands, or the agent started itself.
        assert!(is_inside(&[(4, 3, "codex"), (2, 1, "claude")], None));
        assert!(is_inside(&[(3, 2, "claude"), (2, 1, "claude")], None));
        // No profile names both programs.
        assert!(is_inside(&[(3, 2, "codex"), (2, 1, "claude")], None));
        assert!(!is_inside(
            &[(3, 2, "codex"), (2, 1, "codex-session")],
            None
        ));
        // A script starts the agent as its child.
        let pair = [(3, 2, "codex"), (2, 1, "node codex.js")];
        assert!(!is_inside(&pair, None));
        assert!(!is_inside(&pair, Some(3)));
        // The script can have the name of its binary, and the other way round one
        // agent started another one.
        assert!(!is_inside(&[(3, 2, "codex"), (2, 1, "node codex")], None));
        for script in ["node codex", "node codex.js"] {
            let line = [(4, 3, "codex"), (3, 2, script), (2, 1, "codex-session")];
            assert!(!is_inside(&line, None));
            assert!(!is_inside(&line, Some(4)));
            let inner = [(5, 4, "codex"), line[0], line[1], line[2]];
            assert!(is_inside(&inner, None));
            assert!(is_inside(&inner, Some(4)));
        }
        assert!(is_inside(&[(3, 2, "node codex"), (2, 1, "codex")], None));
        assert!(is_inside(
            &[(3, 2, "node codex"), (2, 1, "node codex")],
            None
        ));
        // The outer one sent an event before, so it is an agent of its own.
        assert!(is_inside(&pair, Some(2)));
        assert!(is_inside(&[(5, 4, "pi"), pair[0], pair[1]], Some(3)));
        // The program started its agent again.
        assert!(!is_inside(&[(9, 2, "codex"), pair[1]], Some(3)));
    }

    // VERIFIES agents:event-counts-for-its-own-session
    #[test]
    fn an_agent_in_the_background_works_for_the_one_that_runs() {
        let id = |pid| ProcessId { pid, started: 1 };
        // The senders have only a shell of the background above them.
        let is_inside = |senders: &[u32], last: u32, line: &[u32]| {
            let sender = |pid: &u32| Sender {
                id: id(*pid),
                parent: 1,
                program: Program::of(&words(&["claude"])),
                profiles: vec!["claude".to_owned()],
            };
            let senders: Vec<Sender> = senders.iter().map(sender).collect();
            let line: Vec<ProcessId> = line.iter().map(|pid| id(*pid)).collect();
            is_inside_another(&senders, Some(id(last)), &line)
        };
        assert!(is_inside(&[7], 3, &[3, 2, 1]));
        // The last one ended, or it is the sender, or the sender started it.
        assert!(!is_inside(&[7], 3, &[]));
        assert!(!is_inside(&[3], 3, &[3, 2, 1]));
        assert!(!is_inside(&[2], 3, &[3, 2, 1]));
        // No agent is above the caller, so nothing tells another one.
        assert!(!is_inside(&[], 3, &[3, 2, 1]));
    }

    // VERIFIES agents:event-counts-for-its-own-session
    #[test]
    fn a_script_and_its_binary_are_two_programs() {
        let program = |command: &[&str]| {
            let program = Program::of(&words(command));
            (program.name, program.is_script)
        };
        let script = program(&["node", "/opt/robin/robin.js", "--once"]);
        assert_eq!(script, ("robin.js".to_owned(), true));
        let binary = program(&["/opt/robin/vendor/robin", "--once"]);
        assert_eq!(binary, ("robin".to_owned(), false));
        assert_eq!(
            program(&["node", "/usr/bin/robin"]),
            ("robin".to_owned(), true)
        );
        assert_eq!(program(&[]), (String::new(), false));
    }
}
