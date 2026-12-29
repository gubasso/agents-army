//! The command `track` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;

use serde_json::{Value, json};
use support::World;

// VERIFIES tasks:track-is-optional
#[test]
fn a_track_changes_and_goes_away_without_an_open_task() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let user = |words: &[&str]| world.user(&[words, &["--owner", "captain-shop"]].concat());
    // A folder counts from the one of the caller, and one below `~` stays as it is.
    let words = ["track", "add", "login", "--summary", "The login."];
    let more = ["--dir", "./pages", "--branch", "login"];
    let done = captain.run(&[&words[..], &more].concat()).ok();
    assert_eq!(done.stdout, "The track `login` was added.\n");
    let words = ["track", "add", "docs", "--summary", "The pages."];
    let _ = user(&[&words[..], &["--dir", "~/docs"]].concat()).ok();
    for (id, track) in [("draw-it", "login"), ("write-it", "docs")] {
        let words = ["task", "add", id, "--summary", "x", "--order", "x"];
        let more = ["--done-when", "x", "--track", track];
        let _ = captain.run(&[&words[..], &more].concat()).ok();
    }
    let ready = || captain.run(&["task", "ready", "--json"]).ok().json()["tracks"].clone();
    let folders = || {
        let tracks = ready();
        let of = |place: usize| tracks[place]["dir"].as_str().unwrap().to_owned();
        [of(0), of(1)]
    };
    let docs = world.path("~/docs").display().to_string();
    let pages = shop.dir.join("pages").display().to_string();
    assert_eq!(folders(), [pages, docs.clone()]);

    let file = world.snapshot("~/.local/state/agents-army/sessions");
    let file = file.into_keys().find(|path| path.ends_with("tasks.yaml"));
    let file = file.unwrap();
    let text = || fs::read_to_string(&file).unwrap();
    assert!(text().contains("    dir: ~/docs\n"), "{}", text());
    assert!(text().contains("    branch: login\n"), "{}", text());
    let _ = captain
        .run(&["track", "edit", "login", "--branch", ""])
        .ok();
    let _ = captain
        .run(&["track", "edit", "login", "--dir", "/work"])
        .ok();
    assert!(!text().contains("branch:"), "{}", text());
    assert_eq!(folders(), ["/work".to_owned(), docs]);

    let before = text();
    for (words, code, word) in [
        (&["track", "remove", "login"][..], 1, "`draw-it`"),
        (&["track", "remove", "nowhere"], 1, "nowhere"),
        (
            &["track", "edit", "login", "--domain", "nowhere"],
            1,
            "nowhere",
        ),
        (&["track", "edit", "login", "--dir", ""], 2, "--dir"),
        (&["track", "edit", "login", "--summary", ""], 2, "--summary"),
        (&["track", "edit", "login", "--summary", "a\nb"], 2, "line"),
        (&["track", "add", "late", "--summary", "x"], 2, "--dir"),
        (&["track", "add", "late", "--dir", "/a"], 2, "--summary"),
    ] {
        let _ = captain.run(words).ends_with(code).error_says(word);
        assert_eq!(text(), before);
    }
    let late = ["track", "add", "late", "--summary", "x", "--dir", "/a"];
    for option in ["--branch", "--domain"] {
        let _ = captain
            .run(&[&late[..], &[option, ""]].concat())
            .ends_with(2);
        assert_eq!(text(), before);
    }

    let cut = ["task", "close", "draw-it", "--outcome", "cut"];
    let _ = captain.run(&cut).ok();
    let _ = captain.run(&["track", "remove", "login"]).ok();
    // The closed task keeps the name.
    let closed = ["task", "list", "--json", "--status", "closed"];
    let closed = captain.run(&closed).ok().json();
    assert_eq!(closed["tasks"][0]["track"], "login");
    let _ = captain.run(&["task", "validate"]).ok();
    assert_eq!(ready()[0]["worker"], Value::Null);
    assert_eq!(ready().as_array().unwrap().len(), 1);
    assert_ne!(ready(), json!([]));
    let gone = ["task", "edit", "draw-it", "--track", "login"];
    let _ = captain.run(&gone).ends_with(1).error_says("login");
}
