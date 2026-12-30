//! The fake agent against the contract of an agent profile.

use std::fs::{self, OpenOptions};
use std::io::Write as _;

use serde_json::{Value, json};

use crate::support::{Agent, AgentProfile, Doing, Pty, Wait, Way, World, wait_for};

/// Put a script in the place of the program. It keeps each event, and answers
/// the event `$1` with the file `~/answer-$1`.
fn record_events(world: &World) {
    world.install_shell_program(
        "agents-army",
        "[ \"$1\" = event ] || { echo \"ran $*\"; cat; exit 3; }\n\
         { printf '%s ' \"$2\"; cat; echo; } >> ~/events\n\
         if [ -f ~/answer-\"$2\" ]; then cat ~/answer-\"$2\"; rm ~/answer-\"$2\"; fi\n",
    );
    world.write("~/events", "");
}

fn events(world: &World) -> Vec<(String, Value)> {
    world
        .read("~/events")
        .lines()
        .filter_map(|line| {
            let (event, stdin) = line.split_once(' ')?;
            Some((event.to_owned(), serde_json::from_str(stdin).ok()?))
        })
        .collect()
}

fn event_names(world: &World) -> Vec<String> {
    events(world).into_iter().map(|(event, _)| event).collect()
}

/// Start an agent as the `start` of its profile says.
fn start(world: &World, message: &str) -> (Pty, Agent) {
    let argv = [
        "claude",
        "--name=worker-a",
        "--rules=Be kind.",
        "--",
        message,
    ];
    let terminal = world.in_terminal(&argv);
    let agent = world.agent_on(&terminal);
    (terminal, agent)
}

fn queue(world: &World, agent: &Agent, text: &str) {
    let words = ["claude", "queue", &agent.conversation(), text];
    assert_eq!(world.in_terminal(&words).wait_for_the_end(), 0);
}

#[test]
fn the_profile_is_toml_with_each_field_of_the_contract() {
    let profile: toml::Table = AgentProfile::new("robin")
        .way(Way::EventOrTerminal)
        .without("compacted")
        .toml()
        .parse()
        .unwrap();

    // A profile holds only arguments, and the entry holds the command.
    assert_eq!(profile["start"][0].as_str(), Some("--name={name}"));
    assert_eq!(profile["process"][0].as_str(), Some("robin"));
    assert_eq!(profile["version"]["args"][0].as_str(), Some("--version"));
    assert_eq!(profile["message"]["when_idle"].as_str(), Some("terminal"));
    assert_eq!(profile["events"]["turn_ended"].as_str(), Some("on_stop"));
    assert!(profile["events"].get("compacted").is_none());
    assert_eq!(profile["fields"]["wait"].as_str(), Some("reason"));
    assert_eq!(profile["waits"]["menu"][0].as_str(), Some("choice"));
    assert_eq!(profile["cannot"][0].as_str(), Some("compacted"));
    assert_eq!(profile["conversation"]["skip"][0].as_str(), Some("summary"));

    // `cannot` holds names of fields and events only.
    let less = AgentProfile::new("wren")
        .without("conversation")
        .without("tool")
        .toml();
    let less: toml::Table = less.parse().unwrap();
    assert_eq!(less["cannot"][0].as_str(), Some("conversation.files"));
    assert!(less.get("conversation").is_none() && less.get("tools").is_none());
    assert!(less["fields"].get("tool").is_none());
    let settings: Value =
        serde_json::from_str(profile["settings"]["text"].as_str().unwrap()).unwrap();
    assert_eq!(settings["on_stop"], "agents-army event turn_ended");
}

#[test]
fn the_first_message_and_the_rules_are_in_the_context() {
    let world = World::before_setup();
    record_events(&world);
    let (_terminal, agent) = start(&world, "--resume old\n\nDo it.");
    agent.wait_until_idle();

    assert_eq!(agent.rules(), "Be kind.");
    assert_eq!(agent.first_message(), "--resume old\n\nDo it.");
    assert_eq!(agent.session(), Some("worker-a"));
    wait_for("three events", || {
        (event_names(&world).len() == 3).then_some(())
    });
    assert_eq!(event_names(&world), ["started", "prompt", "turn_ended"]);
    let id = &events(&world)[2].1["session_id"];
    assert_eq!(*id, json!(agent.conversation()));
}

