//! Finds the project of a folder: the main checkout of its git repository.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::files;

/// The checkout, the worktree, or the git folder that holds a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    /// The folder with the file or the folder `.git`, or the git folder itself.
    pub top: PathBuf,
    /// The root of the project, which each worktree has too.
    pub root: PathBuf,
    /// The git folder that all worktrees share.
    shared: PathBuf,
    pub is_linked_worktree: bool,
    /// Whether `top` is a git folder, or the folder that holds a bare one. No
    /// session can work there.
    pub has_no_files: bool,
}

/// The project that holds a folder. A folder in no repository has none.
pub fn root_of(folder: &Path) -> io::Result<Option<PathBuf>> {
    Ok(checkout_of(folder)?.map(|checkout| checkout.root))
}

/// The checkout that holds a folder, or `None` for a folder in no repository.
pub fn checkout_of(folder: &Path) -> io::Result<Option<Checkout>> {
    let folder = fs::canonicalize(folder)?;
    for top in folder.ancestors() {
        if let Some(checkout) = checkout_at(top)? {
            return Ok(Some(checkout));
        }
    }
    Ok(None)
}

/// The project whose files stand directly in a folder. Each worktree of a
/// repository has the same one.
pub fn root_of_checkout(top: &Path) -> io::Result<Option<PathBuf>> {
    Ok(checkout_at(top)?.map(|checkout| checkout.root))
}

fn checkout_at(top: &Path) -> io::Result<Option<Checkout>> {
    let git = top.join(".git");
    let mut is_git_folder = false;
    let own = if git.is_dir() {
        git
    } else if let Some(named) = named_folder(top)? {
        // In a worktree and in a submodule, `.git` is a file.
        named
    } else if top.join("objects").is_dir() && top.join("refs").is_dir() {
        is_git_folder = true;
        top.to_owned()
    } else {
        return Ok(None);
    };
    // An empty folder with the right name makes no repository.
    if !own.join("HEAD").is_file() {
        return Ok(None);
    }
    let (shared, is_linked_worktree) = shared_by(&own)?;
    let has_no_files = is_git_folder || (!is_linked_worktree && is_bare(&shared)?);
    Ok(Some(Checkout {
        top: top.to_owned(),
        root: checkout_that_owns(&shared)?,
        shared,
        is_linked_worktree,
        has_no_files,
    }))
}

/// The folder that all worktrees share, from the git folder of one checkout, and
/// whether this checkout is a linked worktree.
fn shared_by(own: &Path) -> io::Result<(PathBuf, bool)> {
    let own = fs::canonicalize(own)?;
    let Some(named) = read(&own.join("commondir"))? else {
        return Ok((own, false));
    };
    // A session can write this file in its own git folder. Only a repository
    // itself holds the folders of its worktrees, so no other one belongs to it.
    let shared = fs::canonicalize(own.join(named.trim())).ok();
    let shared = shared.filter(|shared| {
        let worktrees = fs::canonicalize(shared.join("worktrees")).ok();
        worktrees.is_some() && worktrees.as_deref() == own.parent()
    });
    let is_linked_worktree = shared.is_some();
    Ok((shared.unwrap_or(own), is_linked_worktree))
}

/// Whether the `.git` in a folder leads to this repository. A folder that nobody
/// can read leads nowhere.
fn leads_to(top: &Path, shared: &Path) -> bool {
    let git = top.join(".git");
    let own = if git.is_dir() {
        Some(git)
    } else {
        named_folder(top).ok().flatten()
    };
    own.and_then(|own| shared_by(&own).ok())
        .is_some_and(|(found, _)| found == shared)
}

impl Checkout {
    /// The main checkout of the project. Where the repository names none, it is
    /// the checkout or worktree that holds the first fitting folder, and `None`
    /// where no folder fits.
    pub fn main(&self, folders: &[PathBuf]) -> io::Result<Option<PathBuf>> {
        if self.root != self.shared {
            return Ok(Some(self.root.clone()));
        }
        if is_bare(&self.shared)? {
            return Ok(Some(self.root.clone()));
        }
        for folder in folders {
            // A folder that is gone fits nowhere.
            if let Ok(Some(own)) = checkout_of(folder)
                && own.shared == self.shared
                && !own.has_no_files
            {
                return Ok(Some(own.top));
            }
        }
        Ok(None)
    }
}

fn is_bare(shared: &Path) -> io::Result<bool> {
    let config = read(&shared.join("config"))?.unwrap_or_default();
    Ok(value_in(&config, "[core]", "bare").is_some_and(|value| is_true(&value)))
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
    // A repository can name each folder, also the one of another project.
    if let Some(checkout) = checkout.filter(|checkout| leads_to(checkout, shared)) {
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
