# Queue interface contract

The public interface of `SPEC-queue.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command           | Flag or argument | Value                                               | Default              | Rule                                       |
| ----------------- | ---------------- | --------------------------------------------------- | -------------------- | ------------------------------------------ |
| `agents-army run` | none             | none                                                | asks once            | `queue:plain-terminal-runs-the-queue`      |
| `agents-army run` | `<slug>`         | a waiting script, or `<soldier>/<slug>`, repeatable | every waiting script | `queue:start-moves-to-the-queue`           |
| `agents-army run` | `--list`         | none                                                | off                  | `scripts:script-is-shown-before-the-start` |
| `agents-army run` | `--yes`          | none                                                | off                  | `queue:yes-holds-the-unclear-scripts`      |

## Configuration keys

| Key        | Type    | Default | Allowed values | Rule                              |
| ---------- | ------- | ------- | -------------- | --------------------------------- |
| `run.jobs` | integer | 4       | 1 or more      | `queue:free-place-takes-the-next` |
