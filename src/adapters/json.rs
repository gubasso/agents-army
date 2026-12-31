//! The cause of a mistake in a JSON text of another program. The text can hold a secret,
//! and an error of the parser can quote it, so the cause holds no part of the text.

use serde_json::Error;
use serde_json::error::Category;

/// The fields of the actions of a terminal and a desktop.
const FIELDS: [&str; 21] = [
    "command",
    "commands",
    "complete",
    "desktop",
    "desktop_window",
    "desktops",
    "dir",
    "env",
    "pid",
    "position",
    "processes",
    "schema_version",
    "session",
    "sessions",
    "soldier",
    "tab",
    "tabs",
    "text",
    "title",
    "window",
    "windows",
];

/// Where the mistake is, and in which field, where the program knows the field.
pub fn mistake(text: &[u8], error: &Error) -> String {
    let (line, column) = (error.line(), error.column());
    let place = format!("at line {line}, column {column}");
    if error.classify() != Category::Data {
        return format!("it is no JSON object {place}");
    }
    let message = error.to_string();
    // The parser takes the name of a missing field from the program, not from the text.
    let missing = message.strip_prefix("missing field `");
    if let Some((field, _)) = missing.and_then(|rest| rest.split_once('`')) {
        return format!("the field `{field}` is missing {place}");
    }
    let field = last_field(up_to(text, line, column));
    let what = field.map_or_else(|| "it".to_owned(), |field| format!("the field `{field}`"));
    format!("{what} has a wrong value {place}")
}

/// The text before a place, which counts from 1.
fn up_to(text: &[u8], line: usize, column: usize) -> &[u8] {
    let before = text.split_inclusive(|byte| *byte == b'\n');
    let start: usize = before.take(line.saturating_sub(1)).map(<[u8]>::len).sum();
    &text[..text.len().min(start + column)]
}

/// The last name of a known field in a text. The result comes from the program.
fn last_field(text: &[u8]) -> Option<&'static str> {
    let place = |field: &str| {
        let name = format!("\"{field}\"");
        let mut places = text.windows(name.len()).enumerate();
        places.rfind(|(at, own)| {
            let rest = text[at + name.len()..].trim_ascii_start();
            *own == name.as_bytes() && rest.starts_with(b":")
        })
    };
    let known = FIELDS.into_iter();
    let found = known.filter_map(|field| place(field).map(|(at, _)| (at, field)));
    found.max().map(|(_, field)| field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::terminal::Sessions;

    // VERIFIES places:any-terminal-works
    #[test]
    fn a_cause_names_the_field_and_quotes_nothing() {
        let session = |rest: &str| format!("{{\"sessions\":[\n{{\"session\":\"s\",{rest}}}]}}");
        for (text, cause) in [
            (
                session("\"desktop_window\":null"),
                "the field `tabs` is missing at line 2, column 37",
            ),
            (
                session("\"desktop_window\":null,\"tabs\":\"a secret\""),
                "the field `tabs` has a wrong value at line 2, column 54",
            ),
            (
                "{\"sessions\":[],\"complete\" : \"a secret\"}".to_owned(),
                "the field `complete` has a wrong value at line 1, column 38",
            ),
            // The name of a field in a value is no field.
            (
                "\"a secret, \\\"tab\\\":\"".to_owned(),
                "it has a wrong value at line 1, column 20",
            ),
            (
                "a secret".to_owned(),
                "it is no JSON object at line 1, column 1",
            ),
        ] {
            let error = serde_json::from_str::<Sessions>(&text).unwrap_err();
            assert_eq!(mistake(text.as_bytes(), &error), cause, "{text}");
        }
    }
}
