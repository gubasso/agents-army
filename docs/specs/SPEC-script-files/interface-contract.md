# Script Files interface contract

The public interface of `SPEC-script-files.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                              | Flag or argument | Value                                     | Default       | Rule                                                                                                                        |
| ------------------------------------ | ---------------- | ----------------------------------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `agents-army script check`           | `<file or slug>` | a file, `-` for stdin, or a queued script | required      | `script-files:queue-refuses-a-failed-check`                                                                                 |
| `agents-army script check`           | `--json`         | none                                      | off           | `script-files:queue-refuses-a-failed-check`                                                                                 |
| `agents-army script preview`         | `<file or slug>` | a file, or a queued script                | required      | `script-files:preview-changes-nothing`                                                                                      |
| `agents-army script template <name>` | `--python`       | none                                      | steps in YAML | `script-files:new-script-starts-from-a-template`                                                                            |
| `agents-army script lock <file>`     | none             | none                                      | none          | `script-files:lock-file-is-enforced`, `script-files:packages-come-ready-built`, `script-files:packages-come-from-one-index` |

A value with the name of a script in the queue means that script. For a file with the same name, write its path with `./`.

## File formats

### A script of steps, `<name>.yaml`

- Encoding and syntax: UTF-8 YAML
- Rule: `script-files:steps-start-no-shell`

```yaml
version: 1
reason: "Push the branch of the login work. The hooks passed."
timeout: 5m
steps:
  - run: [git, push, -u, origin, add-login]
    in: ~/Projects/shop@login
  - secret: { save: token, text: "A new forge token with the repo scope." }
  - run: [gh, auth, login, --with-token]
    input: token
    expect: "Logged in"
