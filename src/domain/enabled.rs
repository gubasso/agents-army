//! An agent that the user enabled, with the command that starts it.

use serde::{Deserialize, Serialize};

use super::template::fill;

/// The longest id.
const LONGEST: usize = 64;

/// The words in braces of a command and of the arguments.
const WORDS: [&str; 4] = ["dir", "socket_dir", "scratch", "program"];

/// One entry of `agents.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Enabled {
    /// The name of the agent in each key, option, and output.
    pub id: String,
    /// The program that starts the agent, and the words before the arguments of
    /// the profile.
    pub command: Vec<String>,
    /// The name of the profile, where it is not the id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// The arguments of the user for this agent. They stand behind those of the profile,
    /// where none of them can take the message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

/// What the words in braces stand for.
#[derive(Clone, Copy, Debug)]
pub struct Surroundings<'a> {
    pub dir: &'a str,
    pub socket_dir: &'a str,
    pub scratch: &'a str,
    /// The path of this program.
    pub program: &'a str,
}

impl Surroundings<'_> {
    /// Each word with the values in it. Each other brace stays as it is.
    fn fill(&self, words: &[String]) -> Vec<String> {
        let [dir, socket_dir, scratch, program] = WORDS;
        let values = [
            (dir, self.dir),
            (socket_dir, self.socket_dir),
            (scratch, self.scratch),
            (program, self.program),
        ];
        fill(words, &values)
    }
}

impl Enabled {
    /// The name of the profile that says how to talk to the agent.
    pub fn profile(&self) -> &str {
        self.profile.as_deref().unwrap_or(&self.id)
    }

    /// Whether the command needs the folders of a soldier, so nobody can run it as
    /// it is.
    pub fn needs_a_soldier(&self) -> bool {
        let folders = ["{dir}", "{socket_dir}", "{scratch}"];
        let mut words = self.command.iter();
        words.any(|word| folders.iter().any(|folder| word.contains(folder)))
    }

    /// The words of the command for one process. The program can start with `~/`,
    /// which stands for `home`.
    pub fn words(&self, around: &Surroundings<'_>, home: &str) -> Vec<String> {
        let mut words = around.fill(&self.command);
        if let Some(program) = words.first_mut()
            && let Some(rest) = program.strip_prefix("~/")
        {
            *program = format!("{}/{rest}", home.trim_end_matches('/'));
        }
        words
    }

    /// The arguments of the user for one process.
    pub fn arguments(&self, around: &Surroundings<'_>) -> Vec<String> {
        around.fill(&self.args)
    }
}

/// Whether a text has the form of an id.
pub fn is_id(text: &str) -> bool {
    let is_sign = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    (1..=LONGEST).contains(&text.len()) && text.bytes().all(is_sign)
}

/// Whether a text names a program that means the same in each folder and in each
/// soldier.
pub fn is_program(text: &str) -> bool {
    let is_path = text.starts_with('/') || text.starts_with("~/");
    let mut words = WORDS.iter();
    let holds_a_word = words.any(|word| text.contains(&format!("{{{word}}}")));
    !text.is_empty() && !holds_a_word && (is_path || !text.contains('/')) && !text.ends_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES agents:command-comes-only-from-the-list
    #[test]
    fn a_command_holds_the_folders_of_its_soldier() {
        let words = [
            "~/bin/cage",
            "--open={socket_dir}",
            "{scratch}:{dir}",
            "~/x",
            "{program}",
        ];
        let own = Enabled {
            id: "codex-safe".to_owned(),
            command: words.map(str::to_owned).into(),
            profile: Some("codex".to_owned()),
            args: [
                "--open={dir}:{socket_dir}",
                "{scratch}/{rules}",
                "{program}{}",
                "~/x",
            ]
            .map(str::to_owned)
            .into(),
        };
        let around = Surroundings {
            dir: "/work/{scratch}",
            socket_dir: "/run/one",
            scratch: "/state/one",
            program: "/bin/agents-army",
        };
        assert_eq!(
            own.words(&around, "/home/me"),
            [
                "/home/me/bin/cage",
                "--open=/run/one",
                "/state/one:/work/{scratch}",
                "~/x",
                "/bin/agents-army"
            ]
        );
        // A brace that is no such word stays.
        assert_eq!(
            own.arguments(&around),
            [
                "--open=/work/{scratch}:/run/one",
                "/state/one/{rules}",
                "/bin/agents-army{}",
                "~/x"
            ]
        );
        assert_eq!(own.profile(), "codex");
        assert!(own.needs_a_soldier());
        let own = Enabled {
            profile: None,
            ..own
        };
        assert_eq!(own.profile(), "codex-safe");
        let own = Enabled {
            command: vec!["cage".to_owned(), "{program}".to_owned()],
            ..own
        };
        assert!(!own.needs_a_soldier());
    }

    #[test]
    fn an_id_and_a_program_have_a_form() {
        for right in ["a", "codex-safe", "2", &"a".repeat(64)] {
            assert!(is_id(right), "{right}");
        }
        for wrong in ["", "Codex", "a_b", "a/b", "é", &"a".repeat(65)] {
            assert!(!is_id(wrong), "{wrong}");
        }
        for right in ["codex", "/usr/bin/codex", "~/bin/codex"] {
            assert!(is_program(right), "{right}");
        }
        for wrong in [
            "",
            "bin/codex",
            "./codex",
            "/usr/bin/",
            "~other/x",
            "/{dir}/run",
            "{program}",
            "~/{scratch}/run",
            "/a{socket_dir}",
        ] {
            assert!(!is_program(wrong), "{wrong}");
        }
    }
}
