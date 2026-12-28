//! The commands of a script and the editor of the user, which wait for the test.

use std::path::{Path, PathBuf};

use rustix::process::Signal;

use super::process::{is_running, signal};
use super::protocol::Order;
use super::server::Fake;

/// One run of a command that [`super::World::install_command`] installed.
#[derive(Clone)]
pub struct CommandRun {
    pub(super) fake: Fake,
}

impl CommandRun {
    #[must_use]
    pub fn argv(&self) -> &[String] {
        &self.fake.hello.argv
    }

    #[must_use]
    pub fn env(&self, name: &str) -> Option<&str> {
        self.fake.hello.env.get(name).map(String::as_str)
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.fake.hello.dir
    }

    #[must_use]
    pub fn pid(&self) -> i32 {
        self.fake.hello.pid
    }

    #[must_use]
    pub fn runs(&self) -> bool {
        self.fake.runs() && is_running(self.pid())
    }

    #[track_caller]
    pub fn print(&self, text: &str) {
        self.fake.order(Order::Print {
            stdout: text.to_owned(),
            stderr: String::new(),
        });
    }

    #[track_caller]
    pub fn print_error(&self, text: &str) {
        self.fake.order(Order::Print {
            stdout: String::new(),
            stderr: text.to_owned(),
        });
    }

    /// Everything on the stdin of the command, until its end.
    #[track_caller]
    #[must_use]
    pub fn read_stdin(&self) -> String {
        let text = self.fake.order(Order::ReadStdin);
        text.as_str().unwrap_or_default().to_owned()
    }

    /// Ask on the terminal of the command. The answer comes when somebody typed
    /// it, so this gives the way to it.
    #[track_caller]
    #[must_use]
    pub fn ask(&self, prompt: &str, hidden: bool) -> TypedAnswer {
        TypedAnswer(self.fake.send(Order::AskOnTheTerminal {
            prompt: prompt.to_owned(),
            hidden,
        }))
    }

    #[track_caller]
    pub fn end(&self, code: i32) {
        self.fake.order(Order::End { code });
        super::wait::wait_for("end of the command", || (!self.runs()).then_some(()));
    }

    pub fn kill(&self) {
        signal(self.pid(), Signal::KILL);
    }
}

/// The line that somebody types for a command.
pub struct TypedAnswer(std::sync::mpsc::Receiver<serde_json::Value>);

impl TypedAnswer {
    #[track_caller]
    #[must_use]
    pub fn wait(self) -> String {
        let answer = self.0.recv_timeout(super::wait::SOON);
        let answer = answer.unwrap_or_else(|_| panic!("nobody typed a line for the command"));
        answer.as_str().unwrap_or_default().to_owned()
    }
}

/// The editor `quill` with an open file. The test is the user who edits.
#[derive(Clone)]
pub struct Editor {
    pub(super) fake: Fake,
}

impl Editor {
    /// The file that the editor got.
    #[track_caller]
    #[must_use]
    pub fn file(&self) -> PathBuf {
        let argv = &self.fake.hello.argv;
        assert!(argv.len() > 1, "the editor got no file");
        self.fake.hello.dir.join(&argv[argv.len() - 1])
    }

    #[track_caller]
    #[must_use]
    pub fn read(&self) -> String {
        let file = self.file();
        std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
    }

    /// Save another text to the file.
    #[track_caller]
    pub fn save(&self, text: &str) {
        let file = self.file();
        std::fs::write(&file, text).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    }

    /// Show another text, as after the user opened a file.
    #[track_caller]
    pub fn draw(&self, text: &str) {
        self.fake.order(Order::Draw {
            text: text.to_owned(),
        });
    }

    #[track_caller]
    pub fn close(&self) {
        self.fake.order(Order::End { code: 0 });
    }
}
