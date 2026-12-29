//! The paths of the configuration and of the profiles, which can hold `*`.
//!
//! In a path of files or programs, a star stands for any text inside one name. In the
//! path of a project, it stands for any text, a `/` included.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PathPattern(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a path starts with `/` or `~/`")]
pub struct NoPath;

/// A path that stands for a project.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectPath(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the path of a project starts with `/`, `~/`, or `*`")]
pub struct NoProjectPath;

impl ProjectPath {
    pub fn parse(text: &str) -> Result<Self, NoProjectPath> {
        if is_full(text) || text.starts_with('*') {
            Ok(Self(text.to_owned()))
        } else {
            Err(NoProjectPath)
        }
    }

    /// As for each other path.
    pub fn expand(&self, home: &str) -> String {
        expand(&self.0, home)
    }
}

impl TryFrom<String> for ProjectPath {
    type Error = NoProjectPath;

    fn try_from(text: String) -> Result<Self, NoProjectPath> {
        Self::parse(&text)
    }
}

impl From<ProjectPath> for String {
    fn from(path: ProjectPath) -> Self {
        path.0
    }
}

/// Whether the expanded path of a project fits a full path.
pub fn fits_the_project(pattern: &str, project: &str) -> bool {
    name_fits(pattern, project)
}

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
        expand(&self.0, home)
    }
}

fn expand(path: &str, home: &str) -> String {
    let in_the_home = |rest| format!("{}{rest}", home.trim_end_matches('/'));
    let full = path.strip_prefix('~');
    let full = full.map_or_else(|| path.to_owned(), in_the_home);
    match full.trim_end_matches('/') {
        "" => "/".to_owned(),
        trimmed => trimmed.to_owned(),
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

/// The files of a conversation: a folder that the user trusts, and the names below
/// it, which can hold `*`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Below {
    pub folder: String,
    pub names: Vec<String>,
}

impl Below {
    /// Split the path of a profile before its first `*` or `{conversation}`, and put
    /// the id in. Without either, only the file itself stands below the folder.
    pub fn of(files: &str, conversation: &str, home: &str) -> Option<Self> {
        const ID: &str = "{conversation}";
        let first = [files.find('*'), files.find(ID)];
        let end = first.into_iter().flatten().min().unwrap_or(files.len());
        let (folder, names) = files.split_at(files[..end].rfind('/')?);
        let folder = PathPattern::parse(&format!("{folder}/")).ok()?;
        let names = names.split('/').filter(|name| !matches!(*name, "" | "."));
        let names: Vec<String> = names.map(|name| name.replace(ID, conversation)).collect();
        // It would lead out of the folder.
        let leads_out = names.iter().any(|name| name == "..");
        (!leads_out).then(|| Self {
            folder: folder.expand(home),
            names,
        })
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
    fn the_folder_of_a_conversation_ends_before_the_first_star_or_id() {
        for (files, folder, names) in [
            ("~/.a/b/{conversation}.jsonl", "/me/.a/b", &["1.jsonl"][..]),
            ("~/.a/*/x-{conversation}", "/me/.a", &["*", "x-1"]),
            ("~/a-*/b/{conversation}", "/me", &["a-*", "b", "1"]),
            ("/{conversation}/*/log", "/", &["1", "*", "log"]),
            ("~/a/log", "/me/a", &["log"]),
        ] {
            let below = Below::of(files, "1", "/me").unwrap();
            assert_eq!(below.folder, folder, "{files}");
            assert_eq!(below.names, names, "{files}");
        }
        assert_eq!(Below::of("~/a/*/../../{conversation}", "1", "/me"), None);
    }

    #[test]
    fn a_path_is_a_full_one() {
        for text in ["", "shop", "./shop", "~", "~shop", "../shop", "*", "*/shop"] {
            assert_eq!(PathPattern::parse(text), Err(NoPath), "{text}");
        }
    }

    // VERIFIES config:highest-level-wins
    #[test]
    fn a_star_in_the_path_of_a_project_stands_for_any_text() {
        for (pattern, project) in [
            ("/work/shop", "/work/shop"),
            ("/work/*", "/work/shop"),
            ("/work/*", "/work/client/shop"),
            ("/work*", "/work/client/shop"),
            ("*/shop", "/work/client/shop"),
            ("*", "/work/shop"),
            ("*client*", "/work/client/shop"),
            ("/*/client/*", "/work/client/shop"),
            ("/work/*/shop", "/work/a/b/shop"),
        ] {
            assert!(fits_the_project(pattern, project), "{pattern} {project}");
        }
        for (pattern, project) in [
            ("/work/shop", "/work/shop-two"),
            ("/work/*", "/work"),
            ("/work", "/work/shop"),
            ("*/shop", "/work/shop-two"),
            ("/work/*/shop", "/work/shop"),
        ] {
            assert!(!fits_the_project(pattern, project), "{pattern} {project}");
        }
    }

    // VERIFIES config:highest-level-wins
    #[test]
    fn the_path_of_a_project_can_start_with_a_star() {
        for (text, expected) in [
            ("*/shop/", "*/shop"),
            ("*", "*"),
            ("~/*", "/me/*"),
            ("/a", "/a"),
        ] {
            let path = ProjectPath::parse(text).unwrap();
            assert_eq!(path.expand("/me"), expected);
        }
        for text in ["", "shop", "./shop", "~", "~shop", "../shop"] {
            assert_eq!(ProjectPath::parse(text), Err(NoProjectPath), "{text}");
        }
    }
}
