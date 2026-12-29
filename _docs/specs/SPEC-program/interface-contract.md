# Program interface contract

The public interface of `SPEC-program.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Exit codes

| Code | Meaning                                                                                                                                                                         | Rule                                   |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| 0    | the command did its work                                                                                                                                                        | `program:exit-code-says-what-happened` |
| 1    | the command refused or failed, such as for an unknown session, an incomplete brief, or a folder that does not fit                                                               | `program:exit-code-says-what-happened` |
| 2    | the command got a wrong use, such as an unknown option, a missing value, or a value that the option never accepts, such as an unknown rank or a name or a slug outside its form | `program:exit-code-says-what-happened` |
| 78   | the configuration holds a mistake                                                                                                                                               | `program:exit-code-says-what-happened` |

The help of a command lists each exit code that the command can give. `agents-army message wait` gives the code of `--exit-code` when it prints a text. `agents-army event` gives only 0. `agents-army run` also gives 0 when it starts nothing, by `queue:plain-terminal-runs-the-queue`. `help`, `docs`, and `completion` give 0 and 2. Without `XDG_RUNTIME_DIR`, and where `AGENTS_ARMY_SOCKET` names no socket, `agents-army event` prints the error on stderr and still ends with 0. In the same case, `agents-army doctor` shows a `failed` check in the category `service`, and runs each check that does not need it. These commands also give 78: `agents-army` alone, `open`, `resume`, `restart`, `adopt`, `promote`, `focus`, `recover`, `task start`, `run`, `agent test`, `config list`, `config get`, `doctor`, `setup`, and, for a script in Python, `script new`, `script check`, `script preview`, and `script lock`.

With a mistake in `config.toml`, the commands of `script` work on. They use the default of each key that nobody can read, and print a warning on stderr that names the file and the key, or the file and the line when the text cannot be read. With a mistake in `config.toml`, `focus` works on in the same way, with the default of each key that nobody can read and the same warning. It ends with 78 only when the profile of its terminal or its desktop holds a mistake, or when a key names such a profile that does not exist. `agents-army` alone shows a general that runs with the same warning, also when a key names a profile that does not exist. It ends with 78 only when a mistake keeps it from showing that general. A mistake in `scripts/pyproject.toml` ends `new`, `check`, `preview`, and `lock` with 78 for a script in Python, and the other commands of `script` work on. A session does not open, with 78, when the profile of its agent, terminal, or desktop holds a mistake. If only the program of a profile is missing, the exit code is 1. `recover` ends with 78 before it starts a session when a mistake in `config.toml` or a rule file stops each opening or each opening in a tab, and with 1 when a mistake in a profile stops one of its sessions, or when `agents.list` no longer holds the agent of one. A key that names an agent for a new session stops no recovery.

At a question of a command, the end of the input is a no.

## Commands and flags

| Command                          | Flag or argument | Value                                                            | Default                  | Rule                             |
| -------------------------------- | ---------------- | ---------------------------------------------------------------- | ------------------------ | -------------------------------- |
| each command                     | `--help`, `-h`   | none                                                             | off                      | `program:help-is-at-every-level` |
| `agents-army`                    | `--version`      | none                                                             | off                      | `program:help-is-at-every-level` |
| `agents-army help`               | `<command>`      | a command                                                        | the list of the commands | `program:help-is-at-every-level` |
| `agents-army docs`               | `<topic>`        | a topic: the name of a domain, such as `refresh`, or `first-day` | the list of the topics   | `program:manual-is-inside`       |
| `agents-army completion <shell>` | none             | `bash`, `zsh`, `fish`                                            | none                     | `program:shell-completes-names`  |

The topics of `docs` are `first-day`, `agents`, `board`, `chain`, `closing`, `config`, `doctor`, `handoff`, `inbox`, `messages`, `places`, `program`, `prompts`, `questions`, `queue`, `recovery`, `refresh`, `rules`, `sandbox`, `script-files`, `scripts`, `service`, `sessions`, `setup`, `skills`, and `tasks`.

## Machine output

### An error with `--json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `error`
- Rule: `program:machine-output-is-clean`