```

| Field     | Type     | Required | Meaning                       |
| --------- | -------- | -------- | ----------------------------- |
| `version` | integer  | yes      | 1                             |
| `reason`  | string   | yes      | why the user runs it          |
| `timeout` | duration | no       | the limit of the whole script |
| `steps`   | list     | yes      | one step or more, in order    |

| Field of a `run` step | Type            | Required | Meaning                                                                                                                                                                                                           |
| --------------------- | --------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `run`                 | list of strings | yes      | the program and its arguments. `{name}` stands for a saved value, inside one argument but never in the program. `{{name}}` gives the text `{name}`. Any other text in braces, such as `stash@{0}`, stays as it is |
| `in`                  | path            | no       | the folder. Without it, the folder where the session was when it sent the script                                                                                                                                  |
| `input`               | name            | no       | a saved value or secret, for the standard input                                                                                                                                                                   |
| `line_end`            | boolean         | no       | `true` adds a line end after the input. Without it, no line end                                                                                                                                                   |
| `expect`              | string          | no       | a text that the output must hold, else the step fails                                                                                                                                                             |
| `timeout`             | duration        | no       | the limit of this step. Without it, the one of the script, else the one in `run.command_timeout`                                                                                                                  |

A name of a value starts with a letter or `_`, and holds only letters, digits, and `_`. If a text in braces has this form, or `input` holds a name, and no earlier step saves that name, the finding is `shape/invalid`. So `run: [git, tag, "v{release}"]` after `ask: { save: version, ... }` is refused, and the finding names `release`. For a text in braces, its correction also names the form `{{name}}`. For example, `@{upstream}` of git is written as `@{{upstream}}`.

When the script left out the step that saves a value, by `else: skip` of a `confirm`, and no other step saved it, a step that uses this value fails before its command starts. The record names the value.

A step can also be a prompt: `pause`, `ask`, `secret`, `confirm`, or `choose`. The contract of the prompts gives their fields.

### A script in Python, `<name>.py`

- Encoding and syntax: UTF-8 Python, with inline script metadata for its Python version and packages, and `<name>.py.lock` beside it when it has packages
- Rule: `script-files:lock-file-is-enforced`

| Name in the module `agents_army`                             | Meaning                                                               |
| ------------------------------------------------------------ | --------------------------------------------------------------------- |
| `@script(reason=..., timeout=...)`                           | marks the one function that runs                                      |
| `read(args, cwd=..., timeout=...)`                           | runs a command that changes nothing, and returns its output           |
| `run(args, cwd=..., input=..., line_end=False, timeout=...)` | runs a command that makes a change                                    |
| `try_run(args, ...)`                                         | as `run`, and returns `Ok` or `Failed`                                |
| `CommandError`                                               | the error of `read` and `run`, with `args`, `exit_code`, and `stderr` |

### `scripts/pyproject.toml` in the configuration folder

- Encoding and syntax: UTF-8 TOML
- Rule: `script-files:environment-comes-from-the-program`

It holds `requires-python`, the exact versions of `ruff`, `mypy`, and `pytest`, and the tables `tool.ruff` and `tool.mypy`. The table `tool.uv.index` can name one other package index, which replaces PyPI. More than one entry is a mistake. A mistake in this file stops only the scripts in Python, and `agents-army doctor config` names it. No variable and no other file of `uv` changes the index.

For a download, the service gives `uv` only the names and the exact versions of the packages, from the header or the lock file, and the settings of this file. `uv` runs in a folder of the program, and reads no other configuration, no variable of a caller, and no file of a session. It takes a wheel only from the address that the index gives, with the hash of the lock file. The table `tool.uv` in the header is refused with `package/other-source`, and so is an address in the lock file that the index does not give. Each other table `tool` in the header is refused with `package/tool-table`. This happens before `uv` starts.

### The templates, `scripts/templates/` in the configuration folder

- Encoding and syntax: UTF-8, in the form of the script
- Rule: `script-files:new-script-starts-from-a-template`

| File             | `agents-army script template <name>` writes it as |
| ---------------- | ------------------------------------------------- |
| `steps.yaml`     | `<name>.yaml`                                     |
| `script.py`      | `<name>.py`, with `--python`                      |
| `test_script.py` | `test_<name>.py` beside it, with `--python`       |

The program ships these three. A file of the user with the same name replaces the shipped one. In both Python files and in their names, each `-` of `<name>` becomes `_`, so that the test can import the script. For example, `clean-up` gives `clean_up.py` and `test_clean_up.py`. In each template, `SCRIPT_NAME` stands for the name of the written script without its ending.

## Configuration keys

| Key                     | Type   | Default         | Allowed values            | Rule                                 |
| ----------------------- | ------ | --------------- | ------------------------- | ------------------------------------ |
| `scripts.checks."<id>"` | string | the level below | `error`, `warning`, `off` | `script-files:secret-checks-stay-on` |

An `<id>` that names no check is a mistake in the configuration.

## Machine output

### `agents-army script check --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `findings`
- Rule: `script-files:queue-refuses-a-failed-check`

```json
{
  "schema_version": 1,
  "findings": [
    { "id": "secret/literal", "level": "error", "line": 7, "text": "token = \"REDACTED\"", "fix": "Take the token with a secret prompt." }
  ]
}
```

| Field   | Type    | Always present | Meaning                                                                       |
| ------- | ------- | -------------- | ----------------------------------------------------------------------------- |
| `id`    | string  | yes            | the id of the check                                                           |
| `level` | string  | yes            | `error`, `warning`, or `accepted`                                             |
| `line`  | integer | yes            | the line, or 0 for the whole script                                           |
| `text`  | string  | yes            | the line, with each secret hidden                                             |
| `fix`   | string  | yes            | the correction, or the reason of an accepted finding, with each secret hidden |

### One step in the record of a script

- Stream: a member of `steps` in `agents-army script show --json`
- Format: one JSON object
- Rule: `script-files:each-step-is-recorded`

