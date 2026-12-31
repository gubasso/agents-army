//! The programs in the first tab of a new session.

use crate::adapters::environment::Variables;
use crate::adapters::process::find_program;
use crate::config::Configuration;
use crate::domain::text::visible;

const KEY: [&str; 2] = ["places", "first_tab"];

/// Start the editor, and then the shell in its place. The words come as arguments,
/// so the script reads none of them as code. Ctrl-C reaches only the editor.
const THEN_A_SHELL: &str =
    r#"shell=$1; shift; trap : INT QUIT; "$@"; trap - INT QUIT; exec "$shell""#;

/// The commands, with a warning for each one that cannot start. No text reaches
/// a shell as code.
pub fn commands(configuration: &Configuration, env: &Variables) -> (Vec<Vec<String>>, Vec<String>) {
    let path = env.get("PATH").map_or("", String::as_str);
    let (mut commands, mut warnings) = (Vec::new(), Vec::new());
    for text in configuration.texts(&KEY) {
        let command = match text.as_str() {
            "editor" => editor(env, path, &mut warnings),
            text => command_of(text, env, path),
        };
        match command {
            Ok(command) => commands.push(command),
            Err(why) => warnings.push(format!(
                "`{}` of `places.first_tab` did not start: {why}",
                visible(&text)
            )),
        }
    }
    (commands, warnings)
}

/// The editor of the login shell, with a shell after its end. Without one, only the
/// shell.
fn editor(env: &Variables, path: &str, warnings: &mut Vec<String>) -> Result<Vec<String>, String> {
    let mut shell = command_of("shell", env, path)?;
    let Some(editor) = given(env, "EDITOR") else {
        warnings.push(
            "`EDITOR` is not set in your login shell, so a shell took the place of the editor"
                .to_owned(),
        );
        return Ok(shell);
    };
    let editor = command_of(editor, env, path)?;
    shell.truncate(1);
    let script = ["/bin/sh", "-c", THEN_A_SHELL, "sh"].map(str::to_owned);
    Ok(script.into_iter().chain(shell).chain(editor).collect())
}

fn given<'a>(env: &'a Variables, name: &str) -> Option<&'a str> {
    let value = env.get(name).map(String::as_str);
    value.filter(|value| !value.trim().is_empty())
}

fn command_of(text: &str, env: &Variables, path: &str) -> Result<Vec<String>, String> {
    let text = match text {
        "shell" => given(env, "SHELL").unwrap_or("/bin/sh"),
        text => text,
    };
    let words = shlex::split(text).filter(|words| !words.is_empty());
    let mut words = words.ok_or_else(|| "it is no command".to_owned())?;
    let program = find_program(&words[0], path)
        .ok_or_else(|| format!("no program `{}` is there", visible(&words[0])))?;
    words[0] = program.display().to_string();
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_has_the_program_of_the_user() {
        let env = |all: &[(&str, &str)]| -> Variables {
            let all = all.iter();
            all.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        let own = env(&[
            ("EDITOR", "sh -c 'a b'"),
            ("VISUAL", "sh"),
            ("SHELL", "/bin/sh"),
        ]);
        let of = |text: &str, env: &Variables| command_of(text, env, "/bin");
        let expected = ["/bin/sh", "-c", "a b"].map(str::to_owned).to_vec();
        let mut warnings = Vec::new();
        let with_an_editor = editor(&own, "/bin", &mut warnings).unwrap();
        assert_eq!(with_an_editor[..4], ["/bin/sh", "-c", THEN_A_SHELL, "sh"]);
        assert_eq!(with_an_editor[4], "/bin/sh");
        assert_eq!(with_an_editor[5..], expected);
        assert_eq!(warnings, [""; 0]);
        assert_eq!(of("sh -c \"a b\"", &own), Ok(expected));
        assert_eq!(of("shell", &own), Ok(vec!["/bin/sh".to_owned()]));
        assert_eq!(of("shell", &env(&[])), Ok(vec!["/bin/sh".to_owned()]));
        let shell = Ok(vec!["/bin/sh".to_owned()]);
        for none in [env(&[("VISUAL", "sh")]), env(&[("EDITOR", " ")])] {
            let mut warnings = Vec::new();
            assert_eq!(editor(&none, "/bin", &mut warnings), shell);
            assert_eq!(warnings.len(), 1);
            assert!(warnings[0].contains("`EDITOR`"), "{warnings:?}");
        }
        for text in ["", "sh 'a", "no-such-program --x"] {
            assert!(of(text, &own).is_err(), "{text}");
        }
    }
}
