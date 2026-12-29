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

## Limits of a request

No caller blocks another caller. No request ends the service or a running script, whatever it holds, except a command whose own rule says so. The service refuses a request of another form. It also holds these limits, by `service:session-has-a-fixed-list`:

| What                                                                    | Limit      | At the limit                                                                                                                                                                                                                 |
| ----------------------------------------------------------------------- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| the size of one request                                                 | 16 MiB     | the request changes nothing. The command names the size and the limit, and ends with 1. For a file of `agents-army handoff add`, it also says to keep the file outside a temporary folder, and to name its path in the story |
| the part of one answer that the service holds at one time               | 1 MiB      | the service reads the next part when the caller took this one. No answer is cut or refused                                                                                                                                   |
| the arguments of one request, with the name of the command              | 256        | the request changes nothing. It is a wrong use, and the command ends with 2                                                                                                                                                  |
| the time until a request arrived whole                                  | 30 seconds | the request changes nothing, and the service closes its connection                                                                                                                                                           |
| the time in which a caller takes nothing of an answer that waits for it | 30 seconds | the service closes the connection. The request still runs to its end, by `service:request-runs-to-its-end`                                                                                                                   |
| the open connections of one session                                     | 32         | only this session gets the error, and its command ends with 1. The commands of each other session and of the user still work                                                                                                 |

A command whose connection the service closed at a limit says so, and ends with 1. If its request arrived whole, it says that the request runs to its end. `agents-army message wait` does not end at a limit of time or of connections. It tries again, as while it cannot reach the service, and a text that it did not take stays waiting. `agents-army event` ends with 0 at each limit, and its error counts by `program:failure-without-a-screen-is-seen`. The time in which the host sleeps counts for no limit.

A command reads its own input to the end before it sends its request, and takes the answer also while its own output waits. So a slow pipe or a stopped terminal reaches no limit. No limit of time ends the wait for an answer that is not there yet, such as in `agents-army message wait`.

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

The test command of `agents:own-sandbox-is-tested` can also ask for its mark. The answer holds only this mark, and the request changes nothing.

The option `--here`, and `--superior` of `open`, are for the user only. A session uses `--owner` only to read the task file of a session below it.

## Files

| Path                                                         | Holds                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Rule                                        |
| ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| `$XDG_STATE_HOME/agents-army/`                               | the state                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | `service:state-is-private`                  |
| `$XDG_STATE_HOME/agents-army/scratch/<session>/`             | the scratch folder of a session                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | `service:state-is-private`                  |
| `$XDG_STATE_HOME/agents-army/log/`                           | the log of the service, and one line for each failure of `program:failure-without-a-screen-is-seen`: the time, the caller, the command, and the last line of its error                                                                                                                                                                                                                                                                                                                                                                                                                    | `service:state-is-private`                  |
| `$XDG_STATE_HOME/agents-army/scratch/<session>/failures.log` | the same lines for a failure of `agents-army event` while no service runs and a sandbox closes the log. The service moves the file out of the scratch folder first, and then reads and deletes it, so a later line goes into a new file. At its start, it first takes the lines of a file that it moved earlier and did not delete. The service reads at most the first 64 KiB of each file. If a file is larger, the service writes that into the log and makes one item, which names the session and says that later failures are missing. A line that the limit cuts counts as missing | `program:failure-without-a-screen-is-seen`  |
| `$XDG_STATE_HOME/agents-army/rules/<session>.md`             | the rules of a session, for an agent that takes them from a file                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | `agents:session-gets-the-rules-of-its-rank` |
| `$XDG_STATE_HOME/agents-army/items/`                         | the items, as a git repository with their history                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `inbox:history-is-kept`                     |
