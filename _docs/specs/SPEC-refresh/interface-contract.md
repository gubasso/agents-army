# Refresh interface contract

The public interface of `SPEC-refresh.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command               | Flag or argument | Value          | Default    | Rule                              |
| --------------------- | ---------------- | -------------- | ---------- | --------------------------------- |
| `agents-army refresh` | `<session>`      | a session name | the caller | `refresh:session-or-user-decides` |

## Configuration keys

| Key                 | Type    | Default | Allowed values                         | Rule                            |
| ------------------- | ------- | ------- | -------------------------------------- | ------------------------------- |
| `refresh.notice_at` | integer | 200000  | a number of tokens, or 0 for no notice | `refresh:size-gives-one-notice` |
