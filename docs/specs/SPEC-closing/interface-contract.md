# Closing interface contract

The public interface of `SPEC-closing.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                              | Flag or argument | Value                                               | Default                            | Rule                                      |
| ------------------------------------ | ---------------- | --------------------------------------------------- | ---------------------------------- | ----------------------------------------- |
| `agents-army retire <session>`       | `--now`          | none                                                | off                                | `closing:retirement-waits-for-the-report` |
| `agents-army retire <session>`       | `--order`        | an id of an authorization                           | required for a session of the user | `closing:go-before-a-close`               |
| `agents-army retire <session>`       | `--wait`         | a duration                                          | `10m`                              | `closing:close-waits-for-the-turn`        |
| `agents-army retire <session>`       | `--window`       | none, for the user only                             | off                                | `closing:empty-window-is-kept`            |
| `agents-army restart <session>`      | `--wait`         | a duration                                          | `2m`                               | `closing:close-waits-for-the-turn`        |
| `agents-army window close <session>` | none             | a session whose window it closes, for the user only | none                               | `closing:empty-window-is-kept`            |
| `agents-army restart <session>`      | `--order`        | an id of an authorization                           | required for a session of the user | `closing:go-before-a-close`               |
| `agents-army list`                   | `--closed`       | none                                                | off                                | `closing:each-close-is-recorded`          |

A restart of a session that ended is refused with 1, and the error names `agents-army resume`. When an accepted refresh of that session waits, the restart starts the next generation instead.

`agents-army window close` ends with 1 when the window stays or when the session has no window any more, and the error says which. `agents-army retire --window` ends with 0 when the session retired and only the window stays.

## The final report

- Encoding and syntax: UTF-8 Markdown after the first line, which starts with `done:`
- Rule: `closing:report-carries-the-work`

| Heading          | Holds                                                                    |
| ---------------- | ------------------------------------------------------------------------ |
| `## Result`      | what the session reached, against its order                              |
| `## Open points` | what is not done, and what the superior must watch or decide             |
| `## Findings`    | what the superior or a later session needs to know, with each failed way |
| `## Where it is` | the branches, commits, pull requests, and files that hold the result     |

The program writes `## Worktrees` below these parts, with no mark in front, so no session can write this part itself. The report stays readable with `agents-army message show`, also after the session retired.

## Error codes

Each code is on stderr, with the exit code 1.

| Code                     | Condition                                                                                            | Rule                                      |
| ------------------------ | ---------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `closing/open-work`      | the session holds open work                                                                          | `closing:open-work-stops-a-retirement`    |
| `closing/needs-the-user` | the call names no fitting authorization                                                              | `closing:go-before-a-close`               |
| `closing/unsent-text`    | the input line holds text that nobody sent, or the user did not agree where the agent cannot show it | `closing:unsent-text-stops-a-close`       |
| `closing/still-working`  | the turn did not end in the time of `--wait`                                                         | `closing:close-waits-for-the-turn`        |
| `closing/no-report`      | the session sent no report in the time of `--wait`                                                   | `closing:retirement-waits-for-the-report` |
| `closing/no-terminal`    | the program cannot reach the terminal of the session, after its report or with `--now`               | `closing:retirement-waits-for-the-report` |