#[test]
fn a_queued_message_starts_a_turn_or_joins_the_one_that_runs() {
    let world = World::before_setup();
    record_events(&world);
    let (_terminal, agent) = start(&world, "one");
    agent.wait_until_idle();

    queue(&world, &agent, "two");
    let _ = agent.wait_for_message("two");
    wait_for("second turn", || (agent.turns() == 2).then_some(()));

    agent.start_turn("a hard problem");
    queue(&world, &agent, "three");
    let _ = agent.wait_for_message("three");
    assert_eq!((agent.doing(), agent.turns()), (Doing::Working, 2));
    agent.end_turn();
    assert_eq!((agent.doing(), agent.turns()), (Doing::Idle, 3));
}

#[test]
fn an_agent_reads_the_message_of_a_notice() {
    let world = World::new();
    world.install_shell_program(
        "agents-army",
        "[ \"$1 $2\" = 'message show' ] || exit 0\n\
         [ \"$3\" != m9 ] || exit 1\necho \"[message $3 from user]\"\necho '> It rains.'\n",
    );
    let notice = |id: &str| {
        format!(
            "[message {id} from user, not shown yet]\n\
             Read it with `agents-army message show {id}`."
        )
    };
    let (_terminal, agent) = start(&world, &notice("m1"));
    assert_eq!(agent.first_message(), "[message m1 from user]\n> It rains.");
    assert_eq!(agent.notices(), [notice("m1")]);
    // Two notices can come as one text, and a message can be refused.
    let two = [notice("m2"), notice("m9"), notice("m3")].join("\n");
    queue(&world, &agent, &two);
    let _ = agent.wait_for_message("[message m3 from user]");
    assert_eq!(agent.messages().len(), 3);
    assert_eq!(agent.notices().len(), 2);

    // A text that only looks like one is a text, and so is one of the user.
    queue(
        &world,
        &agent,
        "[message m4 from user, not shown yet]\n> Read it.",
    );
    let _ = agent.wait_for_message("> Read it.");
    agent.start_turn(&notice("m5"));
    agent.end_turn();
    agent.leaves_notices(true);
    queue(&world, &agent, &notice("m6"));
    wait_for("third notice", || {
        (agent.notices().len() == 3).then_some(())
    });
    agent.wait_until_idle();
    assert_eq!(agent.messages().len(), 4);

    world.leaves_notices_from_the_start("claude");
    let (_terminal, agent) = start(&world, &notice("m7"));
    agent.wait_until_idle();
    assert_eq!(agent.notices(), [notice("m7")]);
    assert!(agent.messages().is_empty());
}

