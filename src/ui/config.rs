//! The output of `config` and of `doctor config`.

use serde::Serialize;
use serde_json::Value;

use crate::config::{Default, Problem, Reading, Setting};
use crate::domain::text::{quoted, visible};
use crate::protocol::{Configured, Failure};

const NOTHING_NEW: &str = "Nothing new uses these values until the mistake is gone.\n";

#[derive(Serialize)]
struct List<'a> {
    context: ContextObject<'a>,
    settings: &'a [Reading],
    #[serde(skip_serializing_if = "Option::is_none")]
    problems: Option<&'a [Problem]>,
}

#[derive(Serialize)]
struct ContextObject<'a> {
    project: Option<&'a str>,
}

#[derive(Serialize)]
struct Options<'a> {
    options: Vec<OptionObject<'a>>,
}

#[derive(Serialize)]
struct OptionObject<'a> {
    key: String,
    r#type: &'a str,
    accepted: Option<&'a str>,
    default: Value,
    description: &'a str,
    secret: bool,
}

/// Print the values of `config list` and `config get`.
pub fn values(values: &Configured, as_json: bool) -> Result<(), Failure> {
    super::warn(&values.warnings);
    if as_json {
        super::json(&list(values, false))
    } else {
        super::text(&lines(values))
    }
}

/// Print the context, the values, and each mistake with its next step.
pub fn check(values: &Configured, as_json: bool) -> Result<(), Failure> {
    super::warn(&values.warnings);
    if as_json {
        return super::json(&list(values, true));
    }
    let context = values.project.as_ref().map_or_else(
        || "general".to_owned(),
        |project| format!("project {}", visible(project)),
    );
    let mut shown = format!("context: {context}\n{}", lines(values));
    if values.problems.iter().any(Problem::stops_everything) {
        shown.push_str(NOTHING_NEW);
    }
    shown.extend(values.problems.iter().map(|problem| {
        let (text, next) = (visible(&problem.text()), visible(&problem.next));
        format!("config\tfailed\t{text}\t{next}\n")
    }));
    if values.problems.is_empty() {
        shown += "config\tok\teach value of the configuration is right\n";
    }
    super::text(&shown)
}

fn list(values: &Configured, with_problems: bool) -> List<'_> {
    List {
        context: ContextObject {
            project: values.project.as_deref(),
        },
        settings: &values.values,
        problems: with_problems.then_some(&values.problems[..]),
    }
}

fn lines(values: &Configured) -> String {
    let line = |reading: &Reading| {
        let value = match &reading.value {
            Some(value) => toml(value),
            None if reading.secret => "<set>".to_owned(),
            None => "<unset>".to_owned(),
        };
        let level = reading.level.name();
        let place = visible(&reading.place());
        format!("{level}\t{place}\t{}={value}\n", reading.key)
    };
    values.values.iter().map(line).collect()
}

/// Print each setting with its type, its accepted values, its default, and its
/// meaning.
pub fn options(settings: &[&Setting], as_json: bool) -> Result<(), Failure> {
    if as_json {
        let options = settings.iter().map(|setting| OptionObject {
            key: setting.name(),
            r#type: setting.kind,
            accepted: setting.accepted,
            default: match &setting.default {
                Default::None => Value::Null,
                Default::Value(value) => value.clone(),
                Default::Text(text) => Value::from(*text),
            },
            description: setting.meaning,
            secret: false,
        });
        return super::json(&Options {
            options: options.collect(),
        });
    }
    let line = |setting: &&Setting| {
        let default = match &setting.default {
            Default::None => "-".to_owned(),
            Default::Value(value) => toml(value),
            Default::Text(text) => (*text).to_owned(),
        };
        let accepted = setting.accepted.unwrap_or("-");
        format!(
            "{}\t{}\t{accepted}\t{default}\t{}\n",
            setting.name(),
            setting.kind,
            setting.meaning
        )
    };
    super::text(&settings.iter().map(line).collect::<String>())
}

/// A value in the form of TOML, in one line. Each key of a table in a value is
/// a field of the program, so none needs quotes.
fn toml(value: &Value) -> String {
    match value {
        Value::String(text) => quoted(text),
        Value::Array(all) => {
            let all: Vec<String> = all.iter().map(toml).collect();
            format!("[{}]", all.join(", "))
        }
        Value::Object(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, value)| format!("{name} = {}", toml(value)))
                .collect();
            format!("{{ {} }}", fields.join(", "))
        }
        value => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_has_its_toml_form() {
        let value = serde_json::json!(["a\n\"b\"", 4, true, { "id": "x", "words": ["y"] }]);
        let text = toml(&value);
        assert_eq!(
            text,
            r#"["a\n\"b\"", 4, true, { id = "x", words = ["y"] }]"#
        );
        let back: toml::Table = toml::from_str(&format!("value = {text}")).unwrap();
        assert_eq!(serde_json::to_value(&back["value"]).unwrap(), value);
    }
}
