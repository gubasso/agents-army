//! The profile of a desktop: one command for each action.

use serde::Deserialize;

use super::Profile;
use super::fields::{Field, Given, Takes};

/// A desktop profile. An action that is missing is an ability that the program
/// does not use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Desktop {
    pub actions: Actions,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Actions {
    pub desktops: Option<Vec<String>>,
    pub place: Option<Vec<String>>,
    pub focus: Option<Vec<String>>,
}

const fn action(path: &'static str) -> Field {
    Field {
        path,
        takes: Takes::Command,
    }
}

impl Profile for Desktop {
    const FOLDER: &'static str = "desktops";
    const EVERYTHING_NEEDS_IT: bool = true;
    const SHIPPED: &'static [(&'static str, &'static str)] =
        &[("dwm", include_str!("../../../assets/desktops/dwm.toml"))];
    const FIELDS: &'static [Field] = &[
        action("actions.desktops"),
        action("actions.place"),
        action("actions.focus"),
    ];

    fn check(given: &mut Given<'_>) {
        given.must_have("actions");
    }
}