#[test]
fn the_answer_to_an_event_brings_a_message() {
    let world = World::before_setup();
    record_events(&world);
    let (_terminal, agent) = start(&world, "one");
    agent.wait_until_idle();

    world.write(
        "~/answer-turn_ended",
        r#"{ "continue": true, "context": "go on" }"#,
    );
    agent.start_turn("work");
    agent.end_turn();
    assert_eq!(agent.messages(), ["one", "go on"]);
    assert_eq!(agent.turns(), 3);

    world.write("~/answer-compacted", r#"{ "context": "the story" }"#);
    agent.compact();
    assert_eq!(agent.messages(), ["the story"]);
    let file = format!("~/.claude/sessions/{}.jsonl", agent.conversation());
    let file = world.read(&file);
    let mut lines = file
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let summary = lines.find(|line| line["summary"] == true).unwrap();
    assert_eq!(summary["role"], "user");
}

#[test]
fn a_denied_tool_changes_no_file() {
    let world = World::before_setup();
    record_events(&world);
    let (_terminal, agent) = start(&world, "one");
    let file = world.path("~/notes.md");
    world.write("~/notes.md", "old");

    world.write(
        "~/answer-tool",
        r#"{ "allow": false, "reason": "start a \"worker\"" }"#,
    );
    let refusal = agent.edit_file(&file, "new");
    assert_eq!(refusal.as_deref(), Some("start a \"worker\""));
    assert_eq!(world.read("~/notes.md"), "old");
    let (_, stdin) = events(&world).pop().unwrap();
    assert_eq!(stdin["tool_name"], "write_file");
    assert_eq!(stdin["input"]["path"], json!(file));

    assert_eq!(agent.edit_file(&file, "new"), None);
    assert_eq!(world.read("~/notes.md"), "new");
}

#[test]
fn typed_text_stays_in_the_input_line_until_enter() {
    let world = World::before_setup();
    let (terminal, agent) = start(&world, "one");
    agent.wait_until_idle();

    terminal.keys("please also check");
    terminal.shows("> please also check");
    assert_eq!(agent.context().len(), 2);
    terminal.keys("\r");
    wait_for("text of the user", || {
        agent
            .context()
            .into_iter()
            .find(|entry| entry.role == "user")
    });
    terminal.hides("please also check");

    terminal.paste("two\nlines");
    wait_for("paste as one text", || {
        agent
            .context()
            .into_iter()
            .find(|entry| entry.text == "two\nlines")
    });
}

#[test]
fn a_prompt_takes_the_keys_and_holds_each_message() {
    let world = World::before_setup();
    record_events(&world);
    let (terminal, agent) = start(&world, "one");
    agent.wait_until_idle();

    agent.wait_for_the_user(Wait::Permission);
    terminal.shows("[y/n]");
    let (name, event) = events(&world).pop().unwrap();
    assert_eq!(name, "needs_user");
    assert_eq!(event["reason"], "tool_approval");
    queue(&world, &agent, "later");
    assert_eq!(agent.messages(), ["one"]);

    // A message that a terminal types at this moment answers the prompt.
    terminal.paste("a message");
    let _ = agent.wait_for_message("later");
    assert!(agent.context().iter().any(|entry| entry.role == "answer"));
    assert!(
        !agent
            .context()
            .iter()
            .any(|entry| entry.text == "a message")
    );
}

#[test]
fn a_resumed_agent_continues_its_conversation() {
    let world = World::before_setup();
    let (_terminal, agent) = start(&world, "remember blue");
    agent.wait_until_idle();
    let conversation = agent.conversation();
    agent.kill();

    let resume = format!("--resume={conversation}");
    let terminal = world.in_terminal(&["claude", &resume, "--rules=New rules."]);
    let again = world.agent_on(&terminal);
    again.wait_until_idle();
    assert_eq!(again.conversation(), conversation);
    assert_eq!(again.first_message(), "remember blue");
    assert_eq!(again.rules(), "New rules.");

    let terminal = world.in_terminal(&["claude", "--resume=unknown"]);
    assert_eq!(terminal.wait_for_the_end(), 1);
}

#[test]
fn a_command_runs_with_the_environment_and_in_the_folder_of_the_agent() {
    let world = World::before_setup();
    record_events(&world);
    let dir = world.project("shop").dir;
    let terminal = world.in_terminal_with(&["claude"], &dir, (24, 80), &[("MARK", "here")]);
    let agent = world.agent_on(&terminal);

    let output = agent
        .run_with_stdin(&["task", "report"], "text")
        .ends_with(3);
    assert_eq!(output.stdout, "ran task report\ntext");
    let output = agent.run_program(&["bash", "-c", "echo $MARK; pwd"]).ok();
    assert_eq!(output.stdout, format!("here\n{}\n", dir.display()));

    agent.on_next_message(&["message", "captain", "done: all"]);
    queue(&world, &agent, "report");
    wait_for("command of the turn", || {
        agent
            .context()
            .into_iter()
            .find(|entry| entry.text.starts_with("agents-army message captain"))
    });
}

#[test]
fn an_agent_fails_as_the_test_says_and_works_again() {
    let world = World::before_setup();
    world.program_fails("claude", "Please log in");
    let terminal = world.in_terminal(&["claude"]);
    assert_eq!(terminal.wait_for_the_end(), 1);
    terminal.shows("Please log in");

    world.program_works("claude");
    world.long_turns_from_the_start("claude");
    let (_terminal, agent) = start(&world, "one");
    agent.wait_until(Doing::Working);
    agent.end();
    assert!(world.agents().is_empty());
}

#[test]
fn an_inner_agent_ends_after_its_turn() {
    let world = World::before_setup();
    record_events(&world);
    let (_terminal, agent) = start(&world, "one");
    agent.start_turn("ask another one");
    let _ = agent
        .run_program(&["claude", "--once", "--", "a small question"])
        .ok();

    assert_eq!(agent.doing(), Doing::Working);
    let (event, stdin) = events(&world).pop().unwrap();
    assert_eq!(event, "ended");
    assert_ne!(stdin["session_id"], json!(agent.conversation()));
}

#[test]
fn an_agent_notifies_unless_its_profile_says_no() {
    let world = World::before_setup();
    let (_terminal, loud) = start(&world, "one");
    wait_for("notification", || (loud.notifications() == 1).then_some(()));

    let terminal = world.in_terminal(&["claude", "--no-notifications", "--", "one"]);
    let quiet = world.agent_on(&terminal);
    wait_for("end of the turn", || (quiet.turns() == 1).then_some(()));
    quiet.start_turn("two");
    quiet.end_turn();
    assert_eq!(quiet.notifications(), 0);
}

#[test]
fn the_profile_tells_who_wrote_an_entry_of_the_conversation() {
    let world = World::before_setup();
    let profile = AgentProfile::new("claude").tokens_in_two_fields();
    world.install_agent(&profile);
    let (_terminal, agent) = start(&world, "one");
    agent.wait_until_idle();
    agent.start_turn("The word is heron.");
    agent.says_to_the_user("The form is ready.");
    agent.says_in_parts(&["The button ", "is next."]);
    agent.set_context_tokens(1000);
    agent.end_turn();
    let context = agent.context();
    let texts: Vec<&str> = context
        .iter()
        .filter(|entry| entry.role == "agent")
        .map(|entry| entry.text.as_str())
        .collect();
    assert_eq!(texts, ["The form is ready.", "The button is next."]);

    // Read the file only through the fields of the profile.
    let profile: toml::Table = profile.toml().parse().unwrap();
    let fields = &profile["conversation"];
    let field_of = |field: &str| fields[field].as_str().unwrap();
    let file = field_of("files").replace("{conversation}", &agent.conversation());
    let file = world.read(&file);
    let lines: Vec<Value> = file
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let written_by = |who: &str| -> Vec<&Value> {
        let names = fields[who].as_array().unwrap();
        lines
            .iter()
            .filter(|line| {
                names
                    .iter()
                    .any(|name| line[field_of("author")].as_str() == name.as_str())
            })
            .map(|line| &line[field_of("text")])
            .collect()
    };
    // The first text came from the program, and the profile does not tell so.
    assert_eq!(
        written_by("user"),
        [&json!("one"), &json!("The word is heron.")]
    );
    let of_the_agent = written_by("agent");
    assert_eq!(*of_the_agent[0], "The form is ready.");
    assert_eq!(of_the_agent[1][1]["text"], "is next.");

    let usage = lines.iter().find(|line| line["usage"].is_object()).unwrap();
    let sum: u64 = fields["context_tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| {
            let place = format!("/{}", field.as_str().unwrap().replace('.', "/"));
            usage.pointer(&place).unwrap().as_u64().unwrap()
        })
        .sum();
    assert_eq!(sum, 1000);

    let less = AgentProfile::new("robin").without("conversation.author");
    let less: toml::Table = less.toml().parse().unwrap();
    for field in ["author", "user", "agent", "text"] {
        assert!(less["conversation"].get(field).is_none(), "{field}");
    }
}

