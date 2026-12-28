//! Finds a token, a key, or a password in a text.

use std::sync::LazyLock;

use regex::{Regex, RegexSet};

/// The forms of the known tokens, and the usual places of a password.
const FORMS: [&str; 15] = [
    r"\bgh[pousr]_[A-Za-z0-9]{30,}",
    r"\bgithub_pat_[A-Za-z0-9_]{22,}",
    r"\bgl[a-z]{2,5}-[A-Za-z0-9_-]{20,}",
    r"\b(sk|pk|rk)-[A-Za-z0-9_-]{20,}",
    r"\b(sk|rk)_(live|test)_[A-Za-z0-9]{16,}",
    r"\b(AKIA|ASIA)[0-9A-Z]{16}\b",
    r"\bxox[a-z]-[A-Za-z0-9-]{10,}",
    r"\bAIza[A-Za-z0-9_-]{35}",
    r"\bnpm_[A-Za-z0-9]{36}",
    r"\bpypi-[A-Za-z0-9_-]{50,}",
    r"\bhf_[A-Za-z0-9]{30,}",
    r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+",
    r"-----BEGIN [A-Z ]*PRIVATE KEY",
    // The password in an address, such as `https://me:password@example.com`.
    r"://[^/\s:@]*:[^/\s@$<{][^/\s@]*@",
    r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{16,}",
];

static KNOWN: LazyLock<RegexSet> = LazyLock::new(|| {
    #[expect(clippy::expect_used, reason = "a unit test reads each expression")]
    RegexSet::new(FORMS).expect("each form is a regular expression")
});

/// A name that says what its value is, with that value: `password=…`,
/// `--api-key …`. A path, a variable, and a placeholder stand for a value that is
/// elsewhere.
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    let names = "password|passwd|passphrase|token|secret|api[_-]?key|access[_-]?key";
    let form = format!(
        r#"(?i)(?<before>[a-z0-9_.-]*?)({names})(?<sign>["']?\s*[=:]\s*|\s+)["']?(?<value>[^\s"'$<{{/~][^\s"']*)"#
    );
    #[expect(clippy::expect_used, reason = "a unit test reads the expression")]
    Regex::new(&form).expect("the form is a regular expression")
});

/// The first words of an option that takes no value, such as `--no-password`.
const SWITCHES: [&str; 12] = [
    "no", "show", "hide", "print", "skip", "without", "enable", "disable", "ask", "prompt",
    "allow", "require",
];

/// The length from which the value of a name counts, where the name is no option.
const LONG: usize = 6;

/// The length from which a value after `=` counts also for an option that takes
/// none, because no usual word such as `always` is so long.
const VERY_LONG: usize = 12;

/// Whether a text holds a secret.
pub fn is_in(text: &str) -> bool {
    KNOWN.is_match(text) || has_a_named_one(text)
}

fn has_a_named_one(text: &str) -> bool {
    let mut start = 0;
    while let Some(found) = NAMED.captures_at(text, start) {
        let (before, sign, value) = (&found["before"], &found["sign"], &found["value"]);
        let is_joined = sign.contains(['=', ':']);
        let length = value.chars().count();
        let is_long = is_joined && length >= LONG;
        let is_very_long = is_joined && length >= VERY_LONG;
        let is_secret = if before.starts_with('-') {
            let first = before.trim_start_matches('-').split(['-', '_', '.']).next();
            let is_switch = first.is_some_and(|first| {
                SWITCHES
                    .iter()
                    .any(|switch| first.eq_ignore_ascii_case(switch))
            });
            is_very_long || (!is_switch && (is_long || !value.starts_with('-')))
        } else {
            is_long
        };
        if is_secret {
            return true;
        }
        // The value can be the next name.
        start = found
            .name("value")
            .map_or(text.len(), |value| value.start());
    }
    false
}

