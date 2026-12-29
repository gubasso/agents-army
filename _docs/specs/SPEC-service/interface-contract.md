# Service interface contract

The public interface of `SPEC-service.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                       | Flag or argument | Value | Default | Rule                                     |
| ----------------------------- | ---------------- | ----- | ------- | ---------------------------------------- |
| `agents-army service run`     | none             | none  | none    | `service:failure-loses-nothing`          |
| `agents-army service restart` | `--now`          | none  | off     | `service:update-waits-for-the-scripts`   |
| `agents-army doctor service`  | `--json`         | none  | off     | `service:damaged-file-stops-only-itself` |

With `--now`, the restart ends the running scripts as `interrupted`.

## Sockets

| Socket                                                 | Who uses it  | Rule                                     |
| ------------------------------------------------------ | ------------ | ---------------------------------------- |
| `$XDG_RUNTIME_DIR/agents-army/user.sock`               | the user     | `service:session-is-known-by-its-socket` |
| `$XDG_RUNTIME_DIR/agents-army/sessions/<session>/sock` | that session | `service:session-is-known-by-its-socket` |

## Commands of a session

A session can use these commands, by `service:session-has-a-fixed-list`. The program refuses each other one, with every option marked for the user.

| Area                   | Commands                                                                                                                                                               |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| the chain              | `list`, `whoami`, `open`, `resume`, `adopt`, `promote`, `move`, `restart`, `retire`, `prune`, `focus`                                                                  |
| the work               | each command of `task`, `track`, and `domain`                                                                                                                          |
| messages and questions | `message`, `ask`, `reply`, `close`, `assign`, `pending`                                                                                                                |
| scripts                | each command of `script`                                                                                                                                               |
| context                | `refresh`, each command of `handoff`, `recover --list`, `event`                                                                                                        |
| information            | `help`, `docs`, `--version`, `completion`, `config`, `doctor`, `rules show`, `agent list`, `agent settings`, `agent test`, `skill list`, `skill show`, `sandbox needs` |

The option `--here`, and `--superior` of `open`, are for the user only. A session uses `--owner` only to read the task file of a session below it.

## Files

| Path                                                         | Holds                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Rule                                       |
| ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `$XDG_STATE_HOME/agents-army/`                               | the state                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | `service:state-is-private`                 |
| `$XDG_STATE_HOME/agents-army/scratch/<session>/`             | the scratch folder of a session                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | `service:state-is-private`                 |
| `$XDG_STATE_HOME/agents-army/log/`                           | the log of the service, and one line for each failure of `program:failure-without-a-screen-is-seen`: the time, the caller, the command, and the last line of its error                                                                                                                                                                                                                                                                                                                                                                                                                    | `service:state-is-private`                 |
| `$XDG_STATE_HOME/agents-army/scratch/<session>/failures.log` | the same lines for a failure of `agents-army event` while no service runs and a sandbox closes the log. The service moves the file out of the scratch folder first, and then reads and deletes it, so a later line goes into a new file. At its start, it first takes the lines of a file that it moved earlier and did not delete. The service reads at most the first 64 KiB of each file. If a file is larger, the service writes that into the log and makes one item, which names the session and says that later failures are missing. A line that the limit cuts counts as missing | `program:failure-without-a-screen-is-seen` |
| `$XDG_STATE_HOME/agents-army/items/`                         | the items, as a git repository with their history                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `inbox:history-is-kept`                    |
