//! Texts that show safely in one line.

use std::fmt::Write as _;

/// A text in quotes, in the form of TOML and of JSON. No control character is
/// left in it.
pub fn quoted(text: &str) -> String {
    format!("\"{}\"", escaped(text, true))
}

/// A text with each control character in a visible form.
pub fn visible(text: &str) -> String {
    escaped(text, false)
}

/// A text of several lines for a person or a pipe. Only its line ends and its tabs
/// stay as they are.
pub fn lines_of(text: &str) -> String {
    let line = |line: &str| {
        let parts: Vec<String> = line.split('\t').map(visible).collect();
        parts.join("\t") + "\n"
    };
    text.lines().map(line).collect()
}

/// A text for the keyboard of another program. Only a line end and a tab stay of
/// its control characters.
pub fn to_type(text: &str) -> String {
    let mut typed = lines_of(text);
    typed.truncate(typed.trim_end_matches('\n').len());
    typed
}

/// JSON with each control character in its strings as an escape. A reader gets the
/// same values. JSON itself allows the ones from U+007F on, and a terminal can take
/// one as a command.
pub fn visible_json(json: &str) -> String {
    let mut shown = String::with_capacity(json.len());
    for sign in json.chars() {
        if sign.is_control() {
            let _ = write!(shown, "\\u{:04x}", u32::from(sign));
        } else {
            shown.push(sign);
        }
    }
    shown
}

fn escaped(text: &str, in_quotes: bool) -> String {
    let mut shown = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '"' | '\\' if in_quotes => shown.extend(['\\', sign]),
            '\n' => shown.push_str("\\n"),
            '\t' => shown.push_str("\\t"),
            '\r' => shown.push_str("\\r"),
            sign if sign.is_control() => {
                let _ = write!(shown, "\\u{:04x}", u32::from(sign));
            }
            sign => shown.push(sign),
        }
    }
    shown
}

/// The words of a command as a user can type them.
pub fn in_a_shell(words: &[String]) -> String {
    // No word of a command holds a NUL character.
    shlex::try_join(words.iter().map(String::as_str)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES messages:message-never-answers-a-prompt
    #[test]
    fn a_typed_text_holds_no_key() {
        let text = "a\tb\u{1b}[201~\r\u{3}\u{9b}\u{7f}\r\nc\n\n";
        let typed = "a\tb\\u001b[201~\\r\\u0003\\u009b\\u007f\nc";
        assert_eq!(to_type(text), typed);
    }

    #[test]
    fn json_keeps_its_values_and_shows_no_control_character() {
        let value = "a\u{1b}[0m\n\u{7f}\u{80}\u{9b}2J\u{9f}\u{a0}é".to_owned();
        let json = visible_json(&serde_json::to_string(&value).unwrap());
        assert!(json.contains(r"\u007f\u0080\u009b2J\u009f"), "{json}");
        assert!(!json.contains(char::is_control), "{json}");
        assert_eq!(serde_json::from_str::<String>(&json).unwrap(), value);
    }

    #[test]
    fn no_control_character_is_left() {
        assert_eq!(
            quoted("a\"b\\c\n\u{1b}[0m\u{9b}"),
            r#""a\"b\\c\n\u001b[0m\u009b""#
        );
        assert_eq!(visible("a\"b\u{7f}"), "a\"b\\u007f");
    }
}
