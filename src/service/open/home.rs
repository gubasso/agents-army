//! The folder of a new session.

use std::fs;
use std::path::{Path, PathBuf};

use super::refused;
use crate::adapters::project::{Checkout, checkout_of};
use crate::domain::home::Home;
use crate::domain::session::Session;
use crate::domain::text::visible;
use crate::protocol::Failure;

#[derive(Debug)]
pub struct HomeFolder {
    pub dir: PathBuf,
    /// The root of the project.
    pub project: Option<PathBuf>,
    /// The name of the project and its root.
    pub project_folder: Option<(String, PathBuf)>,
    /// The name of the checkout or the worktree where the session works.
    pub name_of_the_folder: Option<String>,
    /// The folder that the caller gave, where it is not the home.
    pub instead_of: Option<String>,
}

/// The folders that the caller names.
#[derive(Clone, Copy, Debug)]
pub struct Folders<'a> {
    /// The folder that the command got.
    pub given: Option<&'a str>,
    /// The folder of the caller.
    pub from: &'a str,
}

/// Find the home. `superior` is the session above the new one, and `caller` the one
/// that opens it.
pub fn find(
    home: Home,
    folders: Folders<'_>,
    (superior, caller): (Option<&Session>, Option<&Session>),
    of_the_general: impl FnOnce() -> Result<PathBuf, Failure>,
    is_beside: bool,
) -> Result<HomeFolder, Failure> {
    if home == Home::OfTheGeneral {
        let of_the_general = of_the_general()?;
        return Ok(HomeFolder {
            instead_of: other_than(folders.given, &of_the_general),
            dir: of_the_general,
            project: None,
            project_folder: None,
            name_of_the_folder: None,
        });
    }
    // An aide of a captain works in the project of the captain.
    let beside = superior
        .filter(|_| is_beside)
        .map(|session| session.project.as_deref().unwrap_or(&session.dir));
    let beside = beside.map(|folder| folder.display().to_string());
    let asked = beside.as_deref().or(folders.given).unwrap_or(folders.from);
    let checkout = checkout_that_holds(asked)?;
    let known = [caller, superior].into_iter().flatten();
    let known: Vec<&Path> = known.filter_map(|one| one.project.as_deref()).collect();
    let root = checkout
        .root(&known)
        .ok_or_else(|| no_project(asked, &checkout))?;
    let dir = match home {
        _ if home != Home::Given && !checkout.is_linked_worktree => Some(root.clone()),
        Home::Given | Home::WorktreeOrMain => (!checkout.has_no_files).then_some(checkout.top),
        _ if checkout.has_as_main(&root) => Some(root.clone()),
        _ => return Err(no_main_checkout(asked)),
    };
    let dir = dir.filter(|dir| dir.is_dir()).ok_or_else(|| {
        let why = format!("`{}` leads to no checkout of the project", visible(asked));
        refused("sessions/no-checkout", why).next("Give the folder of a checkout or a worktree.")
    })?;
    let name_of = |folder: &Path| {
        let name = folder.file_name().unwrap_or(folder.as_os_str());
        name.to_string_lossy().into_owned()
    };
    let name = name_of(&root);
    Ok(HomeFolder {
        name_of_the_folder: Some(name_of(&dir)),
        instead_of: other_than(Some(folders.given.unwrap_or(folders.from)), &dir),
        dir,
        project_folder: Some((name, root.clone())),
        project: Some(root),
    })
}

/// The refusal of a folder that stands for no project.
fn no_project(folder: &str, checkout: &Checkout) -> Failure {
    let folder = visible(folder);
    if checkout.is_bare() {
        let why = format!("`{folder}` belongs to a bare repository, which has no main checkout");
        return refused("sessions/bare-repository", why)
            .next("Give a folder of a clone with a main checkout.");
    }
    let why = format!("`{folder}` is a git folder and no checkout");
    refused("sessions/no-checkout", why).next("Give the folder of a checkout or a worktree.")
}

fn no_main_checkout(folder: &str) -> Failure {
    let why = format!(
        "the repository of `{}` does not say where its main checkout is",
        visible(folder)
    );
    refused("sessions/no-main-checkout", why).next(
        "Give the folder of the main checkout, or set `core.worktree` of the repository to it.",
    )
}

fn checkout_that_holds(folder: &str) -> Result<Checkout, Failure> {
    let failure =
        |why: String| refused("sessions/no-folder", why).next("Give a folder of a git repository.");
    checkout_of(Path::new(folder))
        .map_err(|error| failure(format!("`{}` cannot be read: {error}", visible(folder))))?
        .ok_or_else(|| failure(format!("`{}` is in no git repository", visible(folder))))
}

/// The folder that the caller gave, where it leads to another one.
fn other_than(given: Option<&str>, home: &Path) -> Option<String> {
    let given = given?;
    let is_home = fs::canonicalize(given).is_ok_and(|real| real == home);
    (!is_home).then(|| given.to_owned())
}
