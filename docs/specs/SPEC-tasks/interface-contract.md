# Tasks interface contract

The public interface of `SPEC-tasks.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

Each command works on the task file of the caller. The user names another file with `--owner <session>`, and a superior reads the file of a session below it in the same way.

With no `--owner`, each command except `task report` depends on the caller:

| Caller                                                              | Result                                                                                                                                            |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| a captain or a lieutenant with no file yet                          | the command works on an empty file. A view prints an empty result and ends with 0, `task validate` reports no problem, and `add` creates the file |
| the user, a general, or a colonel                                   | a wrong use with 2. The error names each owner whose file the caller can read, or says that no file exists                                        |
| each other one, such as a worker, an aide, or an agent with no rank | a refusal with 1 that says that this rank owns no task file. `agents-army whoami` shows the order of a worker                                     |

| Command                          | Flag or argument   | Value                                           | Default                                           | Rule                                    |
| -------------------------------- | ------------------ | ----------------------------------------------- | ------------------------------------------------- | --------------------------------------- |
| `agents-army domain add <id>`    | `--summary`        | text that says what belongs to it, not empty    | required                                          | `tasks:domain-says-what-belongs`        |
| `agents-army domain edit <id>`   | `--summary`        | text, not empty                                 | unchanged                                         | `tasks:domain-says-what-belongs`        |
| `agents-army domain remove <id>` | none               | a domain that no track and no task names        | none                                              | `tasks:domain-says-what-belongs`        |
| `agents-army track add <id>`     | `--summary`        | one line                                        | required                                          | `tasks:track-is-optional`               |
| `agents-army track add <id>`     | `--branch`         | a branch name                                   | none                                              | `tasks:track-is-optional`               |
| `agents-army track add <id>`     | `--dir`            | the worktree of the track                       | required                                          | `tasks:track-is-optional`               |
| `agents-army track add <id>`     | `--domain`         | a domain id                                     | none                                              | `tasks:domain-says-what-belongs`        |
| `agents-army track edit <id>`    | the flags of `add` | as for `add`                                    | unchanged                                         | `tasks:track-is-optional`               |
| `agents-army track remove <id>`  | none               | a track with no open task                       | none                                              | `tasks:track-is-optional`               |
| `agents-army task add <id>`      | `--track`          | a track id                                      | none                                              | `tasks:track-is-optional`               |
| `agents-army task add <id>`      | `--domain`         | a domain id                                     | the domain of the track                           | `tasks:domain-says-what-belongs`        |
| `agents-army task add <id>`      | `--summary`        | one line                                        | required                                          | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`      | `--order`          | text, or `-` for stdin                          | required                                          | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`      | `--done-when`      | text, or `-` for stdin                          | required                                          | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`      | `--depends-on`     | a task id, repeatable                           | none                                              | `tasks:readiness-is-computed`           |
| `agents-army task add <id>`      | `--touches`        | a path of the project, repeatable               | none                                              | `tasks:start-refuses-an-overlap`        |
| `agents-army task add <id>`      | `--waits-for`      | an entry of `waits_for`, repeatable             | none                                              | `tasks:readiness-is-computed`           |
| `agents-army task add <id>`      | `--agent`          | the id of an agent in `agents.list`             | the agent of the rank                             | `agents:agents-mix-in-one-chain`        |
| `agents-army task add <id>`      | `--branch`         | a branch name                                   | the branch of the track                           | `tasks:writes-are-checked-first`        |
| `agents-army task add <id>`      | `--note`           | text, or `-` for stdin                          | none                                              | `tasks:writes-are-checked-first`        |
| `agents-army task edit <id>`     | the flags of `add` | as for `add`                                    | unchanged                                         | `tasks:writes-are-checked-first`        |
| `agents-army task remove <id>`   | none               | none                                            | none                                              | `tasks:writes-are-checked-first`        |
| `agents-army task start <id>`    | `--dir`            | a folder                                        | the worktree of the track, else the main checkout | `tasks:track-is-optional`               |
| `agents-army task start <id>`    | `--new-worker`     | none                                            | off                                               | `tasks:worker-stays-in-its-track`       |
| `agents-army task start <id>`    | `--rank`           | `worker`, `lieutenant`                          | `worker`                                          | `tasks:start-is-atomic`                 |
| `agents-army task start <id>`    | `--agent`          | the id of an agent in `agents.list`             | the agent of the task                             | `tasks:start-is-atomic`                 |
| `agents-army task report`        | `--result`         | text, or `-` for stdin                          | required                                          | `tasks:report-moves-to-review`          |
| `agents-army task return <id>`   | `--reason`         | text, or `-` for stdin                          | required                                          | `tasks:status-changes-follow-the-table` |
| `agents-army task close <id>`    | `--outcome`        | `done`, `cut`, `reshaped`                       | `done`                                            | `tasks:only-the-owner-closes`           |
| `agents-army task close <id>`    | `--successor`      | a task id                                       | none                                              | `tasks:reshaped-names-its-successor`    |
| `agents-army task reopen <id>`   | `--reason`         | text, or `-` for stdin                          | required                                          | `tasks:status-changes-follow-the-table` |
| `agents-army task show <id>`     | `--json`           | none                                            | off                                               | `tasks:history-keeps-each-change`       |
| `agents-army task list`          | `--status`         | `todo`, `doing`, `review`, `closed`, repeatable | every status                                      | `tasks:list-shows-by-status`            |
| `agents-army task list`          | `--track`          | a track id                                      | every track                                       | `tasks:list-shows-by-status`            |
| `agents-army task list`          | `--domain`         | a domain id                                     | every domain                                      | `tasks:domain-says-what-belongs`        |
| `agents-army task list`          | `--json`           | none                                            | off                                               | `tasks:list-shows-by-status`            |
| `agents-army task ready`         | `--json`           | none                                            | off                                               | `tasks:ready-tasks-by-track`            |
| `agents-army task graph`         | `--tree`, `--json` | none                                            | off                                               | `tasks:views-show-the-order`            |
| `agents-army task validate`      | `--json`           | none                                            | off                                               | `tasks:validate-names-each-problem`     |

