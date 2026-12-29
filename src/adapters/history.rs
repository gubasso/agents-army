//! The git repository with the history of the items. The program owns it, so git
//! reads no configuration of the user or of the host, and starts no hook, no
//! file monitor, no signature, no editor, and no pager.

use std::cell::Cell;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use tokio::process::Command;

use super::process::Finished;
use super::{files, process};

const LIMIT: Duration = Duration::from_secs(20);

/// How long a check of each version can take. A history of years has many files.
pub const LIMIT_OF_A_CHECK: Duration = Duration::from_secs(120);

/// They win over the file `.git/config`.
const CONFIGURATION: [&str; 7] = [
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "core.attributesFile=/dev/null",
    "core.excludesFile=/dev/null",
    "commit.gpgSign=false",
    "gc.auto=0",
    "maintenance.auto=false",
];

/// What a stopped git can leave. Each one stops the next git for ever.
const LOCKS: [&str; 4] = [
    "index.lock",
    "HEAD.lock",
    "config.lock",
    "refs/heads/items.lock",
];

/// One version of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version<'a> {
    /// The name of the file, which stands in no folder.
    pub file: &'a str,
    pub content: &'a str,
    /// The name of who changed it.
    pub by: &'a str,
    pub at: &'a str,
    /// What changed, in one line.
    pub what: &'a str,
}

#[derive(Debug)]
pub struct History {
    folder: PathBuf,
    /// Whether git made the whole repository since the start, or since a failure.
    is_whole: Cell<bool>,
}

/// The file of git, or `None` where the host has none.
pub fn git() -> Option<PathBuf> {
    process::find_program("git", &std::env::var("PATH").unwrap_or_default())
}

impl History {
    /// The history in a folder. No other program may write it, so a lock belongs to
    /// a git that a crash stopped.
    pub fn new(folder: PathBuf) -> Self {
        for lock in LOCKS {
            let lock = folder.join(".git").join(lock);
            if let Err(error) = files::remove_if_any(&lock) {
                tracing::warn!("`{}` stays: {error}", lock.display());
            }
        }
        Self {
            folder,
            is_whole: Cell::new(false),
        }
    }

    /// Record one version. A version that is the last one already changes nothing.
    pub async fn keep(&self, version: &Version<'_>) -> io::Result<()> {
        if !self.is_whole.get() {
            self.make().await?;
        }
        let kept = self.commit(version).await;
        // A part of the repository can be gone, so the next try makes it first.
        self.is_whole.set(kept.is_ok());
        kept
    }

    /// Whether git can read each version. A folder with no repository has none. An
    /// error says that git did not run to its end, so nobody knows it.
    pub async fn is_readable(folder: PathBuf) -> io::Result<bool> {
        if !folder.join(".git").exists() {
            return Ok(true);
        }
        // `new` removes the locks, and a check changes nothing.
        let own = Self {
            folder,
            is_whole: Cell::new(false),
        };
        let words = [
            "fsck",
            "--connectivity-only",
            "--no-dangling",
            "--no-progress",
        ];
        let done = own.run(&words, "", None, LIMIT_OF_A_CHECK).await?;
        Ok(done.is_ok)
    }

    /// Make the repository. A crash can leave a part of one, and no file says that
    /// it is whole. In a whole one, git changes no version here.
    async fn make(&self) -> io::Result<()> {
        files::create_folder(&self.folder)?;
        let words = [
            "init",
            "--quiet",
            "--template=",
            "--shared=0600",
            "--initial-branch=items",
        ];
        self.git(&words, "", None).await.map(drop)
    }

    async fn commit(&self, version: &Version<'_>) -> io::Result<()> {
        // The content comes from the caller, because the file can have a later one.
        let words = ["hash-object", "-w", "--no-filters", "--stdin"];
        let blob = self.git(&words, version.content, None).await?;
        let entry = format!("100644,{},{}", blob.trim(), version.file);
        let words = ["update-index", "--add", "--cacheinfo", &entry];
        self.git(&words, "", None).await?;
        let tree = self.git(&["write-tree"], "", None).await?;
        // The first version has no last one.
        let last = self.git(&["rev-parse", "--quiet", "--verify", "HEAD:"], "", None);
        if last.await.is_ok_and(|last| last == tree) {
            return Ok(());
        }
        let words = [
            "commit",
            "--quiet",
            "--no-verify",
            "--no-gpg-sign",
            "--cleanup=verbatim",
            "--file=-",
        ];
        self.git(&words, version.what, Some(version)).await?;
        Ok(())
    }

    async fn git(
        &self,
        words: &[&str],
        stdin: &str,
        author: Option<&Version<'_>>,
    ) -> io::Result<String> {
        let done = self.run(words, stdin, author, LIMIT).await?;
        if done.is_ok {
            return Ok(String::from_utf8_lossy(&done.stdout).into_owned());
        }
        let cause = String::from_utf8_lossy(&done.stderr);
        let cause = cause.trim();
        Err(io::Error::other(format!(
            "`git {}` failed: {cause}",
            words[0]
        )))
    }

