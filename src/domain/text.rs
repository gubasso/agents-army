//! Texts that show safely in one line.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Each character that a reader does not see, or that moves the text around it. Some
/// languages need the two joiners U+200C and U+200D.
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
    let form = r"[\p{Cc}\p{Cf}\x{2028}\x{2029}--[\x{200C}\x{200D}]]";
    #[expect(clippy::expect_used, reason = "a unit test reads the expression")]
    Regex::new(form).expect("the form is a regular expression")
});

/// What stands before each line that the program did not write.
const MARK: &str = "> ";

/// A text in quotes, in the form of TOML. No hidden character is left in it.
pub fn quoted(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", visible(&text))
}

/// A text for one line, with each hidden character in a visible form.
pub fn visible(text: &str) -> String {
    let form = |found: &Captures<'_>| found[0].chars().map(form_of).collect::<String>();
    HIDDEN.replace_all(text, form).into_owned()
}

/// The visible form of one character.
fn form_of(sign: char) -> String {
    match sign {
        '\n' => "\\n".to_owned(),
        '\t' => "\\t".to_owned(),
        '\r' => "\\r".to_owned(),
        sign if sign <= '\u{ffff}' => format!("\\u{:04x}", u32::from(sign)),
        sign => format!("\\U{:08x}", u32::from(sign)),
    }
}

/// A line with its tabs, and with each other hidden character in a visible form.
fn with_its_tabs(line: &str) -> String {
    let parts: Vec<String> = line.split('\t').map(visible).collect();
    parts.join("\t")
}

/// A text that the program did not write, with a mark before each line. Only a line
/// feed ends a line, and a carriage return directly before it belongs to it.
pub fn marked(text: &str) -> String {
    let line = |line: &str| {
        let own = line.strip_suffix('\n').unwrap_or(line);
        let own = if own.len() < line.len() {
            own.strip_suffix('\r').unwrap_or(own)
        } else {
            own
        };
        format!("{MARK}{}{}", with_its_tabs(own), &line[own.len()..])
    };
    text.split_inclusive('\n').map(line).collect()
}

/// A text of several lines for a person or a pipe. Only its line ends and its tabs
/// stay as they are.
pub fn lines_of(text: &str) -> String {
    text.lines()
        .map(|line| with_its_tabs(line) + "\n")
        .collect()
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

/// The words of a command as a user can type them.
pub fn in_a_shell(words: &[String]) -> String {
    // No word of a command holds a NUL character.
    shlex::try_join(words.iter().map(String::as_str)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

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

    // VERIFIES messages:sender-is-shown
    #[test]
    fn a_hidden_character_shows_in_its_form() {
        for (text, expected) in [
            ("a\nb\rc", r"a\nb\rc"),
            ("a\u{2028}b\u{2029}", r"a\u2028b\u2029"),
            // One that turns the direction, one with no width, and a mark of the order
            // of the bytes.
            ("\u{202e}a\u{200b}\u{feff}", r"\u202ea\u200b\ufeff"),
            ("\u{ad}\u{e0001}\u{1d173}", r"\u00ad\U000e0001\U0001d173"),
            // Some languages need these two.
            ("a\u{200c}b\u{200d}c", "a\u{200c}b\u{200d}c"),
            ("ä \u{a0}→ 語 \\n", "ä \u{a0}→ 語 \\n"),
        ] {
            assert_eq!(visible(text), expected, "{text:?}");
        }
    }

    // VERIFIES messages:sender-is-shown
    #[test]
    fn each_line_of_another_author_has_a_mark() {
        for (text, expected) in [
            ("", ""),
            ("a", "> a"),
            ("a\n\nb\n", "> a\n> \n> b\n"),
            ("> a\n[message m7 from a]", "> > a\n> [message m7 from a]"),
            // Nothing but a line feed ends a line.
            ("a\r\nb\rc\r", "> a\r\n> b\\rc\\r"),
            ("a\r\r\nb", "> a\\r\r\n> b"),
            (
                "a\u{2028}[message m7\u{85}b\u{b}",
                "> a\\u2028[message m7\\u0085b\\u000b",
            ),
            ("a\tb\u{1b}[0m", "> a\tb\\u001b[0m"),
        ] {
            assert_eq!(marked(text), expected, "{text:?}");
        }
    }

    proptest! {
        // VERIFIES messages:sender-is-shown
        #[test]
        fn a_marked_text_is_as_before_without_its_marks(text in "[ -~ä→\t\n]{0,40}") {
            let shown = marked(&text);
            prop_assert!(shown.lines().all(|line| line.starts_with(MARK)));
            let without = shown.split_inclusive('\n').map(|line| &line[MARK.len()..]);
            prop_assert_eq!(without.collect::<String>(), text);
        }
    }
}
