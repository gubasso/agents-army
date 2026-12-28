//! The version of an outside program.

use std::fmt;

/// The numbers of a version, such as 2.1.335. A word after them, such as `-rc1`,
/// does not count.
#[derive(Clone, Debug)]
pub struct Version(Vec<u64>);

impl Version {
    /// The first version in a text, such as the output of `robin --version`. A
    /// number with a dot goes before one without.
    pub fn find(text: &str) -> Option<Self> {
        let words = text.split(|one: char| !one.is_ascii_alphanumeric() && one != '.');
        let all: Vec<Self> = words.filter_map(Self::of_a_word).collect();
        let with_a_dot = all.iter().find(|version| version.0.len() > 1);
        with_a_dot.or_else(|| all.first()).cloned()
    }

    fn of_a_word(word: &str) -> Option<Self> {
        let word = word.strip_prefix('v').unwrap_or(word);
        let numbers = word.trim_end_matches('.').split('.');
        let numbers: Result<Vec<u64>, _> = numbers.map(str::parse).collect();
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
            ("Robin 2, build 4.0.1.", Some("4.0.1")),
            ("robin 7", Some("7")),
            ("robin2 is here", None),
            ("", None),
            ("99999999999999999999999.1", None),
        ] {
            let found = Version::find(text).map(|version| version.to_string());
            assert_eq!(found.as_deref(), expected, "{text}");
        }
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
