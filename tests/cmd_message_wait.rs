//! The command `message wait` of the real binary, which wakes an idle agent.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::time::{Duration, Instant};

use rustix::process::Signal;
use serde_json::Value;
use support::{Agent, AgentProfile, Background, World, never_within, signal, wait_for, wait_up_to};

/// The time in which a command that must go on has to do so.
const A_MOMENT: Duration = Duration::from_millis(500);

/// The ten seconds that a command has to print a text, and the time to see its end. This
/// limit finds a program that gives the command two times ten seconds.
const TO_PRINT: Duration = Duration::from_secs(19);

const NOTE: &str = "`one` runs `agents-army message list`";

/// A world with the idle soldier `one`. Its agent wakes up when a command in the
/// background ends.
#[track_caller]
fn world_with_one() -> (World, Agent) {
    world_with(str::to_owned)
}

/// As [`world_with_one`], with a change of the agent profile.
#[track_caller]
fn world_with(change: impl Fn(&str) -> String) -> (World, Agent) {
    let world = World::new();
    let robin = AgentProfile::new("robin").way(support::Way::Event);
    world.install_agent(&robin);
    // The test itself starts each command, so the settings of the agent start none.
    let own = "way = \"event\"\n";
    let wanted = format!("{own}when_idle = \"wait\"\n");
    let profile = robin.toml();
    assert!(profile.contains(own), "{profile}");
    let place = "~/.config/agents-army/agents/robin.toml";
    world.write(place, &change(&profile.replace(own, &wanted)));
    let shop = world.project("shop");
    let words = ["open", "worker", "--new", "--name=one", "--agent=robin"];
    let _ = world.user_in(&shop.dir, &words).ok();
    world.wait_for_soldier("one", "state", "idle");
    let agent = world.agent("one");
    (world, agent)
}

/// The processes of `message wait` in the world.
fn waits(agent: &Agent) -> Vec<i32> {
    let family = support::family(agent.pid()).into_iter();
    let own = family.filter(|one| {
        one.argv.iter().any(|word| word == "wait") && one.argv[0].ends_with("agents-army")
    });
    own.map(|one| one.pid).collect()
}

/// Start the command as the agent does at the end of its turn, and look until the
/// service knows it. Then a message needs no note.
///
/// A process does not show whether the service confirmed its call. But the service ends
/// each command of a soldier that is not the newest one, so after the end of one of two,
/// it knows the other one.
#[track_caller]
fn start(agent: &Agent) -> Background {
    let words = ["message", "wait", "--exit-code", "2"];
    let [one, other] = [agent.start(&words, ""), agent.start(&words, "")];
    let ends = wait_for("end of the earlier command", || {
        [&one, &other].iter().position(|wait| wait.ended())
    });
    let (ended, wait) = if ends == 0 {
        (one, other)
    } else {
        (other, one)
    };
    assert_eq!(ended.wait().ok().stdout, "");
    wait
}

/// Whether a process waits for something, and holds a socket.
fn is_asleep(pid: i32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let sleeps = stat
        .rsplit_once(')')
        .is_some_and(|(_, rest)| rest.starts_with(" S"));
    let files = std::fs::read_dir(format!("/proc/{pid}/fd")).into_iter();
    let mut files = files.flatten().flatten();
    let has_a_socket = files.any(|file| {
        let number = file.file_name();
        let is_own = !["0", "1", "2"].contains(&number.to_str().unwrap_or_default());
        let place = std::fs::read_link(file.path()).unwrap_or_default();
        is_own && place.to_string_lossy().starts_with("socket:")
    });
    sleeps && has_a_socket
}

/// A profile whose agent ignores the answer at the end of its turn.
fn with_no_text_at_the_end(profile: &str) -> String {
    let lines = profile.lines();
    let own: Vec<&str> = lines
        .filter(|line| !line.starts_with("turn_ended = '"))
        .collect();
    assert_eq!(own.len() + 1, profile.lines().count(), "{profile}");
    own.join("\n")
}

#[track_caller]
fn messages(world: &World) -> Vec<Value> {
    let list = world.user(&["message", "list", "--json"]).ok().json();
    list["messages"].as_array().unwrap().clone()
}