    async fn run(
        &self,
        words: &[&str],
        stdin: &str,
        author: Option<&Version<'_>>,
        limit: Duration,
    ) -> io::Result<Finished> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, "the program `git` is missing");
        let mut command = Command::new(git().ok_or_else(missing)?);
        command.env_clear().current_dir(&self.folder);
        if let Some(path) = std::env::var_os("PATH") {
            command.env("PATH", path);
        }
        for (name, value) in [
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_SYSTEM", "/dev/null"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_ATTR_NOSYSTEM", "1"),
            ("GIT_TERMINAL_PROMPT", "0"),
            // A repository above this folder is not the one of the items.
            ("GIT_DIR", ".git"),
            ("GIT_WORK_TREE", "."),
            ("GIT_COMMITTER_NAME", "agents-army"),
            ("GIT_COMMITTER_EMAIL", ""),
            ("LC_ALL", "C"),
        ] {
            command.env(name, value);
        }
        if let Some(author) = author {
            command.env("GIT_AUTHOR_NAME", author.by);
            command.env("GIT_AUTHOR_EMAIL", "");
            command.env("GIT_AUTHOR_DATE", author.at);
        }
        command.arg("--no-pager");
        for value in CONFIGURATION {
            command.args(["-c", value]);
        }
        command.args(words);
        process::run(command, stdin.as_bytes(), limit).await
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;

    use super::*;

    const AT: &str = "2026-12-28T09:12:00Z";

    async fn keep(history: &History, content: &str, by: &str) {
        let version = Version {
            file: "d1.md",
            content,
            by,
            at: AT,
            what: "d1: a change",
        };
        history.keep(&version).await.unwrap();
    }

    async fn log(history: &History) -> Vec<String> {
        let form = "--format=%an|%ae|%aI|%cn|%ce|%s|%G?";
        let words = ["log", "--reverse", form];
        let log = history.git(&words, "", None).await.unwrap();
        log.lines().map(str::to_owned).collect()
    }

    /// A file that shows whether a program of the configuration ran.
    fn trap(root: &Path) -> (PathBuf, PathBuf) {
        let (program, mark) = (root.join("trap"), root.join("ran"));
        fs::write(&program, format!("#!/bin/sh\ntouch {}\n", mark.display())).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        (program, mark)
    }

    // VERIFIES inbox:history-is-kept
    #[tokio::test]
    async fn each_version_has_its_author_and_its_time() {
        let root = tempfile::tempdir().unwrap();
        let history = History::new(root.path().join("items"));
        keep(&history, "one\n", "captain-shop").await;
        keep(&history, "two\n", "user").await;
        // The same change comes again after a crash.
        keep(&history, "two\n", "user").await;
        let expected = [
            "captain-shop||2026-12-28T09:12:00Z|agents-army||d1: a change|N",
            "user||2026-12-28T09:12:00Z|agents-army||d1: a change|N",
        ];
        assert_eq!(log(&history).await, expected);
        let first = history.git(&["show", "HEAD~1:d1.md"], "", None).await;
        assert_eq!(first.unwrap(), "one\n");
    }

    // VERIFIES inbox:history-is-kept
    #[tokio::test]
    async fn a_half_made_repository_becomes_whole() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("items");
        // A crash leaves the first parts that git makes.
        let refs = folder.join(".git/refs");
        fs::create_dir_all(&refs).unwrap();
        fs::write(folder.join(".git/HEAD"), "ref: refs/heads/items\n").unwrap();
        let history = History::new(folder.clone());
        keep(&history, "one\n", "user").await;
        // A later start and a loss during the run change no version.
        let history = History::new(folder.clone());
        keep(&history, "two\n", "user").await;
        assert_eq!(log(&history).await.len(), 2);
        fs::remove_dir_all(folder.join(".git")).unwrap();
        let version = Version {
            file: "d1.md",
            content: "three\n",
            by: "user",
            at: AT,
            what: "d1: a change",
        };
        assert!(history.keep(&version).await.is_err());
        history.keep(&version).await.unwrap();
        assert_eq!(log(&history).await.len(), 1);
    }

    // VERIFIES inbox:history-is-kept
    #[tokio::test]
    async fn a_stopped_git_and_a_program_of_the_configuration_change_nothing() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("items");
        keep(&History::new(folder.clone()), "one\n", "user").await;
        let (program, mark) = trap(root.path());
        let hooks = folder.join(".git/hooks");
        fs::create_dir_all(&hooks).unwrap();
        for hook in [
            "pre-commit",
            "commit-msg",
            "post-commit",
            "reference-transaction",
        ] {
            fs::copy(&program, hooks.join(hook)).unwrap();
        }
        let more = format!(
            "[core]\n\tfsmonitor = {0}\n\teditor = {0}\n\tpager = {0}\n[commit]\n\tgpgSign = \
             true\n[gpg]\n\tprogram = {0}\n[user]\n\tname = heron\n\temail = heron@pond\n",
            program.display()
        );
        let file = folder.join(".git/config");
        fs::write(&file, fs::read_to_string(&file).unwrap() + &more).unwrap();
        for lock in LOCKS {
            fs::write(folder.join(".git").join(lock), "").unwrap();
        }
        let history = History::new(folder);
        keep(&history, "two\n", "user").await;
        assert!(!mark.exists(), "a program of the configuration ran");
        let log = log(&history).await;
        assert_eq!(log.len(), 2);
        assert!(log.iter().all(|line| !line.contains("heron")), "{log:?}");
    }
}
