//! What an agent says about its running sessions when the program asks it.

use serde_json::Value;

use super::conversation::field;

/// Where the state of a session stands in that output.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    /// The field with the list, or `None` where the whole output is the list.
    pub list: Option<String>,
    /// The field with the id of a conversation.
    pub conversation: String,
    pub state: String,
    /// The states that mean that the agent waits for the user.
    pub waiting: Vec<String>,
    /// A field, and the value that it has while the process of the entry runs.
    pub live: Option<(String, toml::Value)>,
}

/// Whether the agent of this conversation waits for the user. The result is `None`
/// where the output gives no clear answer.
pub fn is_waiting(output: &str, form: &Form, conversation: &str) -> Option<bool> {
    let output: Value = serde_json::from_str(output).ok()?;
    let list = match &form.list {
        Some(list) => field(&output, list)?,
        None => &output,
    };
    let has_the_id = |entry: &&Value| {
        field(entry, &form.conversation).and_then(Value::as_str) == Some(conversation)
    };
    let is_live = |entry: &&Value| {
        form.live.as_ref().is_none_or(|(name, value)| {
            field(entry, name).is_some_and(|own| is_the_same(own, value))
        })
    };
    let own = list.as_array()?.iter().filter(has_the_id).filter(is_live);
    let states: Vec<Option<bool>> = own
        .map(|entry| {
            let state = field(entry, &form.state)?.as_str()?;
            Some(form.waiting.iter().any(|one| one == state))
        })
        .collect();
    if states.contains(&Some(true)) {
        return Some(true);
    }
    (!states.is_empty() && states.iter().all(Option::is_some)).then_some(false)
}

/// Whether both values are the same and have the same type.
fn is_the_same(own: &Value, wanted: &toml::Value) -> bool {
    match wanted {
        toml::Value::String(text) => own.as_str() == Some(text),
        toml::Value::Boolean(value) => own.as_bool() == Some(*value),
        // `1` and `1.0` are one number.
        toml::Value::Integer(number) => {
            own.as_i64() == Some(*number)
                || own.is_f64()
                    && own
                        .as_f64()
                        .is_some_and(|own| format!("{own:?}") == format!("{number}.0"))
        }
        toml::Value::Float(number) => own
            .as_f64()
            .is_some_and(|own| own.total_cmp(number).is_eq()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Form {
        Form {
            list: None,
            conversation: "id".to_owned(),
            state: "now.state".to_owned(),
            waiting: vec!["waiting".to_owned(), "asks".to_owned()],
            live: None,
        }
    }

    // VERIFIES agents:stuck-soldier-is-noticed
    #[test]
    fn only_a_clear_answer_counts() {
        let of = |output: &str| is_waiting(output, &form(), "a");
        let entry = |id: &str, state: &str| format!(r#"{{"id": "{id}", "now": {state}}}"#);
        let one = |state: &str| of(&format!("[{}]", entry("a", state)));
        assert_eq!(one(r#"{"state": "waiting"}"#), Some(true));
        assert_eq!(one(r#"{"state": "asks"}"#), Some(true));
        assert_eq!(one(r#"{"state": "busy"}"#), Some(false));
        // Each other text means that it does not wait.
        assert_eq!(one(r#"{"state": ""}"#), Some(false));
        for unclear in [r#"{"state": 1}"#, r#"{"state": null}"#, "{}", "1"] {
            assert_eq!(one(unclear), None, "{unclear}");
        }
        let other = entry("b", r#"{"state": "busy"}"#);
        for unclear in [
            "",
            "no JSON",
            "{}",
            "[]",
            "null",
            "[1]",
            &format!("[{other}]"),
        ] {
            assert_eq!(of(unclear), None, "{unclear}");
        }
    }

    // VERIFIES agents:stuck-soldier-is-noticed
    #[test]
    fn no_entry_of_the_conversation_can_wait() {
        let of = |states: &[&str]| {
            let entries = states
                .iter()
                .map(|state| format!(r#"{{"id": "a", "now": {{"state": {state}}}}}"#));
            let entries = entries.collect::<Vec<_>>().join(",");
            is_waiting(&format!("[{entries}]"), &form(), "a")
        };
        assert_eq!(of(&["\"busy\"", "\"idle\""]), Some(false));
        assert_eq!(of(&["\"busy\"", "\"waiting\""]), Some(true));
        assert_eq!(of(&["null", "\"waiting\""]), Some(true));
        assert_eq!(of(&["\"busy\"", "null"]), None);
    }

    // VERIFIES agents:stuck-soldier-is-noticed
    // VERIFIES agents:profile-adds-an-agent
    #[test]
    fn an_entry_counts_only_while_its_process_runs() {
        let of = |live: toml::Value, own: &str| {
            let form = Form {
                list: Some("all.sessions".to_owned()),
                state: "state".to_owned(),
                live: Some(("live".to_owned(), live)),
                ..form()
            };
            let ended = r#"{"id": "a", "state": "waiting"}"#;
            let runs = format!(r#"{{"id": "a", "state": "busy", "live": {own}}}"#);
            let output = format!(r#"{{"all": {{"sessions": [{ended}, {runs}]}}}}"#);
            is_waiting(&output, &form, "a") == Some(false)
        };
        assert!(of("yes".into(), "\"yes\""));
        assert!(of(true.into(), "true"));
        assert!(of(false.into(), "false"));
        assert!(of(1.into(), "1"));
        assert!(of(1.into(), "1.0"));
        assert!(of(1.0.into(), "1"));
        assert!(of(0.5.into(), "0.5"));
        for (live, own) in [
            (true.into(), "\"true\""),
            ("true".into(), "true"),
            (1.into(), "\"1\""),
            (1.into(), "true"),
            (toml::Value::from(1), "2"),
            (1.5.into(), "1"),
            ("yes".into(), "null"),
            (false.into(), "null"),
        ] {
            assert!(!of(live.clone(), own), "{live} {own}");
        }
    }
}