A closed task keeps the name of a track that is removed later, and `task validate` accepts that. When such a task opens again, the program takes the name away and says so on stderr. A new domain stands at the end of the list.

In `task edit` and `track edit`, an empty value takes an optional field away: `--track`, `--domain`, `--branch`, `--agent`, or `--note`. A list that `task edit` names replaces the whole list, and an empty value leaves it empty. An item that is in both lists keeps its place and its comment, and a new item stands at the end. For each other option, and for each option of `task add` and `track add`, an empty value is a wrong use, `--owner` included.

`agents-army task list` prints the domains in the order of the file. The filters `--status`, `--track`, and `--domain` change only the tasks that it prints, and never the domains or their numbers. A `--track` or `--domain` that names no entry of the file is refused.

## File formats

### `tasks.yaml`

- Encoding and syntax: UTF-8 YAML, one mapping with `version: 1`, the lists `tracks` and `tasks`, and the list `domains`, which can be left out
- Place: the state folder of the program, one file for each owner
- Rule: `tasks:writes-are-checked-first`

```yaml
version: 1
domains:
  - id: public-api
    summary: "The public endpoints, their limits, and their tokens."
tracks:
  - id: limits
    domain: public-api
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

Each entry of `domains` and `tracks` has the fields of the example. Only `domain` and `branch` of a track are optional. Their ids have the form of the id of a task. An id is unique in its own list, so a domain, a track, and a task can have the same one. Each entry of `tasks` has these fields:

| Field        | Type            | Required                    | Meaning                                                                                                                 |
| ------------ | --------------- | --------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `id`         | slug            | yes                         | unique among the tasks, lowercase words with dashes                                                                     |
| `track`      | id              | no                          | the track that holds the task                                                                                           |
| `domain`     | id              | no                          | the domain of the task, when its track names none or another one. The program never writes the domain of the track here |
| `branch`     | string          | no                          | the branch of the task, when its track names none                                                                       |
| `agent`      | string          | no                          | the id of the agent of its worker                                                                                       |
| `summary`    | string          | yes                         | what the task is, in one line                                                                                           |
| `order`      | string          | yes                         | what the worker does                                                                                                    |
| `done_when`  | string          | yes                         | the condition that the owner checks                                                                                     |
| `status`     | string          | yes                         | `todo`, `doing`, `review`, or `closed`                                                                                  |
| `depends_on` | list of ids     | yes, can be empty           | the tasks that come first                                                                                               |
| `touches`    | list of paths   | yes, can be empty           | the exact files that the task changes, relative to the project                                                          |
| `waits_for`  | list of strings | no                          | `decision:<id>` or `script:<id>` with the id of the item, such as `script:s7`, or `reboot`                              |
| `session`    | string          | in `doing` and `review`     | the session that works on the task                                                                                      |
| `dir`        | string          | in `doing` and `review`     | the folder where the session works                                                                                      |
| `note`       | string          | no                          | how to handle the task. The brief of the task holds it                                                                  |
| `outcome`    | string          | in `closed`                 | `done`, `cut`, or `reshaped`                                                                                            |
| `closed_at`  | date and time   | in `closed`                 | when the owner closed it                                                                                                |
| `successor`  | id              | with the outcome `reshaped` | the task that replaces it                                                                                               |

The program compares each path of `touches` in its shortest form, so `./src/a.rs`, `src//a.rs`, and `src/x/../a.rs` are the path `src/a.rs`. In `dir` of a track or a task, `~` stands for the home of the user, and two forms of one folder are one worktree. The option `--dir` takes a relative path from the current folder, and the program writes it as an absolute one. The file keeps each path as a person wrote it.

