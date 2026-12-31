//! The dashboard in the hands of the user, for the tests of more than one area.
//! Each key that several tests need stands here once.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::support::{Agent, Pty, World, wait_for};

/// The boxes, in their order.
pub const BOXES: [&str; 5] = ["Inbox", "Drafts", "Queue", "Sent", "Done"];

/// The user opens the dashboard in a terminal, with these words after `inbox`.
#[track_caller]
pub fn open(world: &World, words: &[&str]) -> Pty {
    let inbox = begin(world, words);
    is_open(&inbox);
    inbox
}

/// The user starts the dashboard, and possibly a summary covers its boxes.
#[track_caller]
pub fn begin(world: &World, words: &[&str]) -> Pty {
    world.in_terminal(&[&["agents-army", "inbox"], words].concat())
}

/// The queue is empty again, so the next dashboard shows the summary. The user
/// sees it, closes it with a key, and closes the dashboard.
#[track_caller]
pub fn see_the_summary(world: &World, slug: &str) {
    let inbox = begin(world, &["--tab", "decisions"]);
    changes_with(inbox.shows(slug), "x");
    is_open(&inbox);
    end(&inbox);
}

/// The terminal of the dashboard closes, and the dashboard ends with it.
#[track_caller]
pub fn end(inbox: &Pty) {
    inbox.close();
    inbox.wait_for_the_end();
}

/// Wait until the dashboard stands on the screen, also after an editor. Before
/// that, it possibly reads no key.
#[track_caller]
pub fn is_open(inbox: &Pty) {
    for name in BOXES {
        inbox.shows(name);
    }
}

/// The user opens the dashboard with one item, and waits until its title shows.
#[track_caller]
pub fn open_item(world: &World, id: &str, title: &str) -> Pty {
    let inbox = open(world, &[id]);
    inbox.shows(title);
    inbox
}

/// As [`open_item`], where a summary possibly covers the dashboard, at once or a
/// moment later. Each key closes it, and `z` does nothing in the list. The boxes
/// have to stay for a second, in which the program shows each change.
#[track_caller]
pub fn open_behind_a_summary(world: &World, id: &str, title: &str) -> Pty {
    let inbox = begin(world, &[id, "--tab", "scripts"]);
    let mut covered = String::new();
    let mut open_since = None;
    wait_for("dashboard with no summary over it", || {
        let screen = inbox.screen();
        if screen.contains(title) && BOXES.iter().all(|name| screen.contains(name)) {
            let since = open_since.get_or_insert_with(Instant::now);
            return (since.elapsed() >= Duration::from_secs(1)).then_some(());
        }
        open_since = None;
        if !screen.trim().is_empty() && screen != covered {
            inbox.keys("z");
            covered = screen;
        }
        None
    });
    // A summary that leaves the boxes on the screen closes too.
    inbox.keys("z");
    inbox
}

/// The user goes from the box `Inbox` of a new dashboard to another one.
#[track_caller]
pub fn go_to_box(inbox: &Pty, name: &str) {
    let steps = BOXES.iter().position(|known| *known == name).unwrap();
    inbox.shows(name).keys(&"]".repeat(steps));
}

/// The user changes the text of an item in the open editor, and closes it.
#[track_caller]
pub fn change(world: &World, change: impl Fn(&str) -> String) {
    let editor = world.editor();
    editor.save(&change(&editor.read()));
    editor.close();
}

/// The user opens the selected item in the editor and changes its text. Then
/// the dashboard shows the item again.
#[track_caller]
pub fn edit(world: &World, inbox: &Pty, title: &str, new: impl Fn(&str) -> String) {
    inbox.keys("e");
    change(world, new);
    is_open(inbox);
    inbox.shows(title);
}

/// Press `esc` to close what stands over the dashboard, and wait for it. A
/// terminal cannot tell `esc` and a quick key after it from `alt` and the key.
#[track_caller]
pub fn escape(inbox: &Pty) {
    changes_with(inbox, "\x1b");
}

/// Press keys, and wait until the screen is another one.
#[track_caller]
pub fn changes_with(inbox: &Pty, keys: &str) {
    let before = inbox.screen();
    inbox.keys(keys);
    inbox.wait_until("change of the screen", |screen| screen != before);
}

