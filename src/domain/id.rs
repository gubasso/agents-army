//! The ids of the items: a letter and a number.

/// The most digits of a number. No program counts so far, and a longer row of digits is
/// something else.
const LONGEST: usize = 15;

/// The number of an id, only in the form that the program prints: `d3`, and not `d03`
/// or `d+3`.
pub fn number_of(letter: char, id: &str) -> Option<u64> {
    let number = id.strip_prefix(letter)?.parse::<u64>().ok()?;
    (format!("{letter}{number}") == id).then_some(number)
}

/// The number in the record of a last number. The record ends with its line, so one that is
/// cut at any place tells no number.
pub fn number_in_the_record(text: &[u8]) -> Option<u64> {
    let digits = text.strip_suffix(b"\n")?;
    let are_digits = !digits.is_empty() && digits.iter().all(u8::is_ascii_digit);
    let digits = std::str::from_utf8(digits).ok().filter(|_| are_digits)?;
    digits.parse().ok()
}

pub fn record_with(number: u64) -> String {
    format!("{number}\n")
}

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

    // VERIFIES questions:answer-goes-to-the-asker
    #[test]
    fn an_id_has_one_form() {
        assert_eq!(number_of('d', "d3"), Some(3));
        assert_eq!(number_of('m', "m40"), Some(40));
        for other in [
            "d03", "d+3", "d-3", "d 3", "d3 ", "D3", "m3", "3", "d", "", "dd3",
        ] {
            assert_eq!(number_of('d', other), None, "{other}");
        }
    }

    // VERIFIES service:damaged-file-stops-only-itself
    #[test]
    fn a_cut_record_tells_no_number() {
        for number in [0, 7, 42, 120_045, u64::MAX] {
            let record = record_with(number);
            assert_eq!(number_in_the_record(record.as_bytes()), Some(number));
            for length in 0..record.len() {
                let cut = &record.as_bytes()[..length];
                assert_eq!(number_in_the_record(cut), None, "{cut:?}");
            }
        }
        for other in [
            "\n",
            "-1\n",
            "+1\n",
            " 1\n",
            "1 \n",
            "4\n2\n",
            "18446744073709551616\n",
        ] {
            assert_eq!(number_in_the_record(other.as_bytes()), None, "{other:?}");
        }
        assert_eq!(number_in_the_record(b"4\0\n"), None);
    }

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
