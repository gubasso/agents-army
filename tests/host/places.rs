//! kitty and dwm. It needs both, and it uses no agent.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

use crate::stage::{LOOK, Stage, TO_OPEN, wait_for};

const LIMIT: Duration = Duration::from_secs(10);

fn open(stage: &Stage, session: Option<&Value>, position: Option<u32>, name: &str) -> Value {
    let input = json!({
        "session": session,
        "position": position,
        "title": name,
        "soldier": name,
        "dir": stage.folder.path(),
        "commands": [["sleep", "600"]],
        "env": { "PATH": std::env::var("PATH").unwrap() },
    });
    stage.act_within(TO_OPEN, "kitty", "open", input)
}

/// The window that has the focus, or nothing where the desktop does not answer in time.
fn active() -> Option<Value> {
    let (tell, told) = mpsc::channel();
    thread::spawn(move || tell.send(active_window()));
    told.recv_timeout(LOOK).ok().flatten()
}

/// The window that has the focus, as the window manager tells it.
fn active_window() -> Option<Value> {
    let (display, screen) = x11rb::connect(None).unwrap();
    let root = display.setup().roots[screen].root;
    let name = display.intern_atom(false, b"_NET_ACTIVE_WINDOW").unwrap();
    let name = name.reply().unwrap().atom;
    let asked = display.get_property(false, root, name, AtomEnum::ANY, 0, 1);
    let window = asked.unwrap().reply().unwrap().value32()?.next()?;
    Some(json!(window.to_string()))
}

#[track_caller]
fn wait_for_the_focus(window: &Value) {
    let what = format!("the window {window} does not have the focus");
    wait_for(&what, LIMIT, || {
        (active().as_ref()? == window).then_some(())
    });
}

/// Give the focus to the window that the test started with.
fn focus_the_first_window(stage: &Stage) -> Value {
    let window = stage.sessions()[0]["desktop_window"].clone();
    wait_for("the desktop does not show the first window", LIMIT, || {
        let all = stage.act("dwm", "desktops", json!({}));
        let mut all = all["windows"].as_array()?.iter();
        all.any(|one| one["window"] == window).then_some(())
    });
    stage.act("dwm", "focus", json!({ "window": window }));
    wait_for_the_focus(&window);
    window
}

// VERIFIES places:profile-adds-a-terminal
// VERIFIES places:desktop-by-the-first-match
#[test]
fn a_tab_opens_and_its_window_moves_to_another_desktop() {
    let mut stage = Stage::new();
    stage.open_the_first_session();
    let stage = stage;
    let before = focus_the_first_window(&stage);
    let first = open(&stage, None, None, "host-test-1");
    assert_ne!(first["desktop_window"], before);
    wait_for_the_focus(&before);
    let session = &first["session"];
    let second = open(&stage, Some(session), Some(0), "host-test-2");
    assert_eq!(&second["session"], session);
    // The new tab stands before the first one, which the session still shows.
    assert_eq!(stage.active_tab(session), first["tab"]);

    let sessions = stage.sessions();
    let own = sessions
        .iter()
        .find(|one| &one["session"] == session)
        .unwrap();
    let tabs = own["tabs"].as_array().unwrap().iter();
    let tabs: Vec<_> = tabs.map(|tab| (&tab["soldier"], &tab["tab"])).collect();
    let (one, two) = (json!("host-test-1"), json!("host-test-2"));
    assert_eq!(tabs, [(&two, &second["tab"]), (&one, &first["tab"])]);

    let id = &first["desktop_window"];
    assert!(id.is_string(), "kitty gives no id for the desktop: {first}");
    let place = || {
        let all = stage.act("dwm", "desktops", json!({}));
        let own = all["windows"].as_array().unwrap().iter();
        let own = own.clone().find(|one| &one["window"] == id);
        let own = own.unwrap_or_else(|| panic!("{id} is missing: {all}"));
        (own["desktop"].clone(), all["desktops"].clone())
    };
    let (here, desktops) = place();
    let mut others = desktops.as_array().unwrap().iter().rev();
    let there = others.find(|name| **name != here).expect("two desktops");
    for target in [there, &here] {
        let input = json!({ "window": id, "desktop": target });
        stage.act("dwm", "place", input);
        assert_eq!(&place().0, target, "all desktops: {desktops}");
    }

    let shown = stage.act("dwm", "focus", json!({ "window": id }));
    assert!(shown.is_null());
    wait_for_the_focus(id);
    for tab in [&first, &second] {
        let input = json!({ "session": session, "tab": tab["tab"] });
        stage.act("kitty", "close", input);
    }
    assert!(
        stage
            .sessions()
            .iter()
            .all(|one| &one["session"] != session)
    );
}