#[track_caller]
fn delivered(world: &World) -> Vec<bool> {
    let all = messages(world);
    let own = all.iter().map(|one| one["delivered"].as_bool().unwrap());
    own.collect()
}

/// How often the agent got this text from the program.
fn count(agent: &Agent, text: &str) -> usize {
    let own = agent.context().into_iter();
    let own = own.filter(|entry| entry.role == "message");
    own.map(|entry| entry.text.matches(text).count()).sum()
}

#[track_caller]
fn go_on(agent: &Agent, number: usize) {
    never_within(A_MOMENT, "the end of the command", || {
        (waits(agent).len() != number).then_some(())
    });
}

// VERIFIES program:files-follow-the-xdg-folders
#[test]
fn the_command_needs_no_folder_of_the_sockets() {
    let (world, agent) = world_with_one();
    let words = ["env", "-u", "XDG_RUNTIME_DIR", "agents-army"];
    let wait = [&words[..], &["message", "wait", "--exit-code", "2"]].concat();
    let wait = agent.start_program(&wait);
    wait_for("start of the command", || {
        waits(&agent).into_iter().find(|pid| is_asleep(*pid))
    });
    let _ = world.user(&["message", "one", "info: hello."]).ok();
    let _ = wait.wait().ends_with(2).says("info: hello.");
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_message_ends_the_command_with_its_text() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    go_on(&agent, 1);
    let sent = world.user(&["message", "one", "The part is there."]).ok();
    let _ = sent.never_says("waits");
    let woken = wait.wait().ends_with(2);
    assert!(woken.stdout.contains("The part is there."), "{woken}");
    assert_eq!(woken.stderr, "");
    wait_for("the end of the delivery", || {
        delivered(&world).first().copied().filter(|done| *done)
    });
    // The turn runs, although the agent sent no event about it.
    assert_eq!(world.soldier("one")["state"], "working");
    let second = world.user(&["message", "one", "The next part."]).ok();
    let _ = second.says("waits for the next event");
    let wait = start(&agent);
    go_on(&agent, 1);

    // The end of the turn brings the other text, and no text comes again.
    agent.start_turn("The part is there.");
    let _ = wait.wait().ok();
    agent.end_turn();
    let _ = agent.wait_for_message("The next part.");
    assert_eq!(count(&agent, "The part is there."), 0);
    assert_eq!(count(&agent, "The next part."), 1);
    assert_eq!(delivered(&world), [true, true]);
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn each_waiting_text_comes_at_once() {
    let (world, agent) = world_with_one();
    for text in ["The first text.", "The second text."] {
        let _ = world.user(&["message", "one", text]).ok().says(NOTE);
    }
    let woken = agent.run(&["message", "wait"]).ok();
    let places: Vec<_> = ["The first text.", "The second text."]
        .iter()
        .map(|text| woken.stdout.find(text).unwrap())
        .collect();
    assert!(places.is_sorted(), "{woken}");
    assert!(woken.stdout.ends_with(".\n"), "{woken}");
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_turn_or_a_newer_command_ends_the_command_without_a_text() {
    let (world, agent) = world_with_one();
    let first = start(&agent);
    let second = start(&agent);
    let ended = first.wait().ok();
    assert_eq!(ended.text(), "");
    go_on(&agent, 1);
    agent.start_turn("Go on.");
    assert_eq!(second.wait().ok().text(), "");

    // A command of a turn waits for the end of this turn.
    let wait = start(&agent);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    go_on(&agent, 1);
    agent.end_turn();
    let _ = agent.wait_for_message("The part is there.");
    drop(wait);
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_tool_or_the_end_of_the_soldier_ends_the_command() {
    let (_world, agent) = world_with_one();
    for event in ["tool", "ended"] {
        let wait = start(&agent);
        let _ = agent.run_with_stdin(&["event", event], "{}").ok();
        assert_eq!(wait.wait().ok().text(), "", "{event}");
        let _ = agent.run_with_stdin(&["event", "started"], "{}").ok();
    }
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_command_with_no_agent_above_it_gets_no_text() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    world.install_agent(&AgentProfile::new("heron"));
    // The agent inside the soldier ends before its command starts.
    let words = "(trap '' HUP; while [ ! -e ~/go ]; do sleep 0.05; done; \
                 agents-army message wait --exit-code 9 > ~/printed; echo $? > ~/code) \
                 > /dev/null 2>&1 &";
    world.install_shell_program("waits-in-heron", words);
    world.write("~/.heron/hooks.json", "{ \"on_stop\": \"waits-in-heron\" }");
    let _ = agent
        .run_program(&["heron", "--once", "--", "A question."])
        .ok();
    world.write("~/go", "");
    let code = |file: &str| {
        let code = std::fs::read_to_string(world.path(file)).ok();
        code.filter(|code| code.ends_with('\n'))
    };
    assert_eq!(wait_for("end of the command", || code("~/code")), "0\n");
    go_on(&agent, 1);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let woken = wait.wait().ends_with(2);
    assert!(woken.stdout.contains("The part is there."), "{woken}");
    assert_eq!(world.read("~/printed"), "");
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn the_command_outlives_the_service() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    world.service.stop();
    go_on(&agent, 1);
    world.start_service();
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let woken = wait.wait().ends_with(2).says("The part is there.");
    assert_eq!(woken.stderr, "");
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn the_command_ends_with_its_agent() {
    for has_a_service in [true, false] {
        let (world, agent) = world_with_one();
        // The end of the terminal does not end this command.
        let words = "trap '' HUP; agents-army message wait > /dev/null 2>&1 & sleep 0.5";
        let _ = agent.run_program(&["bash", "-c", words]).ok();
        let all = support::processes().into_iter();
        let mut own = all.filter(|one| one.argv.iter().any(|word| word == "wait"));
        let pid = own.next().unwrap().pid;
        if !has_a_service {
            world.service.stop();
        }
        agent.kill();
        wait_for("the end of the command", || {
            (!support::is_running(pid)).then_some(())
        });
    }
}

// VERIFIES messages:message-arrives-once
#[test]
fn an_event_of_an_orphan_changes_nothing() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    world.install_agent(&AgentProfile::new("heron"));
    // The agent inside the soldier ends before the events of its hook.
    let words = "(trap '' HUP; while true; do sleep 0.05; [ -e ~/event ] || continue; \
                 kind=$(cat ~/event); [ \"$kind\" = stop ] && exit; [ -n \"$kind\" ] || continue; \
                 echo '{}' | agents-army event \"$kind\" >> ~/printed; rm ~/event; done) \
                 > /dev/null 2>&1 &";
    world.install_shell_program("reports-in-heron", words);
    world.write(
        "~/.heron/hooks.json",
        "{ \"on_stop\": \"reports-in-heron\" }",
    );
    let _ = agent
        .run_program(&["heron", "--once", "--", "A question."])
        .ok();
    for event in ["tool", "ended"] {
        world.write("~/event", event);
        wait_for("end of the event", || {
            (!world.path("~/event").exists()).then_some(())
        });
        assert_eq!(world.soldier("one")["state"], "idle", "{event}");
        go_on(&agent, 1);
    }
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let _ = wait.wait().ends_with(2).says("The part is there.");
    let _ = world.user(&["message", "one", "The next part."]).ok();
    world.write("~/event", "prompt");
    wait_for("end of the event", || {
        (!world.path("~/event").exists()).then_some(())
    });
    assert_eq!(world.read("~/printed"), "");
    assert_eq!(delivered(&world), [true, false]);
    world.write("~/event", "stop");
}

// VERIFIES agents:event-counts-for-its-own-soldier
#[test]
fn the_end_of_the_own_agent_counts_after_it() {
    let (world, agent) = world_with_one();
    let words = "trap '' HUP; (while [ ! -e ~/go ]; do sleep 0.05; done; \
                 echo '{}' | agents-army event ended; echo $? > ~/code) > /dev/null 2>&1 &";
    let _ = agent.run_program(&["bash", "-c", words]).ok();
    agent.kill();
    world.write("~/go", "");
    wait_for("end of the event", || {
        world.path("~/code").exists().then_some(())
    });
    world.wait_for_soldier("one", "state", "ended");
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_command_can_start_before_the_first_event_of_a_new_process() {
    let (world, agent) = world_with_one();
    // The new process starts the command first, and then reports its start.
    let words = "(agents-army message wait --exit-code 2 > ~/woken; echo $? > ~/code) \
                 > /dev/null 2>&1 &\n\
                 while [ ! -e ~/go ]; do sleep 0.05; done; exec agents-army event started";
    world.install_shell_program("starts-late", words);
    let settings = world.read("~/.robin/hooks.json");
    let own = "agents-army event started";
    assert!(settings.contains(own), "{settings}");
    world.write("~/.robin/hooks.json", &settings.replace(own, "starts-late"));
    let words = "trap '' HUP; (while [ ! -e ~/ended ]; do sleep 0.05; done; \
                 exec robin --name=one) > /dev/null 2>&1 &";
    let _ = agent.run_program(&["bash", "-c", words]).ok();
    let _ = agent.run_with_stdin(&["event", "ended"], "{}").ok();
    assert_eq!(world.soldier("one")["state"], "ended");
    agent.kill();
    world.write("~/ended", "");
    wait_for("start of the command", || {
        let all = support::processes().into_iter();
        let mut own = all.filter(|one| one.argv.iter().any(|word| word == "wait"));
        own.find(|one| is_asleep(one.pid))
    });
    world.write("~/go", "");
    world.wait_for_soldier("one", "state", "idle");
    never_within(A_MOMENT, "the end of the command", || {
        world.path("~/code").exists().then_some(())
    });
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    wait_for("end of the command", || {
        world.path("~/code").exists().then_some(())
    });
    assert!(world.read("~/woken").contains("The part is there."));
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_soldier_whose_agent_nobody_can_tell_still_gets_its_texts() {
    let (world, agent) = world_with(|profile| {
        let own = "process = [\"robin\"]";
        assert!(profile.contains(own), "{profile}");
        profile.replace(own, "process = [\"no-such-agent\"]")
    });
    let wait = start(&agent);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let _ = wait.wait().ends_with(2).says("The part is there.");
    let _ = world.user(&["message", "one", "The next part."]).ok();
    agent.start_turn("Go on.");
    let _ = agent.wait_for_message("The next part.");
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_command_that_cannot_reach_its_soldier_tries_again() {
    let (world, agent) = world_with_one();
    let socket = world.runtime_dir().join("soldiers/one/sock");
    let access = |mode| fs::set_permissions(&socket, Permissions::from_mode(mode)).unwrap();
    access(0o000);
    let wait = agent.start(&["message", "wait", "--exit-code", "2"], "");
    let pid = wait_for("the start of the command", || {
        waits(&agent).first().copied()
    });
    never_within(A_MOMENT, "the end of the command", || {
        (!support::is_running(pid)).then_some(())
    });
    access(0o600);
    wait_for("the next try", || is_asleep(pid).then_some(()));
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let _ = wait.wait().ends_with(2).says("The part is there.");
}

// VERIFIES sandbox:commands-work-the-same-inside
#[test]
fn a_command_that_outlived_its_agent_ends_with_the_next_service() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    world.service.stop();
    // Nothing above the command belongs to the soldier. A sandbox shows the same.
    let words = "(trap '' HUP; while [ ! -e ~/go ]; do sleep 0.05; done; \
                 exec agents-army message wait > ~/printed 2>&1) > /dev/null 2>&1 & \
                 echo $! > ~/pid";
    let _ = agent.run_program(&["bash", "-c", words]).ok();
    let pid: i32 = world.read("~/pid").trim().parse().unwrap();
    world.write("~/go", "");
    never_within(A_MOMENT, "the end of the command", || {
        (!support::is_running(pid)).then_some(())
    });
    world.start_service();
    wait_for("the end of the command", || {
        (!support::is_running(pid)).then_some(())
    });
    assert_eq!(world.read("~/printed"), "");
    // The command of the soldier goes on.
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let _ = wait.wait().ends_with(2).says("The part is there.");
}

// VERIFIES service:missing-service-is-named
#[test]
fn a_command_of_no_soldier_ends_at_once() {
    let world = World::new();
    let ends = || {
        let start = Instant::now();
        let run = world.command(&["message", "wait", "--exit-code", "2"]);
        assert_eq!(run.run().ok().text(), "");
        assert!(start.elapsed() < Duration::from_secs(5));
    };
    ends();
    world.service.stop();
    ends();
}

// VERIFIES program:failure-without-a-screen-is-seen
#[test]
fn a_failure_with_no_service_leaves_its_line() {
    // No program can end with this code.
    const WRONG: [&str; 4] = ["message", "wait", "--exit-code", "300"];
    let (world, agent) = world_with_one();
    world.service.stop();
    let log = world.state_dir().join("log/service.log");
    let mode = |mode| fs::set_permissions(&log, Permissions::from_mode(mode)).unwrap();
    let count = |text: &str| {
        text.matches("agents-army message wait --exit-code 300")
            .count()
    };
    let _ = agent.run(&WRONG).ends_with(2);
    assert_eq!(count(&fs::read_to_string(&log).unwrap()), 1);
    mode(0o400);
    let _ = agent.run(&WRONG).ends_with(2);
    mode(0o600);
    let own = world.state_dir().join("scratch/one/failures.log");
    assert_eq!(count(&fs::read_to_string(own).unwrap()), 1);
    world.start_service();
    let items = world.pending();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["soldier"], "one");
}

/// Start the command where it cannot see its agent. The end of the terminal does not end
/// it. The result is its process.
#[track_caller]
fn start_in_a_cage(world: &World, agent: &Agent) -> i32 {
    world.install_caged_wait();
    let words = "trap '' HUP; caged-wait > /dev/null 2>&1; true";
    drop(agent.start_program(&["bash", "-c", words]));
    wait_for("start of the command", || {
        let all = support::processes().into_iter();
        let mut own = all.filter(|one| {
            one.argv
                .first()
                .is_some_and(|word| word.ends_with("agents-army"))
                && one.argv.iter().any(|word| word == "wait")
        });
        own.find(|one| is_asleep(one.pid)).map(|one| one.pid)
    })
}

// VERIFIES sandbox:commands-work-the-same-inside
#[test]
fn a_command_that_cannot_see_its_agent_waits_over_a_start_of_the_service() {
    let (world, agent) = world_with_one();
    let pid = start_in_a_cage(&world, &agent);
    world.service.stop();
    world.start_service();
    never_within(A_MOMENT, "the end of the command", || {
        (!support::is_running(pid)).then_some(())
    });
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let (code, text) = wait_for("the end of the command", || world.caged_waits().pop());
    assert_eq!(code, "7");
    assert!(text.contains("The part is there."), "{text}");
}

// VERIFIES sandbox:commands-work-the-same-inside
#[test]
fn a_command_that_cannot_see_its_agent_ends_after_it() {
    for has_a_service in [true, false] {
        let (world, agent) = world_with_one();
        let pid = start_in_a_cage(&world, &agent);
        if !has_a_service {
            world.service.stop();
        }
        agent.kill();
        if !has_a_service {
            never_within(A_MOMENT, "the end of the command", || {
                (!support::is_running(pid)).then_some(())
            });
            world.start_service();
        }
        let end = wait_for("the end of the command", || world.caged_waits().pop());
        assert_eq!(end, ("0".to_owned(), String::new()), "{has_a_service}");
    }
}

// VERIFIES messages:message-arrives-once
#[test]
fn a_text_in_a_turn_waits_where_the_end_of_the_turn_carries_none() {
    let (world, agent) = world_with(with_no_text_at_the_end);
    agent.long_turns(true);
    agent.start_turn("Go on.");
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    // The user interrupts the turn, or an error ends it.
    let ended = agent.run_with_stdin(&["event", "turn_ended"], "{}").ok();
    assert_eq!(ended.stdout, "");
    assert_eq!(delivered(&world), [false]);
    assert_eq!(world.soldier("one")["state"], "idle");
    let woken = agent.run(&["message", "wait"]).ok();
    assert!(woken.stdout.contains("The part is there."), "{woken}");
}

// VERIFIES agents:profile-adds-an-agent
#[test]
fn the_command_prints_no_more_than_the_agent_takes() {
    let (world, agent) = world_with(|profile| {
        let own = "when_idle = \"wait\"\n";
        assert!(profile.contains(own), "{profile}");
        profile.replace(own, &format!("{own}longest = 400\n"))
    });
    // With the line end, one more character has no place.
    let long = format!("a{} the end", "é".repeat(500));
    let _ = world.user(&["message", "one", &long]).ok();
    let _ = world.user(&["message", "one", "The next part."]).ok();
    let words = ["message", "wait", "--exit-code", "2"];
    let text = agent.run(&words).ends_with(2).stdout;
    assert!((390..=400).contains(&text.len()), "{text}");
    assert!(text.contains("bytes are missing"), "{text}");
    assert!(
        !text.contains("the end\n") && !text.contains("The next part."),
        "{text}"
    );
    assert_eq!(delivered(&world), [true, false]);
}

// VERIFIES messages:message-arrives-once
#[test]
fn a_command_that_prints_nothing_in_time_loses_no_text() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    let pid = waits(&agent)[0];
    signal(pid, Signal::STOP);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    world.wait_for_soldier("one", "state", "working");
    wait_up_to(TO_PRINT, "end of the wait for the command", || {
        (world.soldier("one")["state"] == "idle").then_some(())
    });
    assert_eq!(delivered(&world), [false]);
    agent.start_turn("Go on.");
    let id = messages(&world)[0]["id"].as_str().unwrap().to_owned();
    let _ = agent.wait_for_message(&format!("agents-army message show {id}"));
    assert_eq!(count(&agent, "The part is there."), 0);
    signal(pid, Signal::CONT);
    let _ = wait.wait();
}

// VERIFIES messages:message-arrives-once
#[test]
fn a_command_that_reads_nothing_in_time_loses_no_text() {
    let (world, agent) = world_with(with_no_text_at_the_end);
    world.configure("[messages]\ninline = 1000000\n");
    let _ = agent.run_with_stdin(&["event", "tool"], "{}").ok();
    let wait = start(&agent);
    let pid = waits(&agent)[0];
    signal(pid, Signal::STOP);
    // The texts are longer than the memory of a socket.
    for _ in 0..6 {
        let text = "x".repeat(120_000);
        let _ = world.user(&["message", "one", &text]).ok();
    }
    let _ = agent.run_with_stdin(&["event", "turn_ended"], "{}").ok();
    world.wait_for_soldier("one", "state", "working");
    wait_up_to(TO_PRINT, "end of the wait for the command", || {
        (world.soldier("one")["state"] == "idle").then_some(())
    });
    assert_eq!(delivered(&world), [false; 6]);
    let next = agent.run_with_stdin(&["event", "prompt"], "{}").ok();
    assert!(next.stdout.len() > 720_000, "{}", next.stdout.len());
    // The command got a part of the answer, prints nothing of it, and waits again.
    signal(pid, Signal::CONT);
    go_on(&agent, 1);
    drop(wait);
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_turn_that_starts_during_a_failed_print_goes_on() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    let pid = waits(&agent)[0];
    signal(pid, Signal::STOP);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    world.wait_for_soldier("one", "state", "working");
    let _ = agent.run_with_stdin(&["event", "prompt"], "{}").ok();
    signal(pid, Signal::KILL);
    let _ = wait.wait();
    never_within(A_MOMENT, "the end of the turn", || {
        (world.soldier("one")["state"] != "working").then_some(())
    });
}

// VERIFIES messages:message-arrives-once
#[test]
fn a_text_that_nobody_reads_waits_for_the_next_event() {
    let (world, agent) = world_with_one();
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    // The reader is gone before the command prints.
    let words =
        "exec 3>&1; { sleep 0.3; agents-army message wait --exit-code 2; echo $? >&3; } | true";
    let ended = agent.run_program(&["bash", "-c", words]).ok();
    assert_eq!(ended.stdout, "0\n");
    assert_eq!(delivered(&world), [false]);
    assert_eq!(world.soldier("one")["state"], "idle");
    agent.start_turn("Go on.");
    let _ = agent.wait_for_message("The part is there.");
    agent.end_turn();
    assert_eq!(count(&agent, "The part is there."), 1);
}

// VERIFIES messages:message-arrives-once
#[test]
fn a_text_with_no_receipt_comes_by_its_name() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    let pid = waits(&agent)[0];
    // The command gets the text, and dies before it tells what it did.
    signal(pid, Signal::STOP);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    world.wait_for_soldier("one", "state", "working");
    signal(pid, Signal::KILL);
    let _ = wait.wait();
    world.wait_for_soldier("one", "state", "idle");
    assert_eq!(delivered(&world), [false]);
    agent.start_turn("Go on.");
    let id = messages(&world)[0]["id"].as_str().unwrap().to_owned();
    let _ = agent.wait_for_message(&format!("agents-army message show {id}"));
    assert_eq!(count(&agent, "The part is there."), 0);
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn the_text_at_the_end_of_a_turn_starts_no_second_wake() {
    let (world, agent) = world_with_one();
    agent.long_turns(true);
    agent.start_turn("Go on.");
    let _ = world.user(&["message", "one", "The first part."]).ok();
    agent.end_turn();
    let _ = agent.wait_for_message("The first part.");
    // The agent works on this text, so the next one stays away from the command.
    let wait = start(&agent);
    assert_eq!(world.soldier("one")["state"], "working");
    let _ = world.user(&["message", "one", "The next part."]).ok();
    go_on(&agent, 1);
    agent.end_turn();
    let _ = agent.wait_for_message("The next part.");
    drop(wait);
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn a_soldier_with_no_command_gets_the_text_at_its_next_event() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    signal(waits(&agent)[0], Signal::KILL);
    let _ = wait.wait();
    let _ = world
        .user(&["message", "one", "The part is there."])
        .ok()
        .says(NOTE);
    never_within(A_MOMENT, "the message", || {
        (count(&agent, "The part is there.") > 0).then_some(())
    });
    agent.start_turn("Go on.");
    let _ = agent.wait_for_message("The part is there.");
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn the_command_counts_only_for_the_agent_of_the_soldier() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    let _ = world.user(&["message", "wait", "--exit-code=2"]).ok();
    // An agent inside the soldier runs it at the end of its turn.
    world.install_agent(&AgentProfile::new("heron"));
    let words = "agents-army message wait --exit-code 9 > ~/printed; echo $? > ~/code";
    world.install_shell_program("waits-in-heron", words);
    world.write("~/.heron/hooks.json", "{ \"on_stop\": \"waits-in-heron\" }");
    let _ = agent
        .run_program(&["heron", "--once", "--", "A question."])
        .ok();
    assert_eq!(world.read("~/code"), "0\n");
    assert_eq!(world.read("~/printed"), "");
    go_on(&agent, 1);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let _ = wait.wait().ends_with(2);

    // Outside of a soldier, the command needs no service.
    world.service.stop();
    let ended = world.user(&["message", "wait", "--exit-code=2"]).ok();
    assert_eq!(ended.text(), "");
}

// VERIFIES program:exit-code-says-what-happened
#[test]
fn the_exit_code_is_one_of_a_process() {
    let (world, agent) = world_with_one();
    let _ = agent
        .run(&["message", "wait", "--exit-code=256"])
        .ends_with(2);
    let _ = world.user(&["message", "one", "The part is there."]).ok();
    let _ = agent
        .run(&["message", "wait", "--exit-code=255"])
        .ends_with(255);
}

// VERIFIES messages:idle-soldier-wakes-up
#[test]
fn the_command_ends_where_its_agent_is_no_soldier() {
    let (world, agent) = world_with_one();
    let wait = start(&agent);
    world.service.stop();
    std::fs::remove_dir_all(world.state_dir().join("soldiers")).unwrap();
    world.start_service();
    assert!(!world.soldier_names().contains(&"one".to_owned()));
    // The one that waited for the service, and a new one.
    assert_eq!(wait.wait().ok().text(), "");
    let ended = agent.run(&["message", "wait", "--exit-code=2"]).ok();
    assert_eq!(ended.text(), "");
}