| Field        | Type                    | Always present | Meaning                                       |
| ------------ | ----------------------- | -------------- | --------------------------------------------- |
| `line`       | integer                 | yes            | the line of the step in the script            |
| `kind`       | string                  | yes            | `read`, `run`, or the kind of a prompt        |
| `command`    | list of strings or null | yes            | the program and its arguments, with no secret |
| `dir`        | string or null          | yes            | the folder                                    |
| `started_at` | date and time           | yes            | the start                                     |
| `seconds`    | number                  | yes            | the duration                                  |
| `exit_code`  | integer or null         | yes            | the exit code of the command                  |
| `stderr`     | string or null          | yes            | the error output                              |
| `stdout`     | string or null          | yes            | the normal output, at most 64 KiB             |
| `text`       | string or null          | yes            | the question of a prompt                      |
| `answer`     | string or null          | yes            | the answer of a prompt, or `received, hidden` |

## Error codes

Each code is the `id` of a finding, on stdout for `script check`, and on stderr for `script new`, `script preview`, and `script lock`. A finding with the level `error` ends each of these four with the exit code 1.

| Code                      | Level   | Condition                                                                                                                                                                                                                                 | Rule                                              |
| ------------------------- | ------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| `shape/invalid`           | error   | the file does not have one of the two forms, or a step names a value that no earlier step saves                                                                                                                                           | `script-files:queue-refuses-a-failed-check`       |
| `shell/started`           | error   | a command starts a shell, such as `sh`, `bash`, `dash`, `zsh`, `fish`, `ksh`, or `mksh`, also behind another program, or runs a text as a command, by the list below                                                                      | `script-files:no-script-starts-a-shell`           |
| `command/not-fixed`       | error   | the program of a step or a call is a saved value or is computed, also behind a wrapper of the list below                                                                                                                                  | `script-files:program-of-a-command-is-fixed`      |
| `variable/protected`      | error   | a command or a Python script sets a variable that can change which program runs, or that Bash reads or sets itself, by the list below                                                                                                     | `script-files:program-of-a-command-is-fixed`      |
| `text/control`            | error   | the text holds a control character other than a line feed or a tab                                                                                                                                                                        | `script-files:queue-refuses-a-failed-check`       |
| `environment/closed`      | error   | the sandbox of the session closes something that the check of a script in Python needs                                                                                                                                                    | `script-files:session-code-runs-as-the-session`   |
| `command/outside-library` | error   | a Python script starts a process without the library, or replaces its own, such as with `subprocess`, `os.system`, or `os.exec*`, or uses a name of the library that is not public, by the text below                                     | `script-files:each-step-is-recorded`              |
| `command/left-behind`     | error   | a command runs through `setsid`, so its step can end before it does                                                                                                                                                                       | `script-files:failed-command-stops-the-script`    |
| `input/outside-library`   | error   | a Python script reads input of the user without the library, such as with `input`, `getpass`, `sys.stdin`, or `/dev/tty`. In both forms, a command other than `echo` and `printf` has the argument `/dev/tty`                             | `script-files:queue-refuses-a-failed-check`       |
| `dynamic/code`            | error   | a Python script runs code from a text, such as with `eval`, `exec`, or `compile`, or imports a module that is not the Python standard library, `agents_army`, or a package of its header, also with `importlib`, `__import__`, or `runpy` | `script-files:queue-refuses-a-failed-check`       |
| `check/failed`            | error   | a check cannot run or fails itself, and the finding names it and the cause. Its line is 0                                                                                                                                                 | `script-files:queue-refuses-a-failed-check`       |
| `secret/literal`          | error   | the text holds a token, a key, or a password                                                                                                                                                                                              | `script-files:secret-checks-stay-on`              |
| `secret/leak`             | error   | a secret goes to an argument, an environment variable, or a print, or a Python script uses an attribute of a `Secret`, or gives one to a name of the library that is not public                                                           | `script-files:secret-checks-stay-on`              |
| `error/hidden`            | error   | a Python script catches an error and does nothing with it                                                                                                                                                                                 | `script-files:failed-command-stops-the-script`    |
| `outcome/ignored`         | error   | a script ignores the outcome of `try_run`                                                                                                                                                                                                 | `script-files:expected-failure-has-an-outcome`    |
| `lint/ruff`               | error   | ruff has a finding                                                                                                                                                                                                                        | `script-files:environment-comes-from-the-program` |
| `types/mypy`              | error   | mypy has a finding in its strict mode                                                                                                                                                                                                     | `script-files:environment-comes-from-the-program` |
| `test/failed`             | error   | a test beside the script fails                                                                                                                                                                                                            | `script-files:tests-run-with-the-check`           |
| `package/not-exact`       | error   | a package has no exact version                                                                                                                                                                                                            | `script-files:lock-file-is-enforced`              |
| `package/not-built`       | error   | a package has no wheel for this host and the Python version of the script environment                                                                                                                                                     | `script-files:packages-come-ready-built`          |
| `package/other-source`    | error   | a package comes from another source than the index of the user                                                                                                                                                                            | `script-files:packages-come-from-one-index`       |
| `package/tool-table`      | error   | the header holds a table `tool`. The finding names it, and `scripts/pyproject.toml` as the place of the settings                                                                                                                          | `script-files:environment-comes-from-the-program` |
| `lock/outdated`           | error   | the lock file is missing or does not match                                                                                                                                                                                                | `script-files:lock-file-is-enforced`              |
| `safety/no-verify`        | error   | a command has the argument `--no-verify`, except `echo` and `printf`, or a git command skips the hooks in another way, such as `git commit -n`                                                                                            | `script-files:one-finding-can-be-accepted`        |
| `safety/force-push`       | error   | a push replaces the remote branch without a lease                                                                                                                                                                                         | `script-files:one-finding-can-be-accepted`        |
| `safety/download-runs`    | error   | a Python script gives the output of `curl`, `wget`, `fetch`, or `aria2c` directly to a program that runs code, such as `python`, `perl`, `ruby`, `node`, or `php`, as its input or in an argument                                         | `script-files:one-finding-can-be-accepted`        |
| `scope/user-only`         | warning | no command and no prompt of the list below needs the user, so the session can run it                                                                                                                                                      | `script-files:queue-refuses-a-failed-check`       |
| `scope/needs-check`       | warning | a `git push` in a script whose reason names no check of the list below                                                                                                                                                                    | `script-files:queue-refuses-a-failed-check`       |
| `allow/reason`            | error   | a comment accepts a finding and gives no reason                                                                                                                                                                                           | `script-files:one-finding-can-be-accepted`        |
| `allow/rule`              | error   | a comment names an unknown finding, or one that no comment accepts                                                                                                                                                                        | `script-files:one-finding-can-be-accepted`        |
| `integrity/changed`       | error   | a queued script changed after its check                                                                                                                                                                                                   | `script-files:secret-checks-stay-on`              |
| `integrity/folder`        | error   | the folder of a queued script is a link or not its own                                                                                                                                                                                    | `script-files:secret-checks-stay-on`              |

