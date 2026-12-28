//! A duration in the configuration, such as `90s`, `30m`, or `2h`.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Duration(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a duration is a number above 0 with `s`, `m`, or `h`")]
pub struct NoDuration;

impl Duration {
    pub fn from_minutes(minutes: NonZeroU32) -> Self {
        Self(format!("{minutes}m"))
    }

    pub fn parse(text: &str) -> Result<Self, NoDuration> {
        let unit = match text.chars().last() {
            Some('s') => 1,
            Some('m') => 60,
            Some('h') => 3600,
            _ => return Err(NoDuration),
        };
        let number = &text[..text.len() - 1];
        // `parse` takes a sign too.
        if !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(NoDuration);
        }
        let seconds = number
            .parse::<u64>()
            .ok()
            .and_then(|number| number.checked_mul(unit));
        if seconds.is_none_or(|seconds| seconds == 0) {
            return Err(NoDuration);
        }
        Ok(Self(text.to_owned()))
    }
}

impl TryFrom<String> for Duration {
    type Error = NoDuration;

    fn try_from(text: String) -> Result<Self, NoDuration> {
        Self::parse(&text)
    }
}

impl From<Duration> for String {
    fn from(duration: Duration) -> Self {
        duration.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_with_a_unit_is_a_duration() {
        for text in ["1s", "90s", "30m", "2h", "010m"] {
            assert!(Duration::parse(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn each_other_text_is_no_duration() {
        for text in [
            "",
            "s",
            "10",
            "0s",
            "00h",
            "-1s",
            "+1s",
            "1.5h",
            "1 h",
            "1h30m",
            "1d",
            "10M",
            "é",
            "18446744073709551616s",
            "18446744073709551615h",
        ] {
            assert_eq!(Duration::parse(text), Err(NoDuration), "{text}");
        }
    }
}
