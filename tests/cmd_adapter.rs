//! The actions of the shipped profiles, with no kitty and no window system.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use support::World;

// VERIFIES places:profile-adds-a-terminal
#[test]
fn an_action_with_no_terminal_and_no_desktop_tells_its_cause() {
    let world = World::new();
    for words in [
        &["adapter", "kitty", "list"][..],
        &["adapter", "dwm", "desktops"],
    ] {
        let output = world.user(words).failed();
        assert_eq!(output.stdout, "", "{output}");
        assert_eq!(output.stderr.lines().count(), 1, "{output}");
    }
    for words in [
        &["adapter", "kitty", "focus"][..],
        &["adapter", "dwm", "place"],
    ] {
        let output = world.command(words).stdin("{\"schema_version\": 1}").run();
        let _ = output.failed().error_says("stdin holds no input");
    }
}
