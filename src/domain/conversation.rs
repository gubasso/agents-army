//! The file of a conversation: one JSON object in each line.

use serde_json::Value;

/// The value of a field such as `usage.input_tokens`.
pub fn field<'a>(entry: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(entry, |value, name| value.get(name))
}

/// The fields that tell who wrote an entry, and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub author: String,
    /// The values of `author` for the user, and for the agent.
    pub user: Vec<String>,
    pub agent: Vec<String>,
    pub text: String,
    /// An entry where one of these fields is true does not count.
    pub skip: Vec<String>,
}

/// How far the first turn of a conversation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The file does not hold the first message.
    NotHere,
    /// Nothing follows the first message.
    Waits,
    /// The agent wrote something after it.
    Answers,
    /// The user wrote the next text, so the first turn is over.
    IsOver,
}

/// Look for the progress of a conversation whose first message holds `mark`.
/// Without a form, nobody knows who wrote an entry.
pub fn progress(text: &str, mark: &str, form: Option<&Form>) -> Progress {
    let quoted = Value::from(mark).to_string();
    // The mark stands inside a longer text of JSON.
    let mark = quoted.trim_matches('"');
    let mut lines = text.lines();
    if !lines.any(|line| line.contains(mark)) {
        return Progress::NotHere;
    }
    let Some(form) = form else {
        let goes_on = lines.any(|line| !line.trim().is_empty());
        return if goes_on {
            Progress::Answers
        } else {
            Progress::Waits
        };
    };
    let mut progress = Progress::Waits;
    // The agent can write the last line just now.
    for entry in lines.filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
        let author = field(&entry, &form.author).and_then(Value::as_str);
        let is_one = |all: &[String]| author.is_some_and(|own| all.iter().any(|one| one == own));
        if !form.counts(&entry) {
            continue;
        }
        if is_one(&form.user) {
            return Progress::IsOver;
        }
        if is_one(&form.agent) {
            progress = Progress::Answers;
        }
    }
    progress
}

impl Form {
    /// Whether an entry has a text, and is no summary of the agent.
    fn counts(&self, entry: &Value) -> bool {
        let is_true = |path: &String| field(entry, path) == Some(&Value::Bool(true));
        let has_text = |value: &Value| value.as_str().is_some_and(|text| !text.is_empty());
        let text = field(entry, &self.text);
        let has_a_text = text.is_some_and(|text| match text {
            Value::Array(parts) => parts
                .iter()
                .any(|part| part.get("text").is_some_and(has_text)),
            text => has_text(text),
        });
        has_a_text && !self.skip.iter().any(is_true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = r#"{"who":{"role":"user"},"text":"Use `/a/\"b\"`."}"#;
    const MARK: &str = "/a/\"b\"";

    fn form() -> Form {
        Form {
            author: "who.role".to_owned(),
            user: vec!["user".to_owned()],
            agent: vec!["agent".to_owned()],
            text: "text".to_owned(),
            skip: vec!["summary".to_owned()],
        }
    }

    // VERIFIES agents:missing-events-are-found
    #[test]
    fn the_next_text_of_the_user_ends_the_first_turn() {
        let after = |more: &str| progress(&format!("{FIRST}\n{more}"), MARK, Some(&form()));
        for (more, expected) in [
            ("", Progress::Waits),
            (
                r#"{"who":{"role":"user"},"text":"Go on."}"#,
                Progress::IsOver,
            ),
            (
                r#"{"who":{"role":"user"},"text":[{"text":"Go"}]}"#,
                Progress::IsOver,
            ),
            // The result of a tool, and a summary.
            (
                r#"{"who":{"role":"user"},"text":[{"n":1}]}"#,
                Progress::Waits,
            ),
            (
                r#"{"who":{"role":"user"},"text":"All.","summary":true}"#,
                Progress::Waits,
            ),
            (
                r#"{"who":{"role":"agent"},"text":"Yes."}"#,
                Progress::Answers,
            ),
            (r#"{"who":{"role":"system"},"text":"x"}"#, Progress::Waits),
            (r#"{"who":{"role":"us"#, Progress::Waits),
        ] {
            assert_eq!(after(more), expected, "{more}");
        }
        assert_eq!(progress(FIRST, "/a/c", Some(&form())), Progress::NotHere);
    }

    // VERIFIES agents:missing-events-are-found
    #[test]
    fn without_an_author_each_later_entry_is_an_answer() {
        let after = |more: &str| progress(&format!("{FIRST}\n{more}"), MARK, None);
        assert_eq!(after("\n"), Progress::Waits);
        assert_eq!(after("{}"), Progress::Answers);
    }
}
