//! The command `domain` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use serde_json::json;
use support::World;

// VERIFIES tasks:domain-says-what-belongs
// VERIFIES tasks:writes-are-checked-first
#[test]
fn a_domain_changes_and_goes_away_when_nothing_names_it() {
    let world = World::new();
    let shop = world.project("shop");
    let captain = world.open("captain-shop", "captain", &shop.dir);
    let add = |id: &str, summary: &str| {
        let words = ["domain", "add", id, "--summary", summary];
        captain.run(&words)
    };
    let done = add("search", "The index.\nThe words.").ok();
    assert_eq!(done.stdout, "The domain `search` was added.\n");
    let _ = add("mail", "-the mail").ok();
    let words = ["domain", "edit", "mail", "--summary", "The order mail."];
    let _ = captain.run(&words).ok();
    let domains = || captain.run(&["task", "list", "--json"]).ok().json()["domains"].clone();
    let search = json!({ "id": "search", "summary": "The index.\nThe words.", "open": 0 });
    let mail = json!({ "id": "mail", "summary": "The order mail.", "open": 0 });
    assert_eq!(domains(), json!([search, mail]));

    let words = ["track", "add", "words", "--summary", "The words."];
    let more = ["--dir", "/tmp", "--domain", "search"];
    let _ = captain.run(&[&words[..], &more].concat()).ok();
    let before = world.snapshot("~/.local/state/agents-army/sessions");
    for (words, code, text) in [
        (&["domain", "remove", "search"][..], 1, "`words`"),
        (&["domain", "remove", "search1"], 1, "`search`"),
        (
            &["domain", "edit", "nowhere", "--summary", "x"],
            1,
            "nowhere",
        ),
        (&["domain", "add", "mail", "--summary", "x"], 1, "`mail`"),
        (&["domain", "add", "roof", "--summary", ""], 2, "--summary"),
        (&["domain", "add", "Roof", "--summary", "x"], 2, "dashes"),
        (&["domain", "add", "roof"], 2, "--summary"),
        (&["domain", "edit", "mail", "--summary", ""], 2, "--summary"),
        (&["domain", "remove", "mail", "--owner", ""], 2, "--owner"),
    ] {
        let _ = captain.run(words).ends_with(code).error_says(text);
    }
    let after = world.snapshot("~/.local/state/agents-army/sessions");
    assert_eq!(after, before);
    let _ = captain.run(&["domain", "edit", "mail"]).ok();

    let done = captain.run(&["domain", "remove", "mail"]).ok();
    assert_eq!(done.stdout, "The domain `mail` was removed.\n");
    assert_eq!(domains(), json!([search]));
}
