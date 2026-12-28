# Tasks interface contract

The public interface of `SPEC-tasks.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

Each command works on the task file of the caller. The user names another file with `--owner <session>`, and a superior reads the file of a session below it in the same way.

| Command                         | Flag or argument   | Value                                           | Default                                           | Rule                                    |
| ------------------------------- | ------------------ | ----------------------------------------------- | ------------------------------------------------- | --------------------------------------- |
| `agents-army track add <id>`    | `--summary`        | one line                                        | required                                          | `tasks:track-is-optional`               |
| `agents-army track add <id>`    | `--branch`         | a branch name                                   | none                                              | `tasks:track-is-optional`               |
| `agents-army track add <id>`    | `--dir`            | the worktree of the track                       | required                                          | `tasks:track-is-optional`               |
| `agents-army track edit <id>`   | the flags of `add` | as for `add`                                    | unchanged                                         | `tasks:track-is-optional`               |
| `agents-army track remove <id>` | none               | a track with no open task                       | none                                              | `tasks:track-is-optional`               |
| `agents-army task add <id>`     | `--track`          | a track id                                      | none                                              | `tasks:track-is-optional`               |
| `agents-army task add <id>`     | `--summary`        | one line                                        | required                                          | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`     | `--order`          | text, or `-` for stdin                          | required                                          | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`     | `--done-when`      | text                                            | required                                          | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`     | `--depends-on`     | a task id, repeatable                           | none                                              | `tasks:readiness-is-computed`           |
| `agents-army task add <id>`     | `--touches`        | a path of the project, repeatable               | none                                              | `tasks:start-refuses-an-overlap`        |
| `agents-army task add <id>`     | `--waits-for`      | an entry of `waits_for`, repeatable             | none                                              | `tasks:readiness-is-computed`           |
| `agents-army task add <id>`     | `--agent`          | the name of an agent profile                    | the agent of the rank                             | `agents:agents-mix-in-one-chain`        |
| `agents-army task add <id>`     | `--branch`         | a branch name                                   | the branch of the track                           | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`     | `--note`           | text                                            | none                                              | `tasks:writes-are-checked-first`        |
| `agents-army task edit <id>`    | the flags of `add` | as for `add`                                    | unchanged                                         | `tasks:writes-are-checked-first`        |
| `agents-army task remove <id>`  | none               | none                                            | none                                              | `tasks:writes-are-checked-first`        |
| `agents-army task start <id>`   | `--dir`            | a folder                                        | the worktree of the track, else the main checkout | `tasks:track-is-optional`               |
| `agents-army task start <id>`   | `--new-worker`     | none                                            | off                                               | `tasks:worker-stays-in-its-track`       |
| `agents-army task start <id>`   | `--rank`           | `worker`, `lieutenant`                          | `worker`                                          | `tasks:start-is-atomic`                 |
| `agents-army task start <id>`   | `--agent`          | the name of an agent profile                    | the agent of the task                             | `tasks:start-is-atomic`                 |
| `agents-army task report`       | `--result`         | text, or `-` for stdin                          | required                                          | `tasks:report-moves-to-review`          |
| `agents-army task return <id>`  | `--reason`         | text                                            | required                                          | `tasks:status-changes-follow-the-table` |
| `agents-army task close <id>`   | `--outcome`        | `done`, `cut`, `reshaped`                       | `done`                                            | `tasks:only-the-owner-closes`           |
| `agents-army task close <id>`   | `--successor`      | a task id                                       | none                                              | `tasks:reshaped-names-its-successor`    |
| `agents-army task reopen <id>`  | `--reason`         | text                                            | required                                          | `tasks:status-changes-follow-the-table` |
| `agents-army task show <id>`    | `--json`           | none                                            | off                                               | `tasks:history-keeps-each-change`       |
| `agents-army task list`         | `--status`         | `todo`, `doing`, `review`, `closed`, repeatable | every status                                      | `tasks:list-shows-by-status`            |
| `agents-army task list`         | `--track`          | a track id                                      | every track                                       | `tasks:list-shows-by-status`            |
| `agents-army task list`         | `--json`           | none                                            | off                                               | `tasks:list-shows-by-status`            |
| `agents-army task ready`        | `--json`           | none                                            | off                                               | `tasks:ready-tasks-by-track`            |
| `agents-army task graph`        | `--tree`, `--json` | none                                            | off                                               | `tasks:views-show-the-order`            |
| `agents-army task validate`     | `--json`           | none                                            | off                                               | `tasks:validate-names-each-problem`     |

## File formats

### `tasks.yaml`

- Encoding and syntax: UTF-8 YAML, one mapping with `version: 1` and the lists `tracks` and `tasks`
- Place: the state folder of the program, one file for each owner
- Rule: `tasks:writes-are-checked-first`

```yaml
version: 1
tracks:
  - id: limits
    summary: "Limit the calls to every public endpoint."
    branch: limits
    dir: ~/Projects/shop@limits
