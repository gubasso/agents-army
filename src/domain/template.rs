//! The arguments of a profile, with a word in braces for each value.

/// A word in braces and its value, such as `name` for `{name}`.
pub type Word<'a> = (&'a str, &'a str);

/// The command with each value in the place of its word. A value stays inside
/// its argument, and a word inside a value stays a text.
pub fn fill(command: &[String], words: &[Word<'_>]) -> Vec<String> {
    command.iter().map(|part| fill_one(part, words)).collect()
}

/// A text of JSON with a value in the place of its word. The value becomes the
/// content of a JSON string.
pub fn fill_json(text: &str, (word, value): Word<'_>) -> String {
    let quoted = serde_json::Value::from(value).to_string();
    // The template holds the quotes of the string itself.
    let inner = &quoted[1..quoted.len() - 1];
    fill_one(text, &[(word, inner)])
}

fn fill_one(text: &str, words: &[Word<'_>]) -> String {
    let mut filled = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        filled.push_str(&rest[..start]);
        rest = &rest[start..];
        let found = words.iter().find_map(|(word, value)| {
            let after = rest[1..].strip_prefix(word)?.strip_prefix('}')?;
            Some((value, after))
        });
        if let Some((value, after)) = found {
            filled.push_str(value);
            rest = after;
        } else {
            filled.push('{');
            rest = &rest[1..];
        }
    }
    filled + rest
}

/// The filled form of a command, with more options. A word in such an option
/// stays a text. The result is `None` where no place is right.
pub fn with_options(command: &[String], filled: &[String], more: &[String]) -> Option<Vec<String>> {
    if more.is_empty() {
        return Some(filled.to_vec());
    }
    let (before, after) = filled.split_at_checked(place_of_more(command)?)?;
    Some([before, more, after].concat())
}

/// Whether a command has a place for more options.
pub fn takes_more(command: &[String]) -> bool {
    place_of_more(command).is_some()
}

/// The place where more options cannot take the message as a value: before the
/// `--` in front of the message, or else before the last option that holds its
/// own value. Without a message, it is the end.
fn place_of_more(command: &[String]) -> Option<usize> {
    let Some(message) = command.iter().position(|part| part.contains("{message}")) else {
        return Some(command.len());
    };
    // An option that holds the message separates it.
    if command[message].starts_with('-') {
        return Some(message);
    }
    let before = &command[..message];
    if before.last().is_some_and(|part| part == "--") {
        return Some(message - 1);
    }
    // The words up to another `--` belong to a wrapper.
    let own = before.iter().rposition(|part| part == "--");
    let own = own.map_or(0, |end| end + 1);
    let holds_its_value = |part: &String| part.starts_with("--") && part.contains('=');
    let last = before.get(own..)?.iter().rposition(holds_its_value)?;
    Some(own + last)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|word| (*word).to_owned()).collect()
    }

    // VERIFIES messages:message-arrives-once
    #[test]
    fn a_value_in_json_changes_none_of_its_fields() {
        let form = r#"{ "context": "{message}", "other": "{reason}" }"#;
        for text in [
            "plain",
            "\"",
            "\\",
            "\", \"other\": \"x",
            "{message} {reason}\n\u{1b}[201~\r\t\0",
        ] {
            let filled = fill_json(form, ("message", text));
            let filled: serde_json::Value = serde_json::from_str(&filled).unwrap();
            assert_eq!(filled["context"], text);
            assert_eq!(filled["other"], "{reason}");
        }
    }

    #[test]
    fn a_value_replaces_its_word_and_stays_one_argument() {
        let command = words(&[
            "robin",
            "--name={name}",
            "{message}",
            "{other}{",
            "{name}{name}",
        ]);
        let values = [("name", "a c"), ("message", "--x {name} $(y)")];
        assert_eq!(
            fill(&command, &values),
            [
                "robin",
                "--name=a c",
                "--x {name} $(y)",
                "{other}{",
                "a ca c"
            ]
        );
    }

    #[test]
    fn more_options_stand_before_the_message() {
        let more = words(&["--fast"]);
        for (command, expected) in [
            (
                &["r", "-a", "--", "{message}"][..],
                &["r", "-a", "--fast", "--", "{message}"][..],
            ),
            (
                &["r", "--say={message}"],
                &["r", "--fast", "--say={message}"],
            ),
            (
                &["w", "--x=1", "--", "--a=1", "--b=2", "c", "{message}"],
                &[
                    "w",
                    "--x=1",
                    "--",
                    "--a=1",
                    "--fast",
                    "--b=2",
                    "c",
                    "{message}",
                ],
            ),
            (&["--a=1", "{message}"], &["--fast", "--a=1", "{message}"]),
            (&["--", "{message}"], &["--fast", "--", "{message}"]),
            (&["w", "--", "r", "-a"], &["w", "--", "r", "-a", "--fast"]),
        ] {
            let command = words(command);
            let filled = with_options(&command, &command, &more);
            assert_eq!(filled, Some(words(expected)));
        }
    }

    #[test]
    fn without_a_right_place_no_option_gets_lost() {
        for command in [
            &["r", "{message}"][..],
            &["r", "-a", "{message}"],
            &["w", "--x=1", "--", "-a", "{message}"],
        ] {
            let command = words(command);
            assert_eq!(with_options(&command, &command, &words(&["--fast"])), None);
            assert_eq!(with_options(&command, &command, &[]), Some(command));
        }
    }

    proptest! {
        #[test]
        fn a_text_with_no_word_stays(text in "\\PC*|[{}a-z]*") {
            let command = [text];
            prop_assert_eq!(fill(&command, &[("NAME", "x")]), command);
        }
    }
}
