# Refresh interface contract

The public interface of `SPEC-refresh.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                         | Flag or argument | Value                                                  | Default    | Rule                                      |
| ------------------------------- | ---------------- | ------------------------------------------------------ | ---------- | ----------------------------------------- |
| `agents-army refresh`           | `<session>`      | a session name                                         | the caller | `refresh:session-or-user-decides`         |
| `agents-army refresh <session>` | `--next`         | the next scope in one line, only in a call of the user | none       | `refresh:work-is-never-cut`               |
| `agents-army whoami`            | `--words`        | none                                                   | off        | `refresh:compaction-gives-the-story-back` |

## Configuration keys

| Key                 | Type    | Default | Allowed values                         | Rule                            |
| ------------------- | ------- | ------- | -------------------------------------- | ------------------------------- |
| `refresh.notice_at` | integer | 200000  | a number of tokens, or 0 for no notice | `refresh:size-gives-one-notice` |

### `agents-army whoami --words`

- Stream: stdout
- Format: each text of the user to this session, by `handoff:words-of-the-user-are-kept`, since the start of its generation, oldest first, each one below a line with its time
- Rule: `refresh:compaction-gives-the-story-back`
