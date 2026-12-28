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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_control_character_is_left() {
        assert_eq!(
            quoted("a\"b\\c\n\u{1b}[0m\u{9b}"),
            r#""a\"b\\c\n\u001b[0m\u009b""#
        );
        assert_eq!(visible("a\"b\u{7f}"), "a\"b\\u007f");
    }
}