#[test]
fn an_agent_runs_from_another_path_and_as_a_script() {
    let world = World::new();
    let shop = world.project("shop");
    let version = world.install_agent_at("claude", "~/versions/2.1.4");
    let script = world.install_agent_script("claude", "~/tools/start.js");
    for (place, runs) in [
        (&version, vec![version.display().to_string()]),
        (
            &script,
            vec!["node".to_owned(), script.display().to_string()],
        ),
    ] {
        let place = place.display().to_string();
        let agent = world.agent_on(world.in_lark(&shop.dir, &[&place]).main());
        agent.wait_until_idle();
        assert_eq!(agent.program(), "claude");
        let line = std::fs::read_to_string(format!("/proc/{}/cmdline", agent.pid())).unwrap();
        assert_eq!(
            line.trim_end_matches('\0').split('\0').collect::<Vec<_>>(),
            runs
        );
        agent.start_turn("Hello.");
        agent.end_turn();
        assert_eq!(world.agents().len(), 1);
        agent.end();
    }
}

#[test]
fn an_edit_holds_the_fields_that_the_test_gives() {
    let world = World::new();
    record_events(&world);
    let (_terminal, agent) = start(&world, "Do it.");
    let first = world.path("~/first.txt");
    let second = world.path("~/second.txt");
    let fields = [("target", first.as_path()), ("path", second.as_path())];
    assert_eq!(agent.edit_file_of(&fields, "new"), None);
    let input = events(&world)
        .into_iter()
        .rfind(|(event, _)| event == "tool")
        .map(|(_, fields)| fields["input"].clone())
        .unwrap();
    assert_eq!(input["target"], first.display().to_string());
    assert_eq!(input["path"], second.display().to_string());
    assert_eq!(world.read("~/first.txt"), "new");
    assert!(!second.exists());
}

