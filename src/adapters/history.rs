//! The git repository with the history of the items. The program owns it, so git
//! reads no configuration of the user or of the host, and starts no hook, no
//! file monitor, no signature, no editor, and no pager.

use std::cell::Cell;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::fs::OFlags;
use rustix::io::Errno;
use tokio::process::Command;
use tokio::time::sleep;

use super::process::Finished;
use super::{files, process};

const LIMIT: Duration = Duration::from_secs(20);

/// How long a check of each version can take. A history of years has many files.
pub const LIMIT_OF_A_CHECK: Duration = Duration::from_secs(120);

/// The pause before the next try to get a turn.
const BEFORE_A_TRY: Duration = Duration::from_millis(5);

/// After this many bytes, a look at each text asks git again, because the output of one
/// call has a limit.
const PART_OF_A_LOOK: u64 = 4 * 1024 * 1024;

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
    /// The text of the file, or `None` where the file goes away.
    pub content: Option<&'a str>,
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

/// A lock on a folder. `doctor` can look without the service, so a lock of the process alone
/// does not serve.
struct Lock(File);

/// A child process holds a copy of the file until its program starts.
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

type Try = fn(&File) -> Result<(), TryLockError>;

impl Lock {
    /// The result is `None` where no folder is, and on a file system without such locks.
    async fn get(folder: &Path, lock: Try, limit: Option<Instant>) -> io::Result<Option<Self>> {
        // The open of a pipe would wait for ever.
        let only_a_folder = OFlags::DIRECTORY.bits().cast_signed();
        let mut open = OpenOptions::new();
        let folder = match open.read(true).custom_flags(only_a_folder).open(folder) {
            Err(error) if files::is_nothing(&error) => return Ok(None),
            folder => folder?,
        };
        loop {
            match lock(&folder) {
                Ok(()) => return Ok(Some(Self(folder))),
                Err(TryLockError::Error(_)) => return Ok(None),
                Err(TryLockError::WouldBlock) if limit.is_some_and(|end| end < Instant::now()) => {
                    let why = "a new version did not end in time";
                    return Err(io::Error::new(io::ErrorKind::TimedOut, why));
                }
                Err(TryLockError::WouldBlock) => sleep(BEFORE_A_TRY).await,
            }
        }
    }
}

/// While it lives, no version comes into the history beside a look. git writes the parts of
/// a version one after the other, so a check between them finds a part missing. Several
/// looks have their turn at the same time.
struct Turn {
    _lock: Option<Lock>,
}

impl Turn {
    /// Wait for a look, up to this moment. A git that hangs keeps no look for ever.
    async fn of_a_look(folder: &Path, limit: Instant) -> io::Result<Self> {
        Self::get(folder, File::try_lock_shared, Some(limit)).await
    }

    /// Wait for a new version, as long as the looks need. The version is on the disk until
    /// then, and no command waits for it.
    async fn of_a_version(folder: &Path) -> io::Result<Self> {
        Self::get(folder, File::try_lock, None).await
    }

    async fn get(folder: &Path, lock: Try, limit: Option<Instant>) -> io::Result<Self> {
        // Who waits holds the door, so a row of looks or of versions lets the others in.
        let _door = Lock::get(&folder.join(".git"), File::try_lock, limit).await?;
        let lock = Lock::get(folder, lock, limit).await?;
        Ok(Self { _lock: lock })
    }
}

