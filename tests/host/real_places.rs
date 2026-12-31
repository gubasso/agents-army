//! The places of the person that one host test needs: two folders of the program
//! and one settings file. The test creates each of them, and never takes one that
//! is there. The tests at the end need no desktop, so a hook runs them.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

/// The layer that the settings of the program have in a profile.
const LAYER: &str = "agents-army";

/// What one run created. It goes away with this value, and nothing else does.
#[derive(Default)]
pub struct Created(Vec<Place>);

struct Place {
    path: PathBuf,
    /// The device and the number of the file. Another file can stand at the same path
    /// later, and it belongs to somebody else.
    own: (u64, u64),
}

fn number_of(path: &Path) -> io::Result<(u64, u64)> {
    let data = fs::symlink_metadata(path)?;
    Ok((data.dev(), data.ino()))
}

fn not_created(path: &Path, error: &io::Error) -> String {
    let path = path.display();
    if error.kind() == io::ErrorKind::AlreadyExists {
        format!(
            "`{path}` exists, so the test changes nothing there. It belongs to an \
             agents-army of this user, or to a run of this test that was killed."
        )
    } else {
        format!("the test cannot create `{path}`: {error}")
    }
}

impl Created {
    fn keep(&mut self, path: &Path) -> io::Result<()> {
        let own = number_of(path)?;
        // nextest shows this text when the test fails or gets killed.
        eprintln!(
            "If this test gets killed, this command removes what it created here:\n  \
             rm -r '{}'",
            path.display()
        );
        let path = path.to_owned();
        self.0.push(Place { path, own });
        Ok(())
    }

    /// The creation itself finds a folder that exists, so nobody can come between a
    /// look and the creation. A missing parent is an error too.
    pub fn folder(&mut self, path: &Path) -> Result<(), String> {
        let made = DirBuilder::new().mode(0o700).create(path);
        made.and_then(|()| self.keep(path))
            .map_err(|error| not_created(path, &error))
    }

    /// As [`Created::folder`], for a file with this text.
    pub fn file(&mut self, path: &Path, text: &str) -> Result<(), String> {
        let mut options = OpenOptions::new();
        let made = options.write(true).create_new(true).mode(0o600).open(path);
        made.and_then(|mut file| {
            self.keep(path)?;
            file.write_all(text.as_bytes())
        })
        .map_err(|error| not_created(path, &error))
    }
}

impl Drop for Created {
    fn drop(&mut self) {
        for place in self.0.iter().rev() {
            if number_of(&place.path).ok() != Some(place.own) {
                continue;
            }
            let removed = if place.path.is_dir() {
                fs::remove_dir_all(&place.path)
            } else {
                fs::remove_file(&place.path)
            };
            if let Err(error) = removed {
                eprintln!("`{}` stays: {error}", place.path.display());
            }
        }
    }
}

/// Whether the top-level list `layers` of a profile in YAML names the layer. It
/// reads the two usual forms of a list, `[a, b]` and one `- a` in each line.
fn has_the_layer(profile: &str) -> bool {
    let without_comment = |line: &str| {
        let end = line.find(" #").unwrap_or(line.len());
        line[..end].trim_end().to_owned()
    };
    let lines = profile
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'));
    let mut lines = lines.map(without_comment).filter(|line| !line.is_empty());
    let Some(first) = lines.find_map(|line| line.strip_prefix("layers:").map(str::to_owned)) else {
        return false;
    };
    // The next key at the start of a line ends the list.
    let rest = lines.take_while(|line| line.starts_with([' ', '-', ']']));
    let entries = std::iter::once(first).chain(rest).collect::<Vec<_>>();
    entries
        .iter()
        .flat_map(|line| line.split(','))
        .map(|entry| {
            entry
                .trim()
                .trim_start_matches("- ")
                .trim_matches(['[', ']', ' ', '"', '\''])
        })
        .any(|entry| entry == LAYER)
}

/// Fail where no profile in this folder uses the settings of the program. Which
/// profile the agent takes shows only after its start.
pub fn some_profile_has_the_layer(profiles: &Path) -> Result<(), String> {
    let folder = profiles.display();
    let files = fs::read_dir(profiles).map_err(|error| format!("`{folder}`: {error}"))?;
    let mut profiles = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|end| end == "yaml"))
        .filter_map(|path| fs::read_to_string(path).ok());
    if profiles.any(|text| has_the_layer(&text)) {
        return Ok(());
    }
    Err(format!(
        "no profile in `{folder}` has `{LAYER}` in its list `layers`, so the agent \
         would report no event"
    ))
}