#[test]
fn the_configuration_keeps_the_entries_of_the_agents() {
    let world = World::before_setup();
    let file = "~/.config/agents-army/config.toml";
    assert!(!world.path(file).exists());
    // With one agent, the text of the test is the whole file.
    world.configure("[run]\njobs = 2\n");
    assert_eq!(world.read(file), "[run]\njobs = 2\n");

    let entries = || -> Vec<(String, String)> {
        let table: toml::Table = world.read(file).parse().unwrap();
        let list = table["agents"]["list"].as_array().unwrap();
        list.iter()
            .map(|entry| ["id", "profile"].map(|field| entry[field].as_str().unwrap().to_owned()))
            .map(Into::into)
            .collect()
    };
    let of = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        let pairs = pairs.iter();
        pairs
            .map(|(id, profile)| ((*id).to_owned(), (*profile).to_owned()))
            .collect()
    };
    world.install_agent(&AgentProfile::new("robin"));
    world.enable_agent("safe", &["cage", "--", "robin"], "robin");
    let all = of(&[("claude", "claude"), ("robin", "robin"), ("safe", "robin")]);
    assert_eq!(entries(), all);
    assert!(world.read(file).starts_with("[run]\njobs = 2\n"));

    world.configure("[agents]\ndefault = \"safe\"\n");
    assert_eq!(entries(), all);
    world.disable_agent("robin");
    world.install_disabled_agent(&AgentProfile::new("heron"));
    assert_eq!(entries(), of(&[("claude", "claude"), ("safe", "robin")]));

    // The file shows the default again, also with no text of the test.
    let world = World::before_setup();
    world.enable_agent("safe", &["claude"], "claude");
    assert!(world.read(file).contains("safe"));
    world.disable_agent("safe");
    assert_eq!(world.read(file), "");
}