| Field of `error` | Type           | Always present | Meaning                                   |
| ---------------- | -------------- | -------------- | ----------------------------------------- |
| `code`           | string         | yes            | a fixed name, such as `closing/open-work` |
| `what`           | string         | yes            | what the command did not do               |
| `why`            | string         | yes            | the cause                                 |
| `next`           | string or null | yes            | the next step                             |

## Environment variables

| Variable                                             | Read when                                                                                                                                        | Default when unset                                  | Rule                                   |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------- | -------------------------------------- |
| `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `XDG_DATA_HOME` | always                                                                                                                                           | the default of the XDG base directory specification | `program:files-follow-the-xdg-folders` |
| `XDG_RUNTIME_DIR`                                    | each command except `help`, `--help`, `-h`, `--version`, `docs`, `completion`, and `doctor`, and only where `AGENTS_ARMY_SOCKET` names no socket | the program ends with an error that names it        | `program:files-follow-the-xdg-folders` |
| `TERM`                                               | a command prints to a terminal, or the dashboard starts                                                                                          | color is off                                        | `program:output-fits-its-reader`       |
| `LC_ALL`, `LC_CTYPE`, `LANG`                         | a command prints to a terminal, or the dashboard starts                                                                                          | marks in ASCII                                      | `program:output-fits-its-reader`       |
| `NO_COLOR`                                           | a command prints to a terminal                                                                                                                   | color is on                                         | `program:output-fits-its-reader`       |

The program opens the environment of another process only when that process can be the wanted one, by its parents, its command, or its terminal. It never goes through the environments of all processes. It keeps only the variable that a rule names, such as `AGENTS_ARMY_SOCKET` for `messages:unsure-sender-is-named`. Each other value stands in no log, no error, no item, and no other output, because an environment can hold a secret.

### The shape of each other `--json` output

- Stream: stdout
- Format: one JSON object with `schema_version` and the member of the table
- Rule: `program:machine-output-is-clean`

| Command                                          | Member     | Fields of the value, or of each entry of the list                                                                                                                                                                                                                                                                                                                                                     |
| ------------------------------------------------ | ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `agents-army whoami`                             | `session`  | the fields of one entry of `agents-army list --json`                                                                                                                                                                                                                                                                                                                                                  |
| `agents-army whoami`                             | `order`    | a string or null: the text of the last brief that the session got                                                                                                                                                                                                                                                                                                                                     |
| `agents-army whoami --rules`                     | `rules`    | beside the two members above, a list with the fields `name`, `text`, `source`                                                                                                                                                                                                                                                                                                                         |
| `agents-army task list`                          | `tasks`    | the fields of `tasks.yaml`, with `ready` and `blocked_by`. For a task in `doing`, `blocked_by` holds the entries of `waits_for` that are not settled, and `ready` is false. In `review` and `closed`, it is empty. `domain` is the one that counts: the one of the task, else the one of its track, else null. The object also holds `domains`: `id`, `summary`, `open`, the number of its open tasks |
| `agents-army task show`                          | `task`     | the fields of `tasks.yaml`, with `report` and `history`: `at`, `by`, `from`, `to`. `history` is null when it cannot be read. `domain` is the one that counts: the one of the task, else the one of its track, else null                                                                                                                                                                               |
| `agents-army task graph`                         | `tasks`    | `id`, `status`, `session`, `depends_on`                                                                                                                                                                                                                                                                                                                                                               |
| `agents-army task validate`                      | `problems` | `file`, `line`, `text`                                                                                                                                                                                                                                                                                                                                                                                |
| `agents-army message list`                       | `messages` | `id`, `from`, `to`, `at`, `state`, `first_line`, `delivered`                                                                                                                                                                                                                                                                                                                                          |
| `agents-army handoff list`                       | `handoffs` | `id`, `session`, `generation`, `for`, `state`, `at`                                                                                                                                                                                                                                                                                                                                                   |
| `agents-army agent list`                         | `agents`   | `name`, `command`, `profile`, `file`, `in_use`, `cannot`. `name` is the id of an entry, and only entries stand here. The object also holds `profiles`, each profile with no entry: `name`, `file`, `cannot`. No session can use one of them until the user adds an entry. `file` is the file of the user, or null for a shipped profile. `in_use` is true when a live session has this agent          |
| `agents-army rules show`                         | `rules`    | `name`, `text`, `source`                                                                                                                                                                                                                                                                                                                                                                              |
| `agents-army skill list`                         | `skills`   | `name`, `summary`                                                                                                                                                                                                                                                                                                                                                                                     |
| `agents-army doctor <category>`, except `config` | `checks`   | the fields of `agents-army doctor --json`                                                                                                                                                                                                                                                                                                                                                             |

### The lines of a command with no `--json`

- Stream: stdout, when it is no terminal
- Format: one line `key=value` for each key, in the order of the table
- Rule: `program:output-fits-its-reader`

| Command                   | Keys                                                                                                             |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `agents-army open`        | `home`, only when the session works in another folder than the given one. Then `name`, `conversation`, `desktop` |
| `agents-army resume`      | `name`, `conversation`, `desktop`                                                                                |
| `agents-army adopt`       | `name`, `conversation`, `rank`, `superior`                                                                       |
| `agents-army promote`     | `name`, `conversation`, `rank`, `superior`, `promoted_from`, the earlier name                                    |
| `agents-army move`        | `moved`, the name of the session, `from`, the earlier superior, `superior`                                       |
| `agents-army task start`  | `name`, `conversation`, `desktop`, of the worker that got the task                                               |
| `agents-army restart`     | `name`, `conversation`, `desktop`, `events`                                                                      |
| `agents-army refresh`     | `name`, `generation`, the number of the next one, `handoff`, the id of the handoff                               |
| `agents-army handoff new` | `id`                                                                                                             |
| `agents-army ask`         | `id`                                                                                                             |
| `agents-army answer`      | `id`, `question`, `answer`, `answered_at`                                                                        |
| `agents-army script new`  | `id`                                                                                                             |
| `agents-army script done` | `state`, `exit_code`, as in `agents-army script show --json`, also when the script stays                         |

A command prints them after its work, and `open --here` and `resume --here` print them before the agent starts. `open` prints them only when it starts a session. A fact that does not exist or that the agent did not tell yet has an empty value. A line end in a value shows as `\n`, and a time has the form of `--json`. No other line of these commands starts with a word and `=`. In a terminal, `ask`, `handoff new`, and `script new` print the same line, and each other command shows the same facts in its layout.

`events` is `ok` when the event `started` of the new process arrived within 20 seconds, `missing` when it did not, and empty when the profile does not name this event. With `missing`, the session runs on, the error names `agents-army agent settings`, and the command ends with 1.

## Outside programs

| Program                                                             | What needs it                                           | Rule                                  |
| ------------------------------------------------------------------- | ------------------------------------------------------- | ------------------------------------- |
| `git`                                                               | each session of a project, and the history of the items | `program:missing-tool-is-named-first` |
| `systemctl`                                                         | the setup, and a restart of the service                 | `program:missing-tool-is-named-first` |
| `uv`                                                                | each script in Python                                   | `program:missing-tool-is-named-first` |
| the command of an agent, and the program of a terminal or a desktop | each session that uses it                               | `program:missing-tool-is-named-first` |

## Texts and times

- A value that a contract names as text is always text. The program never reads it as the name of a file. Where a contract allows `-`, it reads the text from stdin.
- A `--json` output and a file that the program writes hold a date and time in UTC, in the form `2026-12-28T09:12:00Z`. Each other output shows it in the local time zone, in the form `2026-12-28 09:12`.
