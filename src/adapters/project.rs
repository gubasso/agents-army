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
    main: Main,
    /// The git folder that all worktrees share.
    shared: PathBuf,
    pub is_linked_worktree: bool,
    /// Whether `top` is a git folder, or the folder that holds a bare one. No
    /// session can work there.
    pub has_no_files: bool,
    has_a_wrong_pointer: bool,
}

/// Where the main checkout of a repository is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Main {
    At(PathBuf),
    /// A bare repository has none.
    Nowhere,
    /// The files of git do not say it, as where the git folder stands apart.
    Unknown,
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

/// The root of the project whose files stand directly in a folder.
pub fn root_of_checkout(top: &Path) -> io::Result<Option<PathBuf>> {
    Ok(checkout_at(top)?.and_then(|checkout| checkout.root(&[])))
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
    let (mut shared, mut is_linked_worktree) = shared_by(&own)?;
    let mut main = main_of(&shared)?;
    let is_pointer = !is_git_folder && fs::canonicalize(&own)? != top.join(".git");
    let named = read(&own.join("gitdir"))?.map(|named| own.join(named.trim()));
    let named = named.and_then(|named| fs::canonicalize(named.parent()?).ok());
    let counts = match &main {
        _ if !is_pointer => true,
        _ if is_linked_worktree => named.as_deref() == Some(top),
        Main::At(main) => main == top,
        Main::Nowhere | Main::Unknown => true,
    };
    if !counts {
        (shared, is_linked_worktree) = (top.join(".git"), false);
        main = Main::At(top.to_owned());
    }
    let has_no_files = is_git_folder || (!is_linked_worktree && main == Main::Nowhere);
    Ok(Some(Checkout {
        top: top.to_owned(),
        main,
        shared,
        is_linked_worktree,
        has_no_files,
        has_a_wrong_pointer: !counts,
    }))
}

/// The line about a project whose `.git` leads to a repository of another folder.
pub fn wrong_pointer(root: Option<&Path>) -> Option<String> {
    let checkout = checkout_at(root?).ok()??;
    let git = checkout.top.join(".git").display().to_string();
    let why = "its repository does not name this folder";
    checkout
        .has_a_wrong_pointer
        .then(|| format!("the pointer `{git}` does not count, because {why}"))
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
    /// The root of the project, which each worktree has too, or `None` where this is
    /// no project. `known` holds the roots of the sessions that can tell the one of a
    /// linked worktree, where the repository does not.
    pub fn root(&self, known: &[&Path]) -> Option<PathBuf> {
        match &self.main {
            Main::At(main) => Some(main.clone()),
            Main::Nowhere => None,
            Main::Unknown if self.has_no_files => None,
            Main::Unknown => {
                let is_own = |root: &&&Path| {
                    let other = checkout_of(root).ok().flatten();
                    other.is_some_and(|other| other.shared == self.shared)
                };
                let mut known = known.iter().filter(|_| self.is_linked_worktree);
                let root = known.find(is_own).map_or(&*self.top, |root| *root);
                Some(root.to_owned())
            }
        }
    }

    /// Whether this root of the project is its main checkout. It can be a linked
    /// worktree where nothing tells the main checkout.
    pub fn has_as_main(&self, root: &Path) -> bool {
        matches!(self.main, Main::At(_)) || {
            let own = checkout_of(root).ok().flatten();
            own.is_some_and(|own| !own.is_linked_worktree)
        }
    }

    pub fn is_bare(&self) -> bool {
        self.main == Main::Nowhere
    }
}

/// The main checkout of a repository, from the folder that its worktrees share. The
/// answer depends on nothing else, so it is the same in each worktree.
fn main_of(shared: &Path) -> io::Result<Main> {
    let config = read(&shared.join("config"))?.unwrap_or_default();
    // Git can keep the values of the main checkout in a second file.
    let has_two = value_in(&config, "[extensions]", "worktreeConfig");
    let second = if has_two.is_some_and(|value| is_true(&value)) {
        read(&shared.join("config.worktree"))?.unwrap_or_default()
    } else {
        String::new()
    };
    let value =
        |name| value_in(&second, "[core]", name).or_else(|| value_in(&config, "[core]", name));
    if value("bare").is_some_and(|value| is_true(&value)) {
        return Ok(Main::Nowhere);
    }
    let named = value("worktree");
    let checkout = named.and_then(|path| fs::canonicalize(shared.join(path)).ok());
    // A repository can name each folder, also the one of another project.
    if let Some(checkout) = checkout.filter(|checkout| leads_to(checkout, shared)) {
        return Ok(Main::At(checkout));
    }
    let Some(above) = shared.parent() else {
        return Ok(Main::Unknown);
    };
    let is_inside = shared.file_name().is_some_and(|name| name == ".git");
    let is_named = || -> io::Result<bool> {
        let named = named_folder(above)?;
        Ok(named.is_some_and(|named| fs::canonicalize(named).is_ok_and(|one| one == shared)))
    };
    Ok(if is_inside || is_named()? {
        Main::At(above.to_owned())
    } else {
        Main::Unknown
    })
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