/// Whether another look can work after this error: no turn came in time, or the host was
/// out of files or memory for a moment.
fn can_pass(error: &io::Error) -> bool {
    let of_the_host = [Errno::MFILE, Errno::NFILE, Errno::NOMEM];
    error.kind() == io::ErrorKind::TimedOut
        || Errno::from_io_error(error).is_some_and(|error| of_the_host.contains(&error))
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
    /// It waits for each look at the history, which can take minutes.
    pub async fn keep(&self, version: &Version<'_>) -> io::Result<()> {
        files::create_folder(&self.folder)?;
        let _turn = Turn::of_a_version(&self.folder).await?;
        if !self.is_whole.get() {
            self.make().await?;
        }
        let kept = self.commit(version).await;
        // A part of the repository can be gone, so the next try makes it first.
        self.is_whole.set(kept.is_ok());
        kept
    }

    /// Whether git can read each version. A folder with no repository has none. An
    /// error says that git did not run to its end, or that no turn came, so nobody
    /// knows it.
    pub async fn is_readable(folder: PathBuf) -> io::Result<bool> {
        Self::is_readable_within(folder, LIMIT_OF_A_CHECK).await
    }

    async fn is_readable_within(folder: PathBuf, limit: Duration) -> io::Result<bool> {
        if !folder.join(".git").exists() {
            return Ok(true);
        }
        let end = Instant::now() + limit;
        let _turn = match Turn::of_a_look(&folder, end).await {
            Err(error) if !can_pass(&error) => return Ok(false),
            turn => turn?,
        };
        let left = end.saturating_duration_since(Instant::now());
        Self::to_look_at(folder).check(left).await
    }

    /// `new` removes the locks of git, and a look changes nothing.
    const fn to_look_at(folder: PathBuf) -> Self {
        Self {
            folder,
            is_whole: Cell::new(false),
        }
    }

    async fn check(&self, limit: Duration) -> io::Result<bool> {
        let words = [
            "fsck",
            "--connectivity-only",
            "--no-dangling",
            "--no-progress",
        ];
        let done = self.run(&words, "", None, limit).await?;
        Ok(done.is_ok)
    }

    /// Hand over each text that the repository ever got: the versions of the files, and
    /// what changed in each one. An error says that a part of them is missing.
    pub async fn read_each(folder: PathBuf, mut take: impl FnMut(&str)) -> io::Result<()> {
        if !files::is_taken(&folder.join(".git"))? {
            return Ok(());
        }
        let _turn = Turn::of_a_look(&folder, Instant::now() + LIMIT_OF_A_CHECK).await?;
        let own = Self::to_look_at(folder);
        if !own.check(LIMIT_OF_A_CHECK).await? {
            return Err(io::Error::other("git finds a damaged part in it"));
        }
        // The list of the files in each version holds no text of its own.
        let form = "--batch-check=%(objecttype) %(objectsize) %(objectname)";
        let words = ["cat-file", "--batch-all-objects", form];
        let list = own.git_within(&words, "", None, LIMIT_OF_A_CHECK).await?;
        let list = String::from_utf8_lossy(&list).into_owned();
        let mut objects = list.lines().filter(|line| !line.starts_with("tree "));
        loop {
            let (mut names, mut size) = (String::new(), 0);
            for line in objects.by_ref() {
                let mut words = line.split(' ').skip(1);
                let own_size = words.next().and_then(|size| size.parse::<u64>().ok());
                names.extend(words.next());
                names.push('\n');
                size += own_size.unwrap_or_default();
                if size >= PART_OF_A_LOOK {
                    break;
                }
            }
            if names.is_empty() {
                return Ok(());
            }
            let words = ["cat-file", "--batch"];
            let texts = own.git_within(&words, &names, None, LIMIT_OF_A_CHECK);
            take(&String::from_utf8_lossy(&texts.await?));
        }
    }

    /// Make the repository. A crash can leave a part of one, and no file says that
    /// it is whole. In a whole one, git changes no version here.
    async fn make(&self) -> io::Result<()> {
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
        if let Some(content) = version.content {
            let words = ["hash-object", "-w", "--no-filters", "--stdin"];
            let blob = self.git(&words, content, None).await?;
            let entry = format!("100644,{},{}", blob.trim(), version.file);
            let words = ["update-index", "--add", "--cacheinfo", &entry];
            self.git(&words, "", None).await?;
        } else {
            let words = ["update-index", "--force-remove", "--", version.file];
            self.git(&words, "", None).await?;
        }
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
        let stdout = self.git_within(words, stdin, author, LIMIT).await?;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    }

    async fn git_within(
        &self,
        words: &[&str],
        stdin: &str,
        author: Option<&Version<'_>>,
        limit: Duration,
    ) -> io::Result<Vec<u8>> {
        let done = self.run(words, stdin, author, limit).await?;
        if done.is_ok {
            return Ok(done.stdout);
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
        process::run(command, stdin.as_bytes(), limit, process::Ends::TheGroup).await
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
            content: Some(content),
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

    // VERIFIES service:damaged-file-stops-only-itself
    #[tokio::test]
    async fn a_look_beside_new_versions_finds_no_damage() {
        // Both limits are far above what the test needs. It ends by itself, so its folder
        // goes away also where a fault keeps the looks out.
        const MOST: usize = 500;
        const LONGEST: Duration = Duration::from_secs(60);
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("items");
        let history = History::new(folder.clone());
        keep(&history, "first\n", "user").await;
        let ended = Cell::new(false);
        let writes = async {
            let mut count = 1;
            while !ended.get() && count < MOST {
                keep(&history, &format!("{count}\n"), "user").await;
                count += 1;
            }
            count
        };
        let looks = async {
            let mut damaged = 0;
            for _ in 0..30 {
                let is_readable = History::is_readable(folder.clone()).await;
                let is_read = History::read_each(folder.clone(), |_| ()).await;
                damaged += usize::from(!is_readable.unwrap()) + usize::from(is_read.is_err());
            }
            ended.set(true);
            damaged
        };
        let both = async { tokio::join!(writes, looks) };
        let Ok((count, damaged)) = tokio::time::timeout(LONGEST, both).await else {
            panic!("the looks and the versions did not end in {LONGEST:?}");
        };
        assert_eq!(damaged, 0);
        assert!(count < MOST, "{count} versions came, and the looks waited");
        assert_eq!(log(&history).await.len(), count);
    }

    // VERIFIES service:damaged-file-stops-only-itself
    #[tokio::test]
    async fn a_look_with_no_turn_ends_and_finds_no_damage() {
        const SHORT: Duration = Duration::from_millis(50);
        const LONG: Duration = Duration::from_secs(20);
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("items");
        keep(&History::new(folder.clone()), "one\n", "user").await;
        let version = Turn::of_a_version(&folder).await.unwrap();
        // One look waits for the turn, and the other one waits behind it.
        let look = || History::is_readable_within(folder.clone(), SHORT);
        let both = async { tokio::join!(look(), look()) };
        let Ok(looks) = tokio::time::timeout(LONG, both).await else {
            panic!("a look still waits after {LONG:?}");
        };
        for look in <[_; 2]>::from(looks) {
            assert_eq!(look.unwrap_err().kind(), io::ErrorKind::TimedOut);
        }
        drop(version);
        let look = History::is_readable_within(folder, LONG).await;
        assert!(look.unwrap());
    }

    // VERIFIES service:damaged-file-stops-only-itself
    #[tokio::test]
    async fn a_pipe_in_the_place_of_the_history_is_a_damage() {
        let root = tempfile::tempdir().unwrap();
        let git = root.path().join(".git");
        let made = std::process::Command::new("mkfifo").arg(&git).status();
        assert!(made.unwrap().success());
        let look = History::is_readable(root.path().to_owned()).await;
        assert!(!look.unwrap());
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
            content: Some("three\n"),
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
