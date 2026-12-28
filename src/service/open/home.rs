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
    /// The name of the project and its main checkout.
    pub project_folder: Option<(String, PathBuf)>,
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

/// Find the home. `superior` is the session above the new one.
pub fn find(
    home: Home,
    folders: Folders<'_>,
    superior: Option<&Session>,
    of_the_general: PathBuf,
    is_beside: bool,
) -> Result<HomeFolder, Failure> {
    if home == Home::OfTheGeneral {
        return Ok(HomeFolder {
            instead_of: other_than(folders.given, &of_the_general),
            dir: of_the_general,
            project: None,
            project_folder: None,
        });
    }
    // An aide of a captain works in the project of the captain.
    let beside = superior
        .filter(|_| is_beside)
        .map(|session| session.dir.display().to_string());
    let asked = folders.given.or(beside.as_deref()).unwrap_or(folders.from);
    let checkout = checkout_that_holds(asked)?;
    if is_beside && superior.is_some_and(|one| one.project.as_ref() != Some(&checkout.root)) {
        let why = format!(
            "`{}` is in another project than the superior",
            visible(asked)
        );
        return Err(refused("sessions/other-project", why)
            .next("Give a folder of the project of the superior, or none."));
    }
    let unreadable = |error: std::io::Error| {
        let why = format!(
            "the repository of `{}` cannot be read: {error}",
            visible(asked)
        );
        refused("sessions/no-folder", why).next("Make sure that this user can read it.")
    };
    // The order of the contract, for a repository that names no main checkout.
    let mut others: Vec<PathBuf> = folders.given.into_iter().map(PathBuf::from).collect();
    others.extend(superior.map(|session| session.dir.clone()));
    others.push(folders.from.into());
    let main = checkout.main(&others).map_err(unreadable)?;
    let own = (!checkout.has_no_files).then(|| checkout.top.clone());
    let dir = match home {
        Home::Given => own,
        Home::WorktreeOrMain if checkout.is_linked_worktree => own,
        _ => main.clone(),
    };
    let dir = dir.filter(|dir| dir.is_dir()).ok_or_else(|| {
        let why = format!("`{}` leads to no checkout of the project", visible(asked));
        refused("sessions/no-checkout", why).next("Give the folder of a checkout or a worktree.")
    })?;
    let main = main.unwrap_or_else(|| dir.clone());
    let name = main.file_name().unwrap_or(main.as_os_str());
    let name = name.to_string_lossy().into_owned();
    Ok(HomeFolder {
        instead_of: other_than(Some(folders.given.unwrap_or(folders.from)), &dir),
        dir,
        project: Some(checkout.root),
        project_folder: Some((name, main)),
    })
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