A program counts by the last part of its path, so `/usr/bin/git` is `git`. The check reads a command through each program that starts another one:

- The wrappers are `command`, `sudo`, `doas`, `run0`, `env`, `nice`, `ionice`, `chrt`, `taskset`, `stdbuf`, `nohup`, `timeout`, `setsid`, `time`, `flock`, `chroot`, `nsenter`, `unshare`, and `xargs`. Every finding counts for the command behind a wrapper too. The same holds for each command that `find` runs with `-exec`, `-execdir`, `-ok`, or `-okdir`.
- The check also finds a shell behind `ssh`, `systemd-run`, `nix`, and `direnv`.
- A text that runs as a command gives `shell/started`: `su -c`, `script -c`, `flock -c`, `env -S`, `sudo -s`, `sudo -i`, `run0 -i`, and `run0 --via-shell`, each also with its long option, `su --session-command`, the words after `--` of `su` and `script`, and each use of `watch`.
- An option of a wrapper, of `su`, or of `script` that the check does not know gives `shell/started` too, because the check then cannot tell which command runs.
- `command/not-fixed` also counts for a saved or computed value before the command of a wrapper, and in the arguments of `su` and `script`. Such a value is allowed as the value of a known option that names no program and no variable, such as `sudo -u`, and as the value of a variable with a fixed name, such as `env "MODE={x}"`.
- For `env` and `sudo`, each word with `=` after the options and before the command is a variable, whatever its name.

