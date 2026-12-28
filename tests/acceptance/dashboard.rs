//! The dashboard in the hands of the user, for the tests of more than one area.
//! Each key that several tests need stands here once.

use crate::support::{Agent, Pty, World};

/// The boxes, in their order.
pub const BOXES: [&str; 5] = ["Inbox", "Drafts", "Queue", "Sent", "Done"];

/// The user opens the dashboard in a terminal, with these words after `inbox`.
#[track_caller]
pub fn open(world: &World, words: &[&str]) -> Pty {
    world.in_terminal(&[&["agents-army", "inbox"], words].concat())
}

/// The user opens the dashboard with one item, and waits until its title shows.
#[track_caller]
pub fn open_item(world: &World, id: &str, title: &str) -> Pty {
    let inbox = open(world, &[id]);
    inbox.shows(title);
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
    inbox.shows(title);
}

/// The user leaves the dashboard while no script runs.
#[track_caller]
pub fn leave(inbox: &Pty) {
    inbox.keys("q");
    assert_eq!(inbox.wait_for_the_end(), 0);
}

/// The user writes a message to the session of an item. With no unsent edit,
/// the key opens the editor first.
#[track_caller]
pub fn send_a_message(world: &World, id: &str, title: &str, text: &str, to: &Agent) {
    let inbox = open_item(world, id, title);
    inbox.keys("m");
    change(world, |item| format!("{}\n\n{text}\n", item.trim_end()));
    let _ = to.wait_for_message(text);
    // The item stands in another box now, so only the boxes are sure to show.
    inbox.shows("Inbox");
    leave(&inbox);
}

/// Whether a text holds a date with a time, such as `2026-12-28 09:12`.
pub fn holds_a_time(text: &str) -> bool {
    let form = b"0000-00-00 00:00";
    text.as_bytes().windows(form.len()).any(|part| {
        part.iter().zip(form).all(|(byte, form)| match form {
            b'0' => byte.is_ascii_digit(),
            other => byte == other,
        })
    })
}