A path of `touches` that starts with `/` or `~/`, or whose shortest form leads out of the project, is a problem of the shape. The message names the task and the path. A `dir` that starts with neither `/` nor `~/` is one too, because the file stands in no folder of the project. The message names the track or the task, and the path.

A person can edit the file by hand and write comments into it. A command that changes the file treats them in this way:

- A comment between the fields of a removed task, track, or domain goes with it. A comment above its first field or below its last field stays, because it can belong to another entry.
- A comment behind a field or a list item goes only when the command removes that field or item.
- The command prints each comment that goes on stderr, with its line.
- A new entry and a new value have the form of the example, so the quotes of a changed text can differ.

A line that starts with `%`, such as `%YAML 1.2`, is no problem of the shape, and the views read such a file. `task validate` names the line in a warning on stderr, and the warning does not change its exit code. A command that changes the file ends with 1, names that line, and leaves the file as it is. The same holds where a YAML anchor, such as `summary: &d Hello` with `summary: *d` in another task, makes a change of one entry alter another one. The error then names the line of the anchor.

The program reads a task file of up to 2 MiB. It looks at the size before it reads the file. A larger file is a problem of the file, and the program changes and cuts nothing in it. Then only an edit of the file by hand helps, and the message says so. A file whose nesting or whose aliases go beyond what the YAML reader of the program accepts is a problem too. `task validate` names the cause, with the line where one is known. A file with the shape of this contract, whose aliases each stand for a single value, is never such a file, while it holds at most 200,000 values, and its text has at most 16 MiB. Each text, number, and empty field is one value, and so is each list and each mapping, the whole file included. The name of a field is no value, and its characters count for the text, as the full name of a tag does. An alias counts as everything that it repeats, each time. The program refuses a file with more than twice one of the two numbers. Between a number and its double, it can accept or refuse the file, and one version of the program always gives the same result for the same file. In a measurement with up to 400,000 values and 16 MiB of text, the largest accepted file took 276 MB of memory, and the largest refused one 552 MB. Nobody measured 400,000 values together with 32 MiB of text. Only a file made for this purpose gets there, because the file itself has at most 2 MiB.

A task that `agents-army task add` adds with the id of a removed one is a new task. No rule counts the history of the earlier one for it, and a session that had the earlier one does not get it back, by `sessions:session-comes-back-as-it-was`.

A command that adds or edits an entry refuses a change that makes the file larger, when the result is above 1 MiB. It then leaves the file as it is. A change that makes the file smaller always works, when the checks of `tasks:writes-are-checked-first` pass. The error names `agents-army task reopen` and then `agents-army task remove`, which take out a closed task that no other task depends on. It also names `agents-army task edit --depends-on`, which first takes a closed dependency out of another task. A change of a status, and a question that names a task, also work above 1 MiB. But the program refuses each change whose result is above 2 MiB, by `tasks:writes-are-checked-first`. The error names the size and the limit, and the same commands as above. For a session that does not own the file, it names the owner instead of the commands.

Where `retire --now`, `prune`, or `open --new` cannot change the file, for a line with `%`, for an anchor, or for a problem that `task validate` names, the session still closes. Its task stays in `doing`, and the output names the line and `agents-army task return`. Where a resume or the recovery cannot change the file for one of these causes, or the history by `tasks:history-keeps-each-change`, the session comes back without its task, and the output names the file.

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

| Field          | Type            | Always present | Meaning                                                                                                                                                                                                             |
| -------------- | --------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tracks`       | list of objects | yes            | each track with a ready task, its worktree, its worker or null, and the ready ids. `worker` is the running session that gets the next task of the track, else the running one that got a task of it last, else null |
| `no_track`     | list of ids     | yes            | the ready tasks with no track                                                                                                                                                                                       |
| `blocked`      | list of objects | yes            | each blocked task, with the tasks and entries that it waits for                                                                                                                                                     |
| `shared_paths` | list of objects | yes            | each path that ready tasks or tasks in `doing` of two or more tracks change                                                                                                                                         |