A Python script uses only the names of `agents_army` that this contract and the one of the prompts give. Each other name gives `command/outside-library`, and no comment accepts it there. `read`, `run`, and `try_run` stand only as the function of a direct call, also under the name of an `import ... as`. Each other use gives `command/not-fixed`.

`variable/protected` counts for `CDPATH`, `CHILD_MAX`, `COMP_CWORD`, `COMP_KEY`, `COMP_LINE`, `COMP_POINT`, `COMP_TYPE`, `COMP_WORDBREAKS`, `COMP_WORDS`, `COMPREPLY`, `COPROC`, `DIRSTACK`, `EMACS`, `ENV`, `EPOCHREALTIME`, `EPOCHSECONDS`, `EUID`, `EXECIGNORE`, `FCEDIT`, `FIGNORE`, `FUNCNAME`, `FUNCNEST`, `GLOBIGNORE`, `GLOBSORT`, `GROUPS`, `HISTCMD`, `HISTCONTROL`, `HISTFILE`, `HISTFILESIZE`, `HISTIGNORE`, `HISTSIZE`, `HISTTIMEFORMAT`, `HOSTFILE`, `HOSTNAME`, `HOSTTYPE`, `IGNOREEOF`, `INPUTRC`, `INSIDE_EMACS`, `LINENO`, `MACHTYPE`, `MAIL`, `MAILCHECK`, `MAILPATH`, `MAPFILE`, `OLDPWD`, `OPTARG`, `OPTERR`, `OPTIND`, `OSTYPE`, `PATH`, `PIPESTATUS`, `POSIXLY_CORRECT`, `PPID`, `PROMPT_COMMAND`, `PROMPT_DIRTRIM`, `PS0`, `PS1`, `PS2`, `PS3`, `PS4`, `PWD`, `RANDOM`, `READLINE_ARGUMENT`, `READLINE_LINE`, `READLINE_MARK`, `READLINE_POINT`, `REPLY`, `SECONDS`, `SHELL`, `SHELLOPTS`, `SHLVL`, `SRANDOM`, `TIMEFORMAT`, `TMOUT`, `UID`, `auto_resume`, `histchars`, and each name that starts with `BASH`. It does not count for `LANG`, `TZ`, `TMPDIR`, `HOME`, `COLUMNS`, `LINES`, `TERM`, `IFS`, and each name that starts with `LC_`. A command sets one with `env`, with `sudo`, or with `run0 --setenv`, also with no value. A Python script sets or removes one with `os.environ`, `os.putenv`, or `os.unsetenv`, and there a name that is no fixed text gives the finding too. The same holds for a protected name in the argument `env` of a call, also beside `**os.environ`.

`safety/download-runs` counts only where the call of the download stands inside the call of the other program. The check does not follow a value through a variable or a function.

`scope/user-only` counts these as work that needs the user:

- each `sudo`, `doas`, `run0`, `pkexec`, `gh`, `glab`, `ssh`, `scp`, `aws`, `osc`, `nixos-rebuild`, `home-manager`, and `darwin-rebuild`
- `git push`, `direnv allow`, `cargo publish`, `npm publish`, `rk release`, and `rk integrate`
- `just` with `deploy` or `release` in an argument
- a `secret` prompt

For `scope/needs-check`, the reason names a check when it holds one of these texts, in small or capital letters: `prek`, `just check`, `just test`, `pre-push`, `pre-commit`, `cargo test`, `cargo clippy`, `pytest`, `npm test`, `sdd verify`, `nix flake check`, `the checks`, or `the hooks`.

## Files

| Path                                                    | Holds                                                                                                                | Rule                                         |
| ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| `$XDG_DATA_HOME/agents-army/python/envs/<id>/`          | one package environment                                                                                              | `script-files:unused-environment-is-deleted` |
| `$XDG_DATA_HOME/agents-army/python/envs/<id>/last-used` | nothing. Its modification time is the last use of that package environment. Only a check of this rule needs the file | `script-files:unused-environment-is-deleted` |