/// What the second screen shows and the first one does not. Each line loses the
/// words at both ends that it shares with the same line of the first screen, so
/// a list beside the text falls away.
pub fn new_part(before: &str, after: &str) -> String {
    let mut old = before.lines();
    let lines = after.lines().map(|line| {
        let old: Vec<&str> = old.next().unwrap_or_default().split(' ').collect();
        let new: Vec<&str> = line.split(' ').collect();
        let same = |(one, other): &(&&str, &&str)| one == other;
        let start = new.iter().zip(&old).take_while(same).count();
        let rest = new.len().min(old.len()) - start;
        let ends = new.iter().rev().zip(old.iter().rev());
        let end = ends.take(rest).take_while(same).count();
        new[start..new.len() - end].join(" ")
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The screen without its last line, which shows the main keys.
pub fn without_the_keys(screen: &str) -> &str {
    let screen = screen.trim_end();
    screen.rsplit_once('\n').map_or("", |(rest, _)| rest)
}

/// The user leaves the dashboard while no script runs.
#[track_caller]
pub fn leave(inbox: &Pty) {
    inbox.keys("q");
    assert_eq!(inbox.wait_for_the_end(), 0);
}

/// The user writes a message to the soldier of an item. With no unsent edit,
/// the key opens the editor first.
#[track_caller]
pub fn send_a_message(world: &World, id: &str, title: &str, text: &str, to: &Agent) {
    let inbox = open_item(world, id, title);
    inbox.keys("m");
    change(world, |item| format!("{}\n\n{text}\n", item.trim_end()));
    let _ = to.wait_for_message(text);
    inbox.close();
}

/// Answer the selected decision with the number of an option or with a text.
pub fn answer(inbox: &Pty, text: &str) {
    inbox.keys("a");
    inbox.keys(text);
    inbox.keys("\r");
}

/// Say yes at a confirmation. No Enter follows, because it reaches the list.
pub fn confirm(inbox: &Pty) {
    inbox.keys("y");
}

/// Keep only the items that hold this text. Enter goes back to the list.
pub fn filter(inbox: &Pty, text: &str) {
    inbox.keys("/");
    inbox.keys(text);
    inbox.keys("\r");
}

/// Move the focus to the live output of the selected script, which runs. The last
/// line says where the keys go, so it stays the same where the output has the
/// focus already, and the Enter then reaches the script.
#[track_caller]
pub fn focus_the_output(inbox: &Pty) {
    let of_the_list = last_line(inbox);
    inbox.keys("\r");
    inbox.wait_until("focus of the output", |_| last_line(inbox) != of_the_list);
}

/// Move the focus from the live output of a script to the list.
#[track_caller]
pub fn focus_the_list(inbox: &Pty) {
    let of_the_output = last_line(inbox);
    inbox.keys("\x02l");
    inbox.wait_until("focus of the list", |_| last_line(inbox) != of_the_output);
}

/// Wait until the last line of the screen names a key, such as `enter`.
#[track_caller]
pub fn last_line_names(inbox: &Pty, key: &str) {
    inbox.wait_until(&format!("`{key}` in the last line"), |_| {
        last_line(inbox).to_lowercase().contains(key)
    });
}

/// The last line of the screen, which shows the main keys.
pub fn last_line(inbox: &Pty) -> String {
    inbox.lines().pop().unwrap_or_default()
}

/// The item of a script that waits or runs. Its title starts with the slug.
#[track_caller]
pub fn script_item(world: &World, slug: &str) -> Value {
    wait_for(&format!("item of the script `{slug}`"), || {
        let mut items = world.pending().into_iter();
        items.find(|item| {
            let title = item["title"].as_str().unwrap_or_default();
            item["kind"] == "script" && title.starts_with(&format!("{slug}: "))
        })
    })
}

/// Wait until a script waits for the user at a prompt.
#[track_caller]
pub fn wait_for_the_prompt(world: &World, slug: &str) {
    wait_for(&format!("prompt of {slug}"), || {
        (script_item(world, slug)["mark"] == "needs input").then_some(())
    });
}

/// The id of an item that waits.
pub fn id_of(item: &Value) -> &str {
    item["id"].as_str().unwrap_or_default()
}

/// The record of a script, by `agents-army script show`.
#[track_caller]
pub fn script(world: &World, slug: &str) -> Value {
    let words = ["script", "show", slug, "--json"];
    world.user(&words).ok().json()
}

#[track_caller]
pub fn wait_for_the_script(world: &World, slug: &str, state: &str) {
    wait_for(&format!("script `{slug}` that is {state}"), || {
        (script(world, slug)["state"] == state).then_some(())
    });
}

/// Whether a text holds a date with a time, such as `2026-12-28 09:12`.
pub fn holds_a_time(text: &str) -> bool {
    times_in(text) > 0
}

/// How many times of the form `2026-01-31 12:00` a text holds.
pub fn times_in(text: &str) -> usize {
    let form = b"0000-00-00 00:00";
    text.as_bytes()
        .windows(form.len())
        .filter(|part| {
            part.iter().zip(form).all(|(byte, form)| match form {
                b'0' => byte.is_ascii_digit(),
                other => byte == other,
            })
        })
        .count()
}