mod tests {
    use super::*;

    #[test]
    fn a_place_that_exists_stays_with_its_content() {
        let home = tempfile::tempdir().unwrap();
        let (folder, file) = (home.path().join("state"), home.path().join("own.json"));
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("soldier"), "of the person").unwrap();
        fs::write(&file, "of the person").unwrap();

        let mut created = Created::default();
        let why = created.folder(&folder).unwrap_err();
        assert!(why.contains("state` exists"), "{why}");
        let why = created.file(&file, "of the test").unwrap_err();
        assert!(why.contains("own.json` exists"), "{why}");
        drop(created);

        for path in [folder.join("soldier"), file] {
            assert_eq!(fs::read_to_string(path).unwrap(), "of the person");
        }
    }

    #[test]
    fn a_failure_removes_only_what_the_run_created() {
        let home = tempfile::tempdir().unwrap();
        let path = |name: &str| home.path().join(name);
        fs::create_dir(path("state")).unwrap();
        fs::write(path("state/soldier"), "of the person").unwrap();

        let run = std::panic::catch_unwind(|| {
            let mut created = Created::default();
            created.folder(&path("run")).unwrap();
            created.file(&path("own.json"), "of the test").unwrap();
            fs::write(path("run/sock"), "of the test").unwrap();
            created.folder(&path("state")).unwrap();
        });
        assert!(run.is_err());

        assert!(!path("run").exists());
        assert!(!path("own.json").exists());
        let kept = fs::read_to_string(path("state/soldier")).unwrap();
        assert_eq!(kept, "of the person");
    }

    #[test]
    fn a_link_that_leads_nowhere_is_no_free_place() {
        let home = tempfile::tempdir().unwrap();
        let link = home.path().join("state");
        std::os::unix::fs::symlink(home.path().join("away"), &link).unwrap();
        let mut created = Created::default();
        assert!(created.folder(&link).is_err());
        assert!(created.file(&link, "of the test").is_err());
        drop(created);
        assert!(link.is_symlink());
        assert!(!home.path().join("away").exists());
    }

    #[test]
    fn a_place_of_somebody_else_at_the_same_path_stays() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("own.json");
        let mut created = Created::default();
        created.file(&file, "of the test").unwrap();
        let new = home.path().join("new.json");
        fs::write(&new, "of the person").unwrap();
        fs::rename(&new, &file).unwrap();
        drop(created);
        assert_eq!(fs::read_to_string(&file).unwrap(), "of the person");
    }

    #[test]
    fn a_missing_parent_is_not_created() {
        let home = tempfile::tempdir().unwrap();
        let mut created = Created::default();
        let why = created.folder(&home.path().join("none/state")).unwrap_err();
        assert!(why.contains("cannot create"), "{why}");
        assert!(!home.path().join("none").exists());
    }

    #[test]
    fn a_profile_needs_the_layer_of_the_program() {
        for with in [
            "layers: [base, agents-army]\n",
            "name: a\nlayers:\n  - base\n  - \"agents-army\" # its events\nmodel: b\n",
            "layers:\n- base\n\n# more\n- agents-army\n",
            "layers: [\n  base,\n  'agents-army',\n]\n",
        ] {
            assert!(has_the_layer(with), "{with}");
        }
        for without in [
            "",
            "layers: [base]\nother: [agents-army]\n",
            "layers:\n  - base\n  # - agents-army\nother:\n  - agents-army\n",
            "layers: [agents-army-old]\n",
            "deep:\n  layers: [agents-army]\n",
        ] {
            assert!(!has_the_layer(without), "{without}");
        }
        let home = tempfile::tempdir().unwrap();
        let look = || some_profile_has_the_layer(home.path());
        fs::write(home.path().join("notes.txt"), "layers: [agents-army]").unwrap();
        fs::write(home.path().join("a.yaml"), "layers: [base]").unwrap();
        assert!(look().is_err());
        fs::write(home.path().join("b.yaml"), "layers: [agents-army]").unwrap();
        assert_eq!(look(), Ok(()));
        assert!(some_profile_has_the_layer(&home.path().join("none")).is_err());
    }
}
