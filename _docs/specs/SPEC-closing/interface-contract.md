# Closing interface contract

The public interface of `SPEC-closing.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                         | Flag or argument | Value                     | Default                            | Rule                                      |
| --------------------------------------------------------------- | ---------------- | ------------------------- | ---------------------------------- | ----------------------------------------- |
| `agents-army retire <session>`                                  | `--now`          | none                      | off                                | `closing:retirement-waits-for-the-report` |
| `agents-army retire <session>`                                  | `--order`        | an id of an authorization | required for a session of the user | `closing:go-before-a-close`               |
| `agents-army retire <session>`, `agents-army restart <session>` | `--wait`         | a duration                | `10m`                              | `closing:close-waits-for-the-turn`        |
| `agents-army restart <session>`                                 | `--order`        | an id of an authorization | required for a session of the user | `closing:go-before-a-close`               |
| `agents-army list`                                              | `--closed`       | none                      | off                                | `closing:each-close-is-recorded`          |

## Error codes

Each code is on stderr, with the exit code 1.

| Code                     | Condition                                                                                            | Rule                                      |
| ------------------------ | ---------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `closing/open-work`      | the session holds open work                                                                          | `closing:open-work-stops-a-retirement`    |
| `closing/needs-the-user` | the call names no fitting authorization                                                              | `closing:go-before-a-close`               |
| `closing/unsent-text`    | the input line holds text that nobody sent, or the user did not agree where the agent cannot show it | `closing:unsent-text-stops-a-close`       |
| `closing/still-working`  | the turn did not end in the time of `--wait`                                                         | `closing:close-waits-for-the-turn`        |
| `closing/no-report`      | the session sent no report in the time of `--wait`                                                   | `closing:retirement-waits-for-the-report` |
