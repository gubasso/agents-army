//! A path of the configuration that stands for a project. It starts
//! with `/` or `~/`, and it can hold `*`, which stands for any text inside one
//! folder name.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PathPattern(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a path starts with `/` or `~/`")]
pub struct NoPath;

/// Whether a path means the same in each folder.
pub fn is_full(text: &str) -> bool {
    text.starts_with('/') || text.starts_with("~/")
}

impl PathPattern {
    pub fn parse(text: &str) -> Result<Self, NoPath> {
        if is_full(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(NoPath)
        }
    }

    /// The pattern with the home folder in place of `~`, and with no `/` at its
    /// end.
    pub fn expand(&self, home: &str) -> String {
        let in_the_home = |rest| format!("{}{rest}", home.trim_end_matches('/'));
        let full = self
            .0
            .strip_prefix('~')
            .map_or_else(|| self.0.clone(), in_the_home);
        match full.trim_end_matches('/') {
            "" => "/".to_owned(),
            trimmed => trimmed.to_owned(),
        }
    }
}

impl TryFrom<String> for PathPattern {
    type Error = NoPath;

    fn try_from(text: String) -> Result<Self, NoPath> {
        Self::parse(&text)
    }
}

impl From<PathPattern> for String {
    fn from(pattern: PathPattern) -> Self {
        pattern.0
    }
}

/// Whether an expanded pattern fits a full path.
pub fn fits(pattern: &str, path: &str) -> bool {
    let mut names = path.split('/');
    let all = pattern
        .split('/')
        .all(|part| names.next().is_some_and(|name| name_fits(part, name)));
    all && names.next().is_none()
}

fn name_fits(pattern: &str, name: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut left) = name.strip_prefix(start) else {
        return false;
    };
    let mut parts = rest.split('*').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return left.ends_with(part);
        }
        let Some(place) = left.find(part) else {
            return false;
        };
        left = &left[place + part.len()..];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_stays_inside_one_folder_name() {
        for (pattern, path) in [
            ("/work/shop", "/work/shop"),
            ("/work/*", "/work/shop"),
            ("/*/shop", "/work/shop"),
            ("/work/s*p", "/work/shop"),
            ("/work/*o*", "/work/shop"),
            ("/work/shop*", "/work/shop"),
        ] {
            assert!(fits(pattern, path), "{pattern} {path}");
        }
        for (pattern, path) in [
            ("/work/shop", "/work/shop-two"),
            ("/work/*", "/work"),
            ("/work/*", "/work/client/shop"),
            ("/work", "/work/shop"),
            ("/work/sh*hop", "/work/shop"),
            ("/work/*x*", "/work/shop"),
        ] {
            assert!(!fits(pattern, path), "{pattern} {path}");
        }
    }

    #[test]
    fn the_home_folder_replaces_only_a_leading_tilde() {
        let expand = |text: &str| PathPattern::parse(text).unwrap().expand("/home/me");
        assert_eq!(expand("~/shop/"), "/home/me/shop");
        assert_eq!(expand("~/"), "/home/me");
        assert_eq!(expand("/a/~b"), "/a/~b");
        assert_eq!(expand("/"), "/");
    }

    #[test]
    fn a_path_is_a_full_one() {
        for text in ["", "shop", "./shop", "~", "~shop", "../shop", "*", "*/shop"] {
            assert_eq!(PathPattern::parse(text), Err(NoPath), "{text}");
        }
    }
}
