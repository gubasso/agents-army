//! Whether a file of an agent holds the text that its profile gives.

use serde_json::Value;

/// The part of a text that calls the program.
const CALL: &str = "agents-army event";

/// Whether the file holds each call of `agents-army event` of the wanted text at its
/// place. A text that is no JSON and no TOML counts only as a whole.
pub fn holds_the_calls(file: &str, wanted: &str) -> bool {
    match (values(file), values(wanted)) {
        (Some(file), Some(wanted)) => covers_the_calls(&file, &wanted),
        _ => file.contains(wanted.trim()),
    }
}

fn covers_the_calls(own: &Value, wanted: &Value) -> bool {
    match (own, wanted) {
        _ if !has_a_call(wanted) => true,
        (Value::Object(own), Value::Object(wanted)) => wanted.iter().all(|(name, wanted)| {
            let is_covered = |own| covers_the_calls(own, wanted);
            !has_a_call(wanted) || own.get(name).is_some_and(is_covered)
        }),
        (Value::Array(own), Value::Array(wanted)) => wanted.iter().all(|wanted| {
            !has_a_call(wanted) || own.iter().any(|own| covers_the_calls(own, wanted))
        }),
        // The user can put more around the call, such as the full path of the program.
        (Value::String(own), Value::String(wanted)) => own.contains(wanted),
        _ => false,
    }
}

fn has_a_call(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(CALL),
        Value::Array(all) => all.iter().any(has_a_call),
        Value::Object(all) => all.values().any(has_a_call),
        _ => false,
    }
}

fn values(text: &str) -> Option<Value> {
    let json = serde_json::from_str::<Value>(text).ok();
    json.or_else(|| toml::from_str::<Value>(text).ok())
}

/// Whether the file holds all of the wanted text. In JSON and TOML, the values
/// count and not their form, and the file can hold more.
pub fn holds(file: &str, wanted: &str) -> bool {
    match (values(file), values(wanted)) {
        (Some(file), Some(wanted)) => covers(&file, &wanted),
        _ => file.contains(wanted.trim()),
    }
}

fn covers(own: &Value, wanted: &Value) -> bool {
    match (own, wanted) {
        (Value::Object(own), Value::Object(wanted)) => wanted
            .iter()
            .all(|(name, wanted)| own.get(name).is_some_and(|own| covers(own, wanted))),
        (Value::Array(own), Value::Array(wanted)) => wanted
            .iter()
            .all(|wanted| own.iter().any(|own| covers(own, wanted))),
        _ => own == wanted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WANTED: &str =
        r#"{"hooks": {"Stop": [{"hooks": [{"command": "agents-army event x"}]}]}}"#;

    #[test]
    fn a_file_can_hold_more_than_the_text() {
        let own = r#"{"theme": "dark", "hooks": {"Start": [],
            "Stop": [{"hooks": [{"command": "beep"}, {"command": "agents-army event x"}]}]}}"#;
        assert!(holds(own, WANTED));
        assert!(holds(
            "a = 1\nb = [2, 3]\n[c]\nd = 'x'",
            "b = [3]\n\n[c]\nd = \"x\"\n"
        ));
        let program = "\nexport default function () {}\n";
        assert!(holds(&format!("// mine\n{program}// more"), program));
    }

    // VERIFIES doctor:category-runs-alone
    #[test]
    fn only_a_missing_call_is_a_missing_call() {
        let wanted = r#"{"hooks": {"Start": [{"hooks": [{"command": "agents-army event a"},
            {"command": "agents-army message wait", "timeout": 7}]}],
            "Stop": [{"matcher": "x", "hooks": [{"command": "agents-army event b"}]}]}}"#;
        let own = r#"{"hooks": {"Start": [{"hooks": [{"command": "/bin/agents-army event a"}]}],
            "Stop": [{"hooks": [{"command": "beep"}, {"command": "agents-army event b"}]}]}}"#;
        assert!(holds_the_calls(own, wanted) && !holds(own, wanted));
        for less in [
            own.replace("event b", "event c"),
            own.replace("Stop", "Stopped"),
            "{}".to_owned(),
            "[]".to_owned(),
            String::new(),
            own.replace("}}", "}"),
        ] {
            assert!(!holds_the_calls(&less, wanted), "{less}");
        }
        let program = "spawn(\"agents-army\", [\"event\", kind])";
        assert!(holds_the_calls(&format!("// mine\n{program}"), program));
        assert!(!holds_the_calls("// mine", program));
    }

    #[test]
    fn a_missing_part_counts() {
        for own in [
            "",
            "{}",
            r#"{"hooks": {"Stop": []}}"#,
            r#"{"hooks": {"Stop": [{"hooks": [{"command": "beep"}]}]}}"#,
            r#"{"hooks": {"Start": [{"hooks": [{"command": "agents-army event x"}]}]}}"#,
            "{\"hooks\": ",
        ] {
            assert!(!holds(own, WANTED), "{own}");
        }
        assert!(!holds("export default 1", "export default function () {}"));
    }
}
