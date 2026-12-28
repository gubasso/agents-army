//! A git repository of the user, with its worktrees.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The main checkout of a project, on the branch `main`. Its origin is the bare
/// repository `<dir>.origin.git` beside it.
#[derive(Clone)]
pub struct Project {
    pub name: String,
    pub dir: PathBuf,
    env: BTreeMap<String, String>,
}

impl Project {
    pub(super) fn create(dir: PathBuf, env: BTreeMap<String, String>) -> Self {
        let name = dir
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        let project = Self { name, dir, env };
        project.git(&["init", "--quiet", "--initial-branch=main"]);
        project.commit("README.md", "A project.\n");
        // The branch `main` of the origin is the default branch.
        let mut origin = project.dir.clone().into_os_string();
        origin.push(".origin.git");
        let origin = origin.to_string_lossy().into_owned();
        project.git(&[
            "init",
            "--quiet",
            "--bare",
            "--initial-branch=main",
            &origin,
        ]);
        project.git(&["remote", "add", "origin", &origin]);
        project.git(&["push", "--quiet", "--set-upstream", "origin", "main"]);
        // `git remote set-head` asks the network for the full name of this
        // computer, and that takes seconds.
        project.git(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ]);
        project
    }

    /// Run `git` in the main checkout, and give its output.
    #[track_caller]
    pub fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.dir, args)
    }

    #[track_caller]
    pub fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_clear()
            .envs(&self.env)
            .output()
            .unwrap_or_else(|error| panic!("git: {error}"));
        assert!(
            output.status.success(),
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned()
    }

    /// Write one file in the main checkout and commit it.
    #[track_caller]
    pub fn commit(&self, file: &str, text: &str) {
        self.commit_in(&self.dir, file, text);
    }

    #[track_caller]
    pub fn commit_in(&self, dir: &Path, file: &str, text: &str) {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|error| panic!("{file}: {error}"));
        }
        fs::write(&path, text).unwrap_or_else(|error| panic!("{file}: {error}"));
        self.git_in(dir, &["add", "--", file]);
        self.git_in(dir, &["commit", "--quiet", "-m", &format!("Change {file}")]);
    }

    /// Add the worktree `<project>@<branch>` beside the main checkout.
    #[track_caller]
    #[must_use]
    pub fn worktree(&self, branch: &str) -> PathBuf {
        let dir = self.dir.with_file_name(format!("{}@{branch}", self.name));
        let path = dir.to_string_lossy().into_owned();
        self.git(&["worktree", "add", "--quiet", "-b", branch, &path]);
        dir
    }
}
