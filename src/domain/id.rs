//! The ids of the items: a letter and a number.

/// The most digits of a number. No program counts so far, and a longer row of digits is
/// something else.
const LONGEST: usize = 15;

/// The highest number that stands behind a letter in a text, such as 12 for `d12`. A part
/// of another word, such as of a hash, does not count.
pub fn highest_number(letter: char, text: &str) -> Option<u64> {
    let mut highest = None;
    let mut before = ' ';
    for (place, sign) in text.char_indices() {
        let is_in_a_word = before.is_alphanumeric() || matches!(before, '_' | '-');
        before = sign;
        if sign != letter || is_in_a_word {
            continue;
        }
        let rest = &text[place + sign.len_utf8()..];
        let end = rest.find(|sign: char| !sign.is_ascii_digit());
        let (digits, rest) = rest.split_at(end.unwrap_or(rest.len()));
        let goes_on = rest.starts_with(|sign: char| sign.is_alphanumeric() || sign == '_');
        if digits.len() <= LONGEST && !goes_on {
            highest = highest.max(digits.parse().ok());
        }
    }
    highest
}

/// The text of a JSON file with a space in the place of each escape, so that no letter of
/// an escape stands at a word.
pub fn without_escapes(json: &str) -> String {
    let mut text = String::with_capacity(json.len());
    let mut signs = json.chars();
    while let Some(sign) = signs.next() {
        if sign != '\\' {
            text.push(sign);
            continue;
        }
        text.push(' ');
        if signs.next() == Some('u') {
            let _ = signs.nth(3);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES service:damaged-file-stops-only-itself
    #[test]
    fn only_a_whole_id_counts() {
        for (text, highest) in [
            ("d7", Some(7)),
            ("`d7`, d12 and (d9).", Some(12)),
            ("# d3: a title\nd4.md", Some(4)),
            ("\u{2014}d5\u{2014}", Some(5)),
            ("m12 D12 d 12 d", None),
            ("d12f d733c87 fd12 _d12 d12_ ed12 captain-d12", None),
            ("d1234567890123456", None),
            ("", None),
        ] {
            assert_eq!(highest_number('d', text), highest, "{text}");
        }
        let json = r#"{"text":"one\nd8\ttwo \u001bd9 \\d6"}"#;
        assert_eq!(highest_number('d', &without_escapes(json)), Some(9));
    }
}
