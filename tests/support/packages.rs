//! The folder of packages: an index for `uv` with no network.
//!
//! It holds small packages that a test makes, and the real tools of the checks,
//! which `get-tools.sh` downloads once for all tests.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// The Python version that the tools of the folder fit.
pub const PYTHON: &str = "3.14";

/// The file `WHEEL` of a wheel with only Python in it.
const WHEEL: &str =
    "Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: true\nTag: py3-none-any\n";

/// An index in a folder of its own.
pub struct Packages {
    pub dir: PathBuf,
}

impl Packages {
    pub(super) fn create(dir: PathBuf) -> Self {
        fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        Self { dir }
    }

    /// Add a wheel with one module. `needs` holds requirements, such as
    /// `other==1.0.0` or `other @ https://files.example.com/other.whl`.
    #[track_caller]
    pub fn add_wheel(&self, name: &str, version: &str, needs: &[&str], module: &str) -> PathBuf {
        let info = format!("{name}-{version}.dist-info");
        let files = [
            (format!("{name}.py"), module.to_owned()),
            (format!("{info}/METADATA"), metadata(name, version, needs)),
            (format!("{info}/WHEEL"), WHEEL.to_owned()),
            (
                format!("{info}/RECORD"),
                format!("{name}.py,,\n{info}/METADATA,,\n{info}/WHEEL,,\n{info}/RECORD,,\n"),
            ),
        ];
        let path = self.dir.join(format!("{name}-{version}-py3-none-any.whl"));
        write_zip(&path, &files);
        path
    }

    /// Add a wheel of a tool that always ends with an error of its own.
    #[track_caller]
    pub fn add_a_broken_tool(&self, name: &str, version: &str) -> PathBuf {
        let info = format!("{name}-{version}.dist-info");
        let module = "import sys\n\n\ndef main() -> None:\n    \
                      print(\"The tool is broken.\", file=sys.stderr)\n    sys.exit(3)\n\n\n\
                      if __name__ == \"__main__\":\n    main()\n";
        let files = [
            (format!("{name}.py"), module.to_owned()),
            (format!("{info}/METADATA"), metadata(name, version, &[])),
            (format!("{info}/WHEEL"), WHEEL.to_owned()),
            (
                format!("{info}/entry_points.txt"),
                format!("[console_scripts]\n{name} = {name}:main\n"),
            ),
            (
                format!("{info}/RECORD"),
                format!(
                    "{name}.py,,\n{info}/METADATA,,\n{info}/WHEEL,,\n\
                     {info}/entry_points.txt,,\n{info}/RECORD,,\n"
                ),
            ),
        ];
        let path = self.dir.join(format!("{name}-{version}-py3-none-any.whl"));
        write_zip(&path, &files);
        path
    }

    /// Add a package that exists only as source code. A build of it creates the
    /// file `mark`, so a test sees whether code of the package ran.
    #[track_caller]
    pub fn add_source_only(&self, name: &str, version: &str, mark: &Path) -> PathBuf {
        let top = format!("{name}-{version}");
        let backend = format!(
            "open({:?}, 'w').close()\nraise SystemExit('a build ran')\n",
            mark.display().to_string()
        );
        let project = format!(
            "[build-system]\nrequires = []\nbuild-backend = \"backend\"\nbackend-path = [\".\"]\n\n\
             [project]\nname = \"{name}\"\ndynamic = [\"version\", \"dependencies\"]\n"
        );
        // Without this line, `uv` reads the needs of the package with no build.
        let only_a_build_tells_the_needs = metadata(name, version, &[])
            .replace("Metadata-Version: 2.1", "Metadata-Version: 2.2")
            + "Dynamic: Requires-Dist\n";
        let files = [
            (format!("{top}/PKG-INFO"), only_a_build_tells_the_needs),
            (format!("{top}/pyproject.toml"), project),
            (format!("{top}/backend.py"), backend),
            (format!("{top}/{name}.py"), String::new()),
        ];
        let path = self.dir.join(format!("{top}.zip"));
        write_zip(&path, &files);
        path
    }

    /// Add the real ruff, mypy, and pytest, with what they need.
    #[track_caller]
    pub fn add_the_tools_of_the_checks(&self) {
        let wheels = downloaded().join("wheels");
        let entries = fs::read_dir(&wheels)
            .unwrap_or_else(|error| panic!("tests/support/get-tools.sh did not run: {error}"));
        for wheel in entries.flatten() {
            let place = self.dir.join(wheel.file_name());
            std::os::unix::fs::symlink(wheel.path(), &place)
                .unwrap_or_else(|error| panic!("{}: {error}", place.display()));
        }
    }

    /// The version of a tool in the folder, such as the one of `ruff`.
    #[track_caller]
    #[must_use]
    pub fn version_of(&self, tool: &str) -> String {
        let start = format!("{tool}-");
        let names = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        names
            .filter_map(|entry| entry.file_name().into_string().ok())
            .find_map(|name| Some(name.strip_prefix(&start)?.split('-').next()?.to_owned()))
            .unwrap_or_else(|| panic!("no package `{tool}` in {}", self.dir.display()))
    }

    /// The text of `scripts/pyproject.toml` that names this folder as the index.
    #[track_caller]
    #[must_use]
    pub fn pyproject(&self) -> String {
        format!(
            "[project]\nname = \"scripts\"\nversion = \"1\"\nrequires-python = \"=={PYTHON}.*\"\n\
             dependencies = [\"ruff=={}\", \"mypy=={}\", \"pytest=={}\"]\n\n\
             [[tool.uv.index]]\nname = \"folder\"\nurl = \"{}\"\nformat = \"flat\"\ndefault = true\n\n\
             [tool.mypy]\nstrict = true\n\n[tool.ruff]\nline-length = 100\n",
            self.version_of("ruff"),
            self.version_of("mypy"),
            self.version_of("pytest"),
            self.dir.display(),
        )
    }
}

/// Set the last use of a package environment to a time before now.
#[track_caller]
pub fn set_last_use(environment: &Path, ago: Duration) {
    let file = environment.join("last-used");
    let time = SystemTime::now() - ago;
    fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|file| file.set_modified(time))
        .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
}

/// The Python that `get-tools.sh` linked.
#[track_caller]
pub(super) fn python() -> PathBuf {
    let link = downloaded().join("python");
    fs::canonicalize(&link)
        .unwrap_or_else(|error| panic!("tests/support/get-tools.sh did not run: {error}"))
}

fn downloaded() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-packages")
}

fn metadata(name: &str, version: &str, needs: &[&str]) -> String {
    let needs: Vec<String> = needs
        .iter()
        .map(|need| format!("Requires-Dist: {need}\n"))
        .collect();
    format!(
        "Metadata-Version: 2.1\nName: {name}\nVersion: {version}\n{}",
        needs.concat()
    )
}

#[track_caller]
fn write_zip(path: &Path, files: &[(String, String)]) {
    let write = || -> zip::result::ZipResult<()> {
        let mut zip = ZipWriter::new(File::create(path)?);
        let plain = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, text) in files {
            zip.start_file(name.as_str(), plain)?;
            zip.write_all(text.as_bytes())?;
        }
        zip.finish()?;
        Ok(())
    };
    write().unwrap_or_else(|error| panic!("{}: {error}", path.display()));
}