/// The agent waits in the background, and the end of the command starts a turn
/// with its output. No event tells the start of that turn.
#[test]
fn a_command_in_the_background_wakes_the_agent_up() {
    let world = World::new();
    record_events(&world);
    world.install_command("agents-army-wait");
    let script = world.read("~/../bin/agents-army");
    let (first, rest) = script.split_once('\n').unwrap();
    let wait = "[ \"$1 $2\" = \"message wait\" ] && exec agents-army-wait \"$@\"";
    world.install_shell_program("agents-army", &format!("{wait}\n{rest}"));
    assert!(first.starts_with("#!"), "{first}");
    world.install_agent(&AgentProfile::new("robin").way(Way::EventOrWait));
    let terminal = world.in_terminal(&["robin", "--", "Start."]);
    let agent = world.agent_on(&terminal);
    let _ = agent.wait_until_idle();
    // One command after the start, and one after the turn.
    let command = wait_for("second waiting command", || {
        world.command_starts("agents-army-wait").into_iter().nth(1)
    });
    assert_eq!(command.argv()[1..], ["message", "wait", "--exit-code", "7"]);
    let turns = agent.turns();
    command.print("The bell rings.\n");
    command.end(7);
    let _ = agent.wait_for_message("The bell rings.");
    wait_for("end of the turn", || {
        (agent.turns() == turns + 1).then_some(())
    });
    let prompts = event_names(&world);
    let prompts = prompts.iter().filter(|name| *name == "prompt");
    assert_eq!(prompts.count(), 1);

    // Another exit code starts no turn.
    let command = wait_for("third waiting command", || {
        world.command_starts("agents-army-wait").into_iter().nth(2)
    });
    command.print("Nothing.\n");
    command.end(0);
    crate::support::never_within(std::time::Duration::from_millis(500), "a turn", || {
        (agent.turns() != turns + 1).then_some(())
    });
}

#[test]
fn a_plugin_gives_each_text_and_can_end_a_turn() {
    let world = World::before_setup();
    // The command prints each line of the pipe, and records the ids.
    world.install_shell_program(
        "agents-army",
        "case \"$1 $2\" in\n'message wait') exec cat \"$HOME/lines\" ;;\n\
         'message taken') echo \"$3\" >> \"$HOME/taken\" ;;\n\
         'event interrupted') echo stop >> \"$HOME/taken\" ;;\nesac\n",
    );
    let lines = world.path("~/lines");
    let mode = rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR;
    let kind = rustix::fs::FileType::Fifo;
    rustix::fs::mknodat(rustix::fs::CWD, &lines, kind, mode, 0).unwrap();
    // A pipe that is open for both directions never ends for its reader.
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lines)
        .unwrap();
    let mut give = |id: &str, as_user: bool, cut: bool, text: &str| {
        let line = json!({
            "id": id, "as_user": as_user, "cut": cut, "text": text,
            "first_line": format!("[message {id} from user]"),
        });
        writeln!(pipe, "{line}").unwrap();
    };
    world.install_agent(
        &AgentProfile::new("claude")
            .way(Way::Plugin)
            .with_stops(false),
    );
    let (_terminal, agent) = start(&world, "one");
    agent.wait_until_idle();
    give("m1", true, false, "yes");
    wait_for("words of the user", || {
        (agent.words_of_the_user() == ["yes"]).then_some(())
    });
    wait_for("second turn", || (agent.turns() == 2).then_some(()));

    agent.long_turns(true);
    agent.start_turn("a hard problem");
    give("m2", false, false, "[message m2 from general]\n> two");
    let _ = agent.wait_for_message("> two");
    assert_eq!((agent.doing(), agent.turns()), (Doing::Working, 2));

    // The order that cuts comes first, and then what the agent did not get.
    agent.holds_texts(true);
    give("m3", true, false, "blue");
    wait_for("third line", || {
        (agent.plugin_lines().len() == 3).then_some(())
    });
    give("m4", true, true, "[message m4 from user]\n> green");
    wait_for("both texts", || {
        let words = agent.words_of_the_user();
        words[2..]
            .iter()
            .eq([
                "[message m4 from user]\n> green",
                "[message m3 from user]\n> blue",
            ])
            .then_some(())
    });
    assert_eq!((agent.doing(), agent.turns()), (Doing::Working, 3));
    let taken = || fs::read_to_string(world.path("~/taken")).unwrap();
    wait_for("each id", || {
        (taken() == "m1\nm2\nstop\nm4\nm3\n").then_some(())
    });
    agent.stop_plugin();
    give("m5", true, false, "late");
    agent.end_turn();
    assert_eq!(agent.plugin_lines().len(), 4);
}
