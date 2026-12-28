//! The version of an outside program.

use std::fmt;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

/// A code for a terminal, such as the one of a color. It is no part of the text.
static CODE: LazyLock<Regex> = LazyLock::new(|| {
    let with_numbers = r"(?:\x1b\[|\x{9b})[0-?]*[ -/]*[@-~]";
    let with_a_text = r"(?s:\x1b[\]PX^_].*?(?:\x07|\x1b\\|\x{9c}|\z))";
    let short = r"\x1b[ -/]*[0-~]";
    expression(&format!("{with_numbers}|{with_a_text}|{short}"))
});

/// The word of a version. Letters can follow the numbers with no sign between
/// them only where nothing else has that form: after three numbers, as in
/// `1.2.3rc1`, or after two with a number of their own, as in `9.6p1`. So `64bit`,
/// `1.5s`, and `3f2a9c` are no versions.
static WORD: LazyLock<Regex> = LazyLock::new(|| {
    let alone = r"([0-9]+(?:\.[0-9]+)*)\.*";
    let after_three = r"([0-9]+(?:\.[0-9]+){2,})\.?[A-Za-z].*";
    let after_two = r"([0-9]+\.[0-9]+)[A-Za-z]+[0-9]+(?:\..*)?";
    expression(&format!("^[vV]?(?:{alone}|{after_three}|{after_two})$"))
});

#[expect(clippy::expect_used, reason = "a unit test reads each expression")]
fn expression(text: &str) -> Regex {
    Regex::new(text).expect("the text is a regular expression")
}

/// The numbers of a version, such as 2.1.335. A word after them, such as `-rc1`,
/// does not count.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Version(Vec<u64>);

impl Version {
    /// The first version in a text, such as the output of `robin --version`. A
    /// number with a dot goes before one without.
    pub fn find(text: &str) -> Option<Self> {
        let text = CODE.replace_all(text, "");
        let words = text.split(|one: char| !one.is_ascii_alphanumeric() && one != '.');
        let all: Vec<Self> = words.filter_map(Self::of_a_word).collect();
        let with_a_dot = all.iter().find(|version| version.0.len() > 1);
        with_a_dot.or_else(|| all.first()).cloned()
    }

    fn of_a_word(word: &str) -> Option<Self> {
        let parts = WORD.captures(word)?;
        let numbers = parts.iter().skip(1).flatten().next()?;
        let numbers: Result<Vec<u64>, _> = numbers.as_str().split('.').map(str::parse).collect();
        numbers.ok().map(Self)
    }

    /// Whether this version is the lowest one that works, or a later one. A
    /// missing number is 0.
    pub fn is_at_least(&self, lowest: &Self) -> bool {
        let length = self.0.len().max(lowest.0.len());
        let whole = |version: &Self| {
            let mut numbers = version.0.clone();
            numbers.resize(length, 0);
            numbers
        };
        whole(self) >= whole(lowest)
    }
}

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::find(&text).ok_or("the text holds no version")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let numbers: Vec<String> = self.0.iter().map(u64::to_string).collect();
        out.write_str(&numbers.join("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_found_in_the_output_of_a_program() {
        for (text, expected) in [
            ("2.1.335 (Robin Code)\n", Some("2.1.335")),
            ("robin-cli 0.133.0", Some("0.133.0")),
            ("robin v1.2.3-rc1", Some("1.2.3")),
            ("robin 1.2.3rc1", Some("1.2.3")),
            ("Robin 2, build 4.0.1.", Some("4.0.1")),
            ("robin 7", Some("7")),
            ("robin 9.6p1", Some("9.6")),
            ("robin 2.0rc1.dev3", Some("2.0")),
            ("robin V1.2", Some("1.2")),
            ("robin2 is here", None),
            ("robin build 3f2a9c", None),
            ("robin 64bit, version 2", Some("2")),
            ("ready in 1.5s, version 2", Some("2")),
            ("", None),
            ("99999999999999999999999.1", None),
        ] {
            let found = Version::find(text).map(|version| version.to_string());
            assert_eq!(found.as_deref(), expected, "{text}");
        }
    }

    #[test]
    fn a_code_for_a_terminal_is_no_part_of_a_version() {
        for text in [
            "\u{1b}[32m1.3.9\u{1b}[0m\n",
            "\u{1b}[1m1.3.9\u{1b}(B\u{1b}[m",
            "robin \u{1b}[38;5;10m1.\u{1b}[1m3.9\u{1b}[0m",
            "\u{9b}32m1.3.9\u{9b}0m",
            "\u{1b}]0;robin 7.7\u{7}1.3.9",
            "\u{1b}]8;;https://robin.example/7.7\u{1b}\\1.3.9\u{1b}]8;;\u{1b}\\",
        ] {
            let found = Version::find(text).map(|version| version.to_string());
            assert_eq!(found.as_deref(), Some("1.3.9"), "{text:?}");
        }
        assert_eq!(Version::find("\u{1b}[32mrobin\u{1b}[0m"), None);
    }

    #[test]
    fn the_numbers_of_a_version_count_one_after_the_other() {
        let is_enough = |own: &str, lowest: &str| {
            let [own, lowest] = [own, lowest].map(|text| Version::find(text).unwrap());
            own.is_at_least(&lowest)
        };
        assert!(is_enough("2.1.335", "2.1.335"));
        assert!(is_enough("2.10.0", "2.9.9"));
        assert!(is_enough("2.0", "2.0.0"));
        assert!(is_enough("3", "2.1.335"));
        assert!(!is_enough("2.1.99", "2.1.335"));
        assert!(!is_enough("2.1", "2.1.1"));
    }
}
