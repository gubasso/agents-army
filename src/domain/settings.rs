//! Whether a file of an agent holds the text that its profile gives.

use serde_json::Value;

/// Whether the file holds all of the wanted text. In JSON and TOML, the values
/// count and not their form, and the file can hold more.
pub fn holds(file: &str, wanted: &str) -> bool {
    let values = |text: &str| {
        let json = || serde_json::from_str::<Value>(text).ok();
        json().or_else(|| toml::from_str::<Value>(text).ok())
    };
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
