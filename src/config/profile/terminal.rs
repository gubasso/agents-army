//! The profile of a terminal: one command for each action.

use serde::Deserialize;

use super::Profile;
use super::fields::{Field, Given, Takes};

/// A terminal profile. An action that is missing is an ability that the program
/// does not use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Terminal {
    pub actions: Actions,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Actions {
    pub list: Option<Vec<String>>,
    pub open: Option<Vec<String>>,
    pub focus: Option<Vec<String>>,
}

const fn action(path: &'static str) -> Field {
    Field {
        path,
        takes: Takes::Command,
    }
}

impl Profile for Terminal {
    const FOLDER: &'static str = "terminals";
    const SHIPPED: &'static [(&'static str, &'static str)] = &[(
        "kitty",
        include_str!("../../../assets/terminals/kitty.toml"),
    )];
    const FIELDS: &'static [Field] = &[
        action("actions.list"),
        action("actions.open"),
        action("actions.focus"),
        action("actions.close"),
        action("actions.screen"),
    ];

    fn check(given: &mut Given<'_>) {
        given.must_have("actions");
    }
}

#[cfg(test)]
mod tests {
    use super::super::fields::read;
    use super::*;

    #[test]
    fn each_action_is_a_command() {
        let text = "[actions]\nlist = [\"lark\", \"list\"]\nclose = [\"lark\", \"\"]\n";
        let terminal = read::<Terminal>("lark.toml", text.as_bytes()).unwrap();
        let list = ["lark", "list"].map(str::to_owned).to_vec();
        assert_eq!(terminal.actions.list, Some(list));
        assert_eq!(terminal.actions.open, None);
        for (text, line, words) in [
            (
                "[actions]\nopen = 5",
                Some(2),
                "`actions.open` takes a command",
            ),
            ("[actions]\nopen = []", Some(2), "a program"),
            ("[actions]\nopne = [\"lark\"]", Some(2), "open"),
            (
                "[actions]\ntype = [\"lark\"]",
                Some(2),
                "`actions.type` is an unknown",
            ),
            ("actions = 1", Some(1), "a table"),
            ("", None, "`actions`"),
        ] {
            let problems = read::<Terminal>("lark.toml", text.as_bytes()).unwrap_err();
            assert_eq!(problems.len(), 1, "{text}: {problems:?}");
            assert_eq!(problems[0].line, line, "{text}");
            assert!(problems[0].message.contains(words), "{problems:?}");
            assert_eq!(problems[0].stops, "lark.toml");
        }
    }
}