/// Whether a list of words holds a secret, also as an option and its value.
pub fn is_in_words(words: &[&str]) -> bool {
    let pairs = words.windows(2).filter(|pair| {
        let option = pair[0].split_whitespace().next_back().unwrap_or_default();
        option.starts_with('-') && !option.contains('=') && !pair[1].starts_with('-')
    });
    words.iter().any(|word| is_in(word))
        || pairs.map(|pair| pair.join(" ")).any(|pair| is_in(&pair))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The parts stand apart, so that this file holds no token.
    const TAIL: &str = "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo";

    #[test]
    fn a_known_token_is_a_secret() {
        for start in ["ghp_", "github_pat_", "glpat-", "sk-ant-", "npm_", "hf_"] {
            assert!(is_in(&format!("--model={start}{TAIL}")), "{start}");
        }
        assert!(is_in(&["-----BEGIN OPENSSH ", "PRIVATE KEY-----"].concat()));
    }

    #[test]
    fn a_password_is_a_secret() {
        for text in [
            ["https://me:", "hunter2", "@example.com"].concat(),
            ["--password=", "hunter2"].concat(),
            ["API_KEY: ", "0123456789"].concat(),
            ["Authorization: Bearer ", TAIL].concat(),
        ] {
            assert!(is_in(&text), "{text}");
        }
        for option in [
            "--password",
            "--token",
            "-token",
            "--db-password",
            "--api-key",
        ] {
            for value in ["a", "abc12", "abcdef0123456789"] {
                for text in [
                    format!("{option}={value}"),
                    format!("deploy {option} {value}"),
                    format!("deploy {option}  '{value}' --fast"),
                ] {
                    assert!(is_in(&text), "{text}");
                }
                assert!(is_in_words(&[option, value]), "{option} {value}");
                let start = format!("deploy {option}");
                assert!(is_in_words(&[&start, value]), "{start} {value}");
            }
        }
    }

    #[test]
    fn an_option_without_a_value_is_no_secret() {
        for option in [
            "--no-password",
            "--no-db-password",
            "--NO-PASSWORD",
            "-no-password",
            "--show-token",
            "--print-access-key",
            "--skip-secret",
            "--ask-token",
            "--enable-token",
        ] {
            for value in ["x", "mydb", "a-long-database"] {
                assert!(!is_in_words(&[option, value]), "{option} {value}");
                assert!(
                    !is_in(&format!("psql {option} {value}")),
                    "{option} {value}"
                );
                let start = format!("psql {option}");
                assert!(!is_in_words(&[&start, value]), "{start} {value}");
            }
            assert!(!is_in(&format!("{option}=always")), "{option}");
            // Such a long value after `=` is no word for yes or no.
            assert!(!is_in(&format!("{option}=abcdef01234")), "{option}");
            assert!(is_in(&format!("{option}=abcdef012345")), "{option}");
            assert!(
                is_in(&format!("psql {option}=abcdef0123456789 x")),
                "{option}"
            );
            // A secret after it still counts.
            assert!(is_in(&format!("psql {option} --token abc")), "{option}");
            assert!(is_in(&format!("psql {option} token=abcdef")), "{option}");
            assert!(is_in_words(&[option, "--token", "abc"]), "{option}");
        }
        // Only the whole first word says that an option takes no value.
        for option in ["--node-token", "--notes-password", "--db-no-password"] {
            assert!(is_in_words(&[option, "abc"]), "{option}");
        }
    }

    #[test]
    fn a_plain_value_is_no_secret() {
        for text in [
            "claude",
            "--model=opus",
            "--max-tokens=200000",
            "--token-file=/run/token",
            "--password=$PASSWORD",
            "--password $PASSWORD",
            "deploy --token --verbose",
            "deploy --max-tokens 5",
            "deploy --token-file key",
            "deploy --token",
            "--secret=/run/secrets/one",
            "https://example.com:8080/a@b",
            "SSH_AUTH_SOCK",
            "~/Projects/token",
        ] {
            assert!(!is_in(text), "{text}");
        }
        assert!(!is_in_words(&["--token", "--verbose"]));
        assert!(!is_in_words(&["token", "0123456789"]));
    }
}
