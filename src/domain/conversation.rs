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
    /// The values of `author` for the agent.
    pub agent: Vec<String>,
    pub text: String,
    /// An entry where one of these fields is true does not count.
    pub skip: Vec<String>,
}

/// How far the first turn of a conversation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The file does not hold the text that began the turn.
    NotHere,
    /// No entry of the agent follows this text.
    Waits,
    /// The agent wrote something after it.
    Answers,
}

/// Look for the progress of a conversation. The text that began the turn holds `mark`.
/// Without a form, nobody knows who wrote an entry, so each one counts. The next text of
/// the user ends nothing.
pub fn progress(text: &str, mark: &str, form: Option<&Form>) -> Progress {
    let quoted = Value::from(mark).to_string();
    // The mark stands inside a longer text of JSON.
    let mark = quoted.trim_matches('"');
    let mut lines = text.lines();
    if !lines.any(|line| line.contains(mark)) {
        return Progress::NotHere;
    }
    let is_of_the_agent = |line: &str| {
        let Some(form) = form else {
            return !line.trim().is_empty();
        };
        // The agent can write the last line just now.
        serde_json::from_str::<Value>(line).is_ok_and(|entry| form.is_of_the_agent(&entry))
    };
    if lines.any(is_of_the_agent) {
        Progress::Answers
    } else {
        Progress::Waits
    }
}

impl Form {
    fn is_of_the_agent(&self, entry: &Value) -> bool {
        let author = field(entry, &self.author).and_then(Value::as_str);
        author.is_some_and(|own| self.agent.iter().any(|one| one == own)) && self.counts(entry)
    }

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
            agent: vec!["agent".to_owned()],
            text: "text".to_owned(),
            skip: vec!["summary".to_owned()],
        }
    }

    // VERIFIES agents:missing-events-are-found
    #[test]
    fn only_an_entry_of_the_agent_is_an_answer() {
        const ANSWER: &str = r#"{"who":{"role":"agent"},"text":"Yes."}"#;
        const NEXT: &str = r#"{"who":{"role":"user"},"text":"Go on."}"#;
        let after = |more: &str| progress(&format!("{FIRST}\n{more}"), MARK, Some(&form()));
        for more in [
            "",
            NEXT,
            r#"{"who":{"role":"system"},"text":"x"}"#,
            // An entry with no author, one with no text, and a summary.
            r#"{"text":"Yes."}"#,
            r#"{"who":{"role":"agent"},"text":[{"n":1}]}"#,
            r#"{"who":{"role":"agent"},"text":"All.","summary":true}"#,
            r#"{"who":{"role":"agent"},"text":"Ye"#,
        ] {
            assert_eq!(after(more), Progress::Waits, "{more}");
        }
        for more in [
            ANSWER.to_owned(),
            r#"{"who":{"role":"agent"},"text":[{"text":"Yes"}]}"#.to_owned(),
            // The next text of the user changes nothing, before the answer and after it.
            format!("{NEXT}\n{ANSWER}"),
            format!("{ANSWER}\n{NEXT}"),
        ] {
            assert_eq!(after(&more), Progress::Answers, "{more}");
        }
        // An answer from before the text that began the turn does not count.
        let before = progress(&format!("{ANSWER}\n{FIRST}"), MARK, Some(&form()));
        assert_eq!(before, Progress::Waits);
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