tasks:
  - id: limit-the-search-endpoint
    track: limits
    summary: "Limit the calls to the search endpoint for each token."
    order: "Add the limit, and announce it in the response headers."
    done_when: "The new tests and the checks of the project pass."
    status: todo
    depends_on: [store-the-tokens]
    touches: [src/http/limit.rs]
    waits_for: ["decision:d12"]
```

Each entry of `tracks` has the fields of the example. Only `branch` is optional. Each entry of `tasks` has these fields:

| Field        | Type            | Required                    | Meaning                                                                                    |
| ------------ | --------------- | --------------------------- | ------------------------------------------------------------------------------------------ |
| `id`         | slug            | yes                         | unique in the file, lowercase words with dashes                                            |
| `track`      | id              | no                          | the track that holds the task                                                              |
| `branch`     | string          | no                          | the branch of the task, when its track names none                                          |
| `agent`      | string          | no                          | the agent profile of its worker                                                            |
| `summary`    | string          | yes                         | what the task is, in one line                                                              |
| `order`      | string          | yes                         | what the worker does                                                                       |
| `done_when`  | string          | yes                         | the condition that the owner checks                                                        |
| `status`     | string          | yes                         | `todo`, `doing`, `review`, or `closed`                                                     |
| `depends_on` | list of ids     | yes, can be empty           | the tasks that come first                                                                  |
| `touches`    | list of paths   | yes, can be empty           | the exact files that the task changes, relative to the project                             |
| `waits_for`  | list of strings | no                          | `decision:<id>` or `script:<id>` with the id of the item, such as `script:s7`, or `reboot` |
| `session`    | string          | in `doing` and `review`     | the session that works on the task                                                         |
| `dir`        | string          | in `doing` and `review`     | the folder where the session works                                                         |
| `note`       | string          | no                          | how to handle the task                                                                     |
| `outcome`    | string          | in `closed`                 | `done`, `cut`, or `reshaped`                                                               |
| `closed_at`  | date and time   | in `closed`                 | when the owner closed it                                                                   |
| `successor`  | id              | with the outcome `reshaped` | the task that replaces it                                                                  |

## Machine output

### `agents-army task ready --json`

- Stream: stdout
- Format: one JSON object
- Rule: `tasks:ready-tasks-by-track`

```json
{
  "schema_version": 1,
  "tracks": [
    { "id": "limits", "dir": "/home/me/Projects/shop@limits", "worker": "worker-limit-login", "ready": ["limit-search"] }
  ],
  "no_track": ["fix-a-typo"],
  "blocked": [{ "id": "add-login", "by": ["store-the-tokens", "decision:d12"] }],
  "shared_paths": [{ "path": "src/http/mod.rs", "tracks": ["limits", "login"] }]
}
```

| Field          | Type            | Always present | Meaning                                                                           |
| -------------- | --------------- | -------------- | --------------------------------------------------------------------------------- |
| `tracks`       | list of objects | yes            | each track with a ready task, its worktree, its worker or null, and the ready ids |
| `no_track`     | list of ids     | yes            | the ready tasks with no track                                                     |
| `blocked`      | list of objects | yes            | each blocked task, with the tasks and entries that it waits for                   |
| `shared_paths` | list of objects | yes            | each path that open tasks of two or more tracks change                            |
