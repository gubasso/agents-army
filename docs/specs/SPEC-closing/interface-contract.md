# Closing interface contract

The public interface of `SPEC-closing.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                               | Flag or argument | Value                                                | Default                            | Rule                                      |
| ------------------------------------- | ---------------- | ---------------------------------------------------- | ---------------------------------- | ----------------------------------------- |
| `agents-army retire <soldier>`        | `--now`          | none                                                 | off                                | `closing:retirement-waits-for-the-report` |
| `agents-army retire <soldier>`        | `--order`        | an id of an authorization                            | required for a soldier of the user | `closing:go-before-a-close`               |
| `agents-army retire <soldier>`        | `--wait`         | a duration                                           | `10m`                              | `closing:close-waits-for-the-turn`        |
| `agents-army retire <soldier>`        | `--session`      | none, for the user only                              | off                                | `closing:empty-session-is-kept`           |
| `agents-army restart <soldier>`       | `--wait`         | a duration                                           | `2m`                               | `closing:close-waits-for-the-turn`        |
| `agents-army session close <soldier>` | none             | a soldier whose session it closes, for the user only | none                               | `closing:empty-session-is-kept`           |
| `agents-army restart <soldier>`       | `--order`        | an id of an authorization                            | required for a soldier of the user | `closing:go-before-a-close`               |
| `agents-army list`                    | `--closed`       | none                                                 | off                                | `closing:each-close-is-recorded`          |

A restart of a soldier that ended is refused with 1, and the error names `agents-army resume`. When an accepted refresh of that soldier waits, the restart starts the next generation instead.

`agents-army session close` ends with 1 when the session stays or when the soldier has no session any more, and the error says which. `agents-army retire --session` ends with 0 when the soldier retired and only the session stays.

The help of `agents-army session close` says: `Closes the session where this soldier stands or stood, when nothing runs there. It ends no soldier. To end a soldier, use agents-army retire. Only the user can use this command.` The help of `agents-army retire --session` says: `Retires the soldier, and then closes its session when nothing else runs there. Only the user can use this option.`

## The final report

- Encoding and syntax: UTF-8 Markdown after the first line, which starts with `done:`
- Rule: `closing:report-carries-the-work`

| Heading          | Holds                                                                    |
| ---------------- | ------------------------------------------------------------------------ |
| `## Result`      | what the soldier reached, against its order                              |
| `## Open points` | what is not done, and what the superior must watch or decide             |
| `## Findings`    | what the superior or a later soldier needs to know, with each failed way |
| `## Where it is` | the branches, commits, pull requests, and files that hold the result     |

The program writes `## Worktrees` below these parts, with no mark in front, so no soldier can write this part itself. The report stays readable with `agents-army message show`, also after the soldier retired.

## Error codes

Each code is on stderr, with the exit code 1.

| Code                     | Condition                                                                                            | Rule                                      |
| ------------------------ | ---------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `closing/open-work`      | the soldier holds open work                                                                          | `closing:open-work-stops-a-retirement`    |
| `closing/needs-the-user` | the call names no fitting authorization                                                              | `closing:go-before-a-close`               |
| `closing/unsent-text`    | the input line holds text that nobody sent, or the user did not agree where the agent cannot show it | `closing:unsent-text-stops-a-close`       |
| `closing/still-working`  | the turn did not end in the time of `--wait`                                                         | `closing:close-waits-for-the-turn`        |
| `closing/no-report`      | the soldier sent no report in the time of `--wait`                                                   | `closing:retirement-waits-for-the-report` |
| `closing/no-terminal`    | the program cannot reach the terminal of the soldier, after its report or with `--now`               | `closing:retirement-waits-for-the-report` |
