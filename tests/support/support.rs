//! The shared mechanics of the tests: one user, one host, and a fake for each border.
//!
//! # A test
//!
//! A test makes a [`World`], acts as the user or as an agent, and looks at what
//! the public commands and files show. It reads no file of the state, because
//! the same tests run against another program through `AGENTS_ARMY_BIN`.
//!
//! ```ignore
//! // VERIFIES soldiers:scratch-belongs-to-the-soldier
//! #[test]
//! fn scratch_belongs_to_the_soldier() {
//!     let world = World::new();
//!     let shop = world.project("shop");
//!     let worker = world.open("worker-shop", "worker", &shop.dir);
//!     let folder = PathBuf::from(worker.env("AGENTS_ARMY_SCRATCH").unwrap());
//!     let _ = world.user(&["retire", "worker-shop", "--now"]).ok();
//!     assert!(!folder.exists());
//! }
//! ```
//!
//! - The name is the one in the `Verify:` line of the rule, in the module of its
//!   area, and the marker `VERIFIES <rule-id>` stands above it.
//! - The scenario of the rule comes first, then the other promises of its text.
//! - Only words of the specs are in an assertion. A refusal has the exit
//!   code 1, which is [`Output::refused`], and a wrong use has 2. Where the specs
//!   leave it open, use [`Output::failed`]. Where they give no wording, look for the name,
//!   the path, or the command that the rule asks for.
//! - No test sleeps. Wait for a visible state with [`wait_for`], with
//!   [`wait_up_to`] where the rule gives a time, or with one of the methods
//!   below that wait. [`never_within`] is only for a rule that says that
//!   something does not come, after a state that shows that the action is over.
//! - Each test has its own processes. None outlives it, and it sees no process of
//!   the host. `.config/nextest.toml` sets this up, so run the tests only with
//!   `cargo nextest run`.
//!
//! # The world
//!
//! | Call                              | The host                                          |
//! | --------------------------------- | ------------------------------------------------- |
//! | `World::new()`                    | the service runs                                  |
//! | `World::without_service()`        | the unit exists, and the service does not run     |
//! | `World::before_setup()`           | nothing of the program exists but the program     |
//!
//! It has the agent `claude`, the terminal `lark`, the desktop `roost`, the
//! editor `quill`, a login shell, and no `config.toml`. Each fake is a normal
//! profile in the configuration folder with a small program behind it, so a test
//! changes a profile as a user does. The proofs are in `tests/fakes/`.
//!
//! # Each mechanic with one example
//!
//! A command of the user, with and without a terminal. With no terminal, a
//! soldier opens in a tab of `lark`:
//!
//! ```ignore
//! let _ = world.user_in(&shop.dir, &["open"]).ok().says("captain-shop");
//! let _ = world.command(&["list"]).env("NO_COLOR", "1").run().ok();
//! let mut run = world.command(&["run", "--yes"]).start(); // goes on in the background
//! let terminal = world.in_terminal(&["agents-army", "run"]);
//! terminal.shows("push-login").keys("y\r");
//! assert_eq!(terminal.wait_for_the_end(), 0);
//! ```
//!
//! The dashboard is such a program in a terminal. `screen`, `lines`, `raw`,
//! `has_color`, `title`, and `bells` read it, and `keys`, `paste`, and `focus`
//! are the user. [`World::in_terminal_with`] takes a folder, a [`Size`], and
//! variables:
//!
//! ```ignore
//! let inbox = world.in_terminal_with(&["agents-army", "inbox"], &shop.dir, size, &[]);
//! inbox.shows("Which login method?").keys("a1\r");
//! ```
//!
//! A configuration, and a project with a worktree and an origin:
//!
//! ```ignore
//! world.configure("[run]\njobs = 2\n");
//! let shop = world.project("shop");       // ~/Projects/shop on `main`
//! let login = shop.worktree("login");     // ~/Projects/shop@login
//! shop.commit_in(&login, "justfile", "test:\n");
//! ```
//!
//! The files below a folder, before and after an action. [`World::snapshot`] fails
//! where no folder is, and [`World::snapshot_if_any`] gives `None` there:
//!
//! ```ignore
//! let before = world.snapshot("~");
//! let _ = world.user(&["setup"]).refused();
//! assert_eq!(world.snapshot("~"), before);
//! ```
//!
//! A soldier that the user opens, and one that a soldier opens. Both calls end
//! when the soldier is idle:
//!
//! ```ignore
//! let captain = world.open("captain-shop", "captain", &shop.dir);
//! let worker = world.open_under(&captain, "worker-login", "worker", &login);
//! ```
//!
//! An agent does what the test says. Its commands run with its own environment
//! and folder. A turn that a message starts ends at once, except after
//! [`Agent::long_turns`]:
//!
//! ```ignore
//! let id = worker.ask("Which way?");       // such as `d1`
//! let id = worker.send_script("push", &["push", "origin"]); // such as `s2`
//! worker.start_turn("Go on.");            // the user writes, and the turn runs
//! assert_eq!(worker.edit_file(&file, "text"), None); // or the reason of a refusal
//! worker.says_to_the_user("The form is ready.");
//! worker.end_turn();
//! worker.on_next_message(&["message", "captain-shop", "done: it works"]);
//! let _ = captain.wait_for_message("done: it works");
//! worker.wait_for_the_user(Wait::Permission); // `y` in its tab ends the wait
//! ```
//!
//! The agent has words of its own for the kinds of a wait, and only its profile
//! maps them. [`AgentProfile::without`] with `waits` leaves this map out.
//!
//! The profile gives a text of the program the same author as a text of the user.
//! The summary of a shortened context has this author too, and the profile names
//! the field that marks it in `conversation.skip`.
//!
//! After a restart, a soldier has another process, so take its agent again with
//! [`World::agent`]. `context`, `messages`, and `rules` show what an agent knows,
//! and `argv`, `env`, and `dir` how it started. `kill`, `end`, and `compact` do
//! what their names say.
//!
//! The host has `claude`, and no `agents.list`. Another agent, one with fewer
//! abilities, gets its profile and an entry, and the list then holds `claude`
//! first. An entry can also start an agent through a tool, and an agent with no
//! entry starts only by hand:
//!
//! ```ignore
//! world.install_agent(&AgentProfile::new("pi").way(Way::Event).without("resume"));
//! world.enable_agent("pi-safe", &["cage", "--", "pi"], "pi");
//! world.disable_agent("pi");
//! world.install_disabled_agent(&AgentProfile::new("heron"));
//! world.configure("[agents]\ndefault = \"pi-safe\"\n"); // the entries stay
//! ```
//!
//! An agent that does not start:
//!
//! ```ignore
//! world.program_fails("claude", "Please log in");
//! world.program_works("claude");
//! ```
//!
//! An agent that the user starts by hand, in `lark` or in a terminal that no
//! profile knows:
//!
//! ```ignore
//! let tab = world.in_lark(&shop.dir, &["claude"]);
//! let agent = world.agent_on(tab.main());
//! let name = world.unknown_soldier(&shop.dir);
//! let other = world.agent_on(&world.in_terminal(&["claude"]));
//! ```
//!
//! The sessions, the tabs, and the desktops. The program uses `roost` only with
//! `places.desktop = "roost"`. Its desktops are `1` to `9`, and the user starts in
//! a browser on `1`:
//!
//! ```ignore
//! let tab = world.terminal.tab_of("captain-shop");
//! let titles = world.terminal.titles_beside("captain-shop"); // in their order
//! assert_eq!(world.desktop.desktop_of(&tab.desktop_window).as_deref(), Some("3"));
//! assert_eq!(world.desktop.focus(), BROWSER);
//! tab.close();                            // the user closes it
//! world.write_terminal_profile(&["list", "open"]); // a terminal that can do less
//! ```
//!
//! A shell that completes. `bash` is there from the start, and `zsh` and `fish`
//! come with [`World::install_host_tool`]:
//!
//! ```ignore
//! let shell = world.in_terminal(&["bash", "--norc"]);
//! shell.keys("source <(agents-army completion bash)\r");
//! shell.keys("agents-army focus worker-l\t");
//! ```
//!
//! A command of a script. [`World::install_command`] waits for the test, and
//! [`World::install_command_that_ends`] ends at once:
//!
//! ```ignore
//! world.install_command("push");
//! let push = world.running_command("push");
//! push.print("half done\n");
//! let answer = push.ask("Name: ", false);  // the user types it in the terminal
//! assert_eq!(push.read_stdin(), "a secret");
//! push.end(1);
//! assert_eq!(world.command_starts("push").len(), 1);
//! ```
//!
//! The editor of the user, which stays open until the user closes it:
//!
//! ```ignore
//! let editor = world.editor();
//! editor.save(&editor.read().replace("## Notes", "## Notes\n\nTake the second."));
//! editor.close();
//! ```
//!
//! [`World::editor`] never gives an editor that got no file, such as the one in
//! the first tab of a session. [`World::empty_editor`] gives that one.
//!
//! What the program shows:
//!
//! ```ignore
//! world.wait_for_soldier("worker-login", "state", "idle");
//! let item = world.wait_for_item("decision", Some("worker-login"));
//! ```
//!
//! A sandbox, which really closes the state, the sockets, and the keys. The agent
//! `caged` is `claude` inside it:
//!
//! ```ignore
//! world.install_cage(&["--no-network"]);
//! world.configure("[agents]\ndefault = \"caged\"\n");
//! ```
//!
//! The service, its supervisor, `systemctl`, and the host:
//!
//! ```ignore
//! world.service.crash();                  // the supervisor starts it again
//! world.service.stop();
//! world.start_service();
//! world.restart_the_host();               // every process ends, and the boot id and the start time change
//! let calls = world.systemctl_calls();     // the words of each run, such as `--user enable`
//! world.service.does_not_stop("agents-army.service", "Job canceled."); // `systemctl` fails from now on
//! ```
//!
//! The program as a file of its own, which the user replaces, as an update does:
//!
//! ```ignore
//! let mut world = World::before_setup();
//! world.put_the_program_at("~/.local/bin/agents-army", true);
//! let _ = world.user(&["setup", "--yes"]);
//! world.install_a_new_version();          // another content, and the same behavior
//! ```
//!
//! The notifications of the desktop. Start them before the service:
//!
//! ```ignore
//! let world = World::without_service();
//! let desktop = world.notifications();
//! world.start_service();
//! desktop.press(desktop.shown()[0].id, "open");
//! ```
//!
//! The packages of the scripts in Python, with the real `uv`, ruff, mypy, and
//! pytest and no network. The filter in `.config/nextest.toml` gives these tools
//! to the modules `script_files`, `scripts`, `prompts`, `packages`, `setup`, and
//! `doctor`, so add another module there:
//!
//! ```ignore
//! let packages = world.install_python_scripts();
//! packages.add_wheel("helper", "1.0.0", &["raw==1.0.0"], "BLUE = 'blue'\n");
//! packages.add_source_only("raw", "1.0.0", &mark); // a build creates the file `mark`
//! let environment = &world.package_environments()[0];
//! set_last_use(environment, Duration::from_hours(31 * 24));
//! ```
//!
//! # What no mechanic does
//!
//! The clock is the one of the host. A rule about days works only where a file
//! of its contract holds the time, as for a package environment. No second
//! version of the program exists, so no test covers a command of another version
//! than the service. A file in the form of a contract stands for what another
//! version left: a number in `form`, or a line in `created-files`. After [`World::restart_the_host`], the boot id and `btime`
//! of `/proc/stat` tell the new start. `/proc/uptime` and the clock since the
//! start stay the ones of the host.

// Each test binary uses another part of this folder.
#![allow(dead_code, unused_imports)]
// These functions belong to tests, but clippy knows only a function with `#[test]`.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
#![allow(clippy::significant_drop_tightening, clippy::similar_names)]

mod agent;
mod desktop;
mod notifications;
mod output;
mod packages;
mod process;
mod programs;
mod project;
mod protocol;
mod pty;
mod server;
mod service;
mod terminal;
mod wait;
mod world;

pub use agent::{Agent, AgentProfile, Background, Entry, Way};
pub use desktop::{BROWSER, Desktop};
pub use notifications::{Notification, Notifications};
pub use output::Output;
pub use packages::{PYTHON, Packages, set_last_use};
pub use process::{Process, family, ignored_signals, is_running, processes, signal};
pub use programs::{CommandRun, Editor, TypedAnswer};
pub use project::Project;
pub use protocol::{Doing, Wait};
pub use pty::{Pty, Size, WIDE};
pub use service::Service;
pub use terminal::{Tab, Terminal};
pub use wait::{SOON, look_until, never_within, wait_for, wait_up_to};
pub use world::{BRIEF, HeldOpening, Snapshot, UserCommand, UserRun, World, marked};
