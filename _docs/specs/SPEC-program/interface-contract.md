# Program interface contract

The public interface of `SPEC-program.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Exit codes

| Code | Meaning                                                                                                                                                                       | Rule                                   |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| 0    | the command did its work                                                                                                                                                      | `program:exit-code-says-what-happened` |
| 1    | the command refused or failed, such as for an unknown session, an incomplete brief, or a folder that does not fit                                                             | `program:exit-code-says-what-happened` |
| 2    | the command got a wrong use, such as an unknown option, a missing value, or a value that the option never accepts, such as an unknown rank or a session name outside its form | `program:exit-code-says-what-happened` |
| 78   | the configuration holds a mistake                                                                                                                                             | `program:exit-code-says-what-happened` |

## Commands and flags

| Command                          | Flag or argument | Value                 | Default                  | Rule                             |
| -------------------------------- | ---------------- | --------------------- | ------------------------ | -------------------------------- |
| each command                     | `--help`         | none                  | off                      | `program:help-is-at-every-level` |
| `agents-army`                    | `--version`      | none                  | off                      | `program:help-is-at-every-level` |
| `agents-army help`               | `<command>`      | a command             | the list of the commands | `program:help-is-at-every-level` |
| `agents-army docs`               | `<topic>`        | a topic               | the list of the topics   | `program:manual-is-inside`       |
| `agents-army completion <shell>` | none             | `bash`, `zsh`, `fish` | none                     | `program:shell-completes-names`  |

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

| Variable                                             | Read when                      | Default when unset                                  | Rule                                   |
| ---------------------------------------------------- | ------------------------------ | --------------------------------------------------- | -------------------------------------- |
| `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `XDG_DATA_HOME` | always                         | the default of the XDG base directory specification | `program:files-follow-the-xdg-folders` |
| `XDG_RUNTIME_DIR`                                    | always                         | the program ends with an error that names it        | `program:files-follow-the-xdg-folders` |
| `NO_COLOR`                                           | a command prints to a terminal | color is on                                         | `program:output-fits-its-reader`       |

### The shape of each other `--json` output

- Stream: stdout
- Format: one JSON object with `schema_version` and the member of the table
- Rule: `program:machine-output-is-clean`

| Command                                          | Member     | Fields of the value, or of each entry of the list                                 |
| ------------------------------------------------ | ---------- | --------------------------------------------------------------------------------- |
| `agents-army whoami`                             | `session`  | the fields of one entry of `agents-army list --json`                              |
| `agents-army task list`                          | `tasks`    | the fields of `tasks.yaml`, with `ready` and `blocked_by`                         |
| `agents-army task show`                          | `task`     | the fields of `tasks.yaml`, with `report` and `history`: `at`, `by`, `from`, `to` |
| `agents-army task graph`                         | `tasks`    | `id`, `status`, `session`, `depends_on`                                           |
| `agents-army task validate`                      | `problems` | `file`, `line`, `text`                                                            |
| `agents-army message list`                       | `messages` | `id`, `from`, `to`, `at`, `state`, `first_line`, `delivered`                      |
| `agents-army handoff list`                       | `handoffs` | `id`, `session`, `generation`, `for`, `state`, `at`                               |
| `agents-army agent list`                         | `agents`   | `name`, `file`, `in_use`, `cannot`                                                |
| `agents-army rules show`                         | `rules`    | `name`, `text`, `source`                                                          |
| `agents-army skill list`                         | `skills`   | `name`, `summary`                                                                 |
| `agents-army doctor <category>`, except `config` | `checks`   | the fields of `agents-army doctor --json`                                         |

## Outside programs

| Program                                                      | What needs it                                           | Rule                                  |
| ------------------------------------------------------------ | ------------------------------------------------------- | ------------------------------------- |
| `git`                                                        | each session of a project, and the history of the items | `program:missing-tool-is-named-first` |
| `systemctl`                                                  | the setup, and a restart of the service                 | `program:missing-tool-is-named-first` |
| `uv`                                                         | each script in Python                                   | `program:missing-tool-is-named-first` |
| the program of an agent, a sandbox, a terminal, or a desktop | each session that uses its profile                      | `program:missing-tool-is-named-first` |
