//! The paths of a task file, as the program compares them.

/// The shortest form of a path in the project, or `None` where it leads out of it.
pub fn shortest(path: &str) -> Option<String> {
    if path.starts_with('/') || path.starts_with("~/") {
        return None;
    }
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    })
}

/// Whether a folder has a full path, or one below the home of the user.
pub fn is_full(dir: &str) -> bool {
    dir.starts_with('/') || dir.starts_with("~/")
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES tasks:ready-tasks-by-track
    // VERIFIES tasks:validate-names-each-problem
    #[test]
    fn each_form_of_a_path_has_one_shortest_form() {
        for path in [
            "src/a.rs",
            "./src/a.rs",
            "src//a.rs",
            "src/x/../a.rs",
            "src/a.rs/",
        ] {
            assert_eq!(shortest(path).as_deref(), Some("src/a.rs"), "{path}");
        }
        for (path, form) in [(".", "."), ("src/..", "."), ("~a/..b", "~a/..b")] {
            assert_eq!(shortest(path).as_deref(), Some(form));
        }
        for path in ["/src", "~/src", "..", "../a", "src/../../a", "a/../../a"] {
            assert_eq!(shortest(path), None, "{path}");
        }
    }
}
