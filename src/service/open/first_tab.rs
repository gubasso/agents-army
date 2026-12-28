//! The programs in the first tab of a new window.

use crate::adapters::environment::Variables;
use crate::adapters::process::find_program;
use crate::config::Configuration;
use crate::domain::text::visible;

const KEY: [&str; 2] = ["places", "first_tab"];

/// The commands, with a warning for each one that cannot start. No text reaches
/// a shell.
pub fn commands(configuration: &Configuration, env: &Variables) -> (Vec<Vec<String>>, Vec<String>) {
    let path = env.get("PATH").map_or("", String::as_str);
    let (mut commands, mut warnings) = (Vec::new(), Vec::new());
    for text in configuration.texts(&KEY) {
        match command_of(&text, env, path) {
            Ok(command) => commands.push(command),
            Err(why) => warnings.push(format!(
                "`{}` of `places.first_tab` did not start: {why}",
                visible(&text)
            )),
        }
    }
    (commands, warnings)
}

fn command_of(text: &str, env: &Variables, path: &str) -> Result<Vec<String>, String> {
    let of = |name: &str| env.get(name).filter(|value| !value.trim().is_empty());
    let text = match text {
        "editor" => of("VISUAL")
            .or_else(|| of("EDITOR"))
            .map_or("vi", String::as_str),
        "shell" => of("SHELL").map_or("/bin/sh", String::as_str),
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
            ("VISUAL", " "),
            ("SHELL", "/bin/sh"),
        ]);
        let of = |text: &str, env: &Variables| command_of(text, env, "/bin");
        let expected = ["/bin/sh", "-c", "a b"].map(str::to_owned).to_vec();
        assert_eq!(of("editor", &own), Ok(expected.clone()));
        assert_eq!(of("sh -c \"a b\"", &own), Ok(expected));
        assert_eq!(of("shell", &own), Ok(vec!["/bin/sh".to_owned()]));
        assert_eq!(of("shell", &env(&[])), Ok(vec!["/bin/sh".to_owned()]));
        for text in ["", "sh 'a", "no-such-program --x"] {
            assert!(of(text, &own).is_err(), "{text}");
        }
    }
}
