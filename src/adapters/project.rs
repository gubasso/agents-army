//! Finds the project of a folder: the main checkout of its git repository.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::files;

/// The project that holds a folder. A folder in no repository has none.
pub fn root_of(folder: &Path) -> io::Result<Option<PathBuf>> {
    let folder = fs::canonicalize(folder)?;
    for top in folder.ancestors() {
        if let Some(root) = root_of_checkout(top)? {
            return Ok(Some(root));
        }
    }
    Ok(None)
}

/// The project whose files stand directly in a folder. Each worktree of a
/// repository has the same one.
pub fn root_of_checkout(top: &Path) -> io::Result<Option<PathBuf>> {
    let git = top.join(".git");
    let own = if git.is_dir() {
        git
    } else if let Some(named) = named_folder(top)? {
        // In a worktree and in a submodule, `.git` is a file.
        named
    } else if top.join("objects").is_dir() && top.join("refs").is_dir() {
        top.to_owned()
    } else {
        return Ok(None);
    };
    // An empty folder with the right name makes no repository.
    if !own.join("HEAD").is_file() {
        return Ok(None);
    }
    // Only the folder of a worktree names the one that all worktrees share.
    let shared = read(&own.join("commondir"))?;
    let shared = shared.map_or_else(|| own.clone(), |shared| own.join(shared.trim()));
    checkout_that_owns(&fs::canonicalize(shared)?).map(Some)
}

/// The root of a repository, from the folder that its worktrees share. The
/// answer depends on nothing else, so it is the same in each worktree.
fn checkout_that_owns(shared: &Path) -> io::Result<PathBuf> {
    // The folder of a submodule names its checkout, in one of two files.
    let config = read(&shared.join("config"))?.unwrap_or_default();
    let mut named = value_in(&config, "[core]", "worktree");
    let has_two = value_in(&config, "[extensions]", "worktreeConfig");
    if has_two.is_some_and(|value| is_true(&value)) {
        let second = read(&shared.join("config.worktree"))?.unwrap_or_default();
        named = value_in(&second, "[core]", "worktree").or(named);
    }
    let checkout = named.and_then(|path| fs::canonicalize(shared.join(path)).ok());
    if let Some(checkout) = checkout {
        return Ok(checkout);
    }
    if let Some(above) = shared.parent() {
        let is_inside = shared.file_name().is_some_and(|name| name == ".git");
        let is_named = || -> io::Result<bool> {
            let named = named_folder(above)?;
            Ok(named.is_some_and(|named| fs::canonicalize(named).is_ok_and(|one| one == shared)))
        };
        if is_inside || is_named()? {
            return Ok(above.to_owned());
        }
    }
    // A repository that names no checkout stands for itself.
    Ok(shared.to_owned())
}

/// The folder that the file `.git` of a checkout names.
fn named_folder(top: &Path) -> io::Result<Option<PathBuf>> {
    let text = read(&top.join(".git"))?;
    let named = text.as_ref().and_then(|text| text.strip_prefix("gitdir:"));
    Ok(named.map(|named| top.join(named.trim())))
}

/// The value of a name in a section of a configuration of git. The last one
/// counts, as in git.
fn value_in(config: &str, section: &str, name: &str) -> Option<String> {
    let mut is_inside = false;
    let mut found = None;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            is_inside = line.eq_ignore_ascii_case(section);
        } else if let Some((own, value)) = line.split_once('=')
            && is_inside
            && own.trim().eq_ignore_ascii_case(name)
        {
            found = Some(value.trim().trim_matches('"').to_owned());
        }
    }
    found
}

fn is_true(value: &str) -> bool {
    let words = ["true", "yes", "on", "1"];
    words.iter().any(|word| value.eq_ignore_ascii_case(word))
}

/// The text of a file of git. The caller picks the folder, so what is no
/// regular file counts as no file.
fn read(path: &Path) -> io::Result<Option<String>> {
    if !path.is_file() {
        return Ok(None);
    }
    let Some(content) = files::read(path, files::BY_HAND)? else {
        return Ok(None);
    };
    let text = String::from_utf8(content);
    text.map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}
