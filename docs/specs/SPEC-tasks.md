# Tasks Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`tasks:one-owner-per-file` — A task file has one owner](#tasksone-owner-per-file--a-task-file-has-one-owner)
  - [`tasks:readiness-is-computed` — Ready and blocked are computed](#tasksreadiness-is-computed--ready-and-blocked-are-computed)
  - [`tasks:track-is-optional` — A track is offered and never required](#taskstrack-is-optional--a-track-is-offered-and-never-required)
  - [`tasks:domain-says-what-belongs` — A domain says which work belongs to it](#tasksdomain-says-what-belongs--a-domain-says-which-work-belongs-to-it)
  - [`tasks:worker-stays-in-its-track` — A worker keeps its track by default](#tasksworker-stays-in-its-track--a-worker-keeps-its-track-by-default)
  - [`tasks:ready-tasks-by-track` — The ready tasks show by track](#tasksready-tasks-by-track--the-ready-tasks-show-by-track)
  - [`tasks:list-shows-by-status` — The list shows the tasks by status](#taskslist-shows-by-status--the-list-shows-the-tasks-by-status)
  - [`tasks:start-is-atomic` — A start takes one task once](#tasksstart-is-atomic--a-start-takes-one-task-once)
  - [`tasks:start-refuses-an-overlap` — Two running tasks never change one file in one worktree](#tasksstart-refuses-an-overlap--two-running-tasks-never-change-one-file-in-one-worktree)
  - [`tasks:report-moves-to-review` — A report of the worker sets the review](#tasksreport-moves-to-review--a-report-of-the-worker-sets-the-review)
  - [`tasks:only-the-owner-closes` — Only the owner closes a task](#tasksonly-the-owner-closes--only-the-owner-closes-a-task)
  - [`tasks:status-changes-follow-the-table` — A status changes only along the table](#tasksstatus-changes-follow-the-table--a-status-changes-only-along-the-table)
  - [`tasks:reshaped-names-its-successor` — A reshaped task names its successor](#tasksreshaped-names-its-successor--a-reshaped-task-names-its-successor)
  - [`tasks:writes-are-checked-first` — A change is checked before it is written](#taskswrites-are-checked-first--a-change-is-checked-before-it-is-written)
  - [`tasks:validate-names-each-problem` — The validation names each problem with its line](#tasksvalidate-names-each-problem--the-validation-names-each-problem-with-its-line)
  - [`tasks:history-keeps-each-change` — Each status change is recorded](#taskshistory-keeps-each-change--each-status-change-is-recorded)
  - [`tasks:views-show-the-order` — The graph and the tree show the order](#tasksviews-show-the-order--the-graph-and-the-tree-show-the-order)

<!--TOC-->

## Purpose

The task file of a coordinator: the tasks of its scope, their order, their status, and the workers that do them. The ranks belong to `SPEC-chain.md`, and the way a soldier opens belongs to `SPEC-soldiers.md`. The commands, the fields, and the machine output are in [the interface contract](./SPEC-tasks/interface-contract.md).

## Requirements

### `tasks:one-owner-per-file` — A task file has one owner

If a soldier other than the owner of a task file asks to change it, then the program MUST refuse and name the owner.

A captain or a lieutenant owns one file for its scope. A worker changes only the task that it works on, through its report and through a question that names the task. The user can change every file, and a superior can read the file of a soldier below it.

#### Scenario: A lieutenant works for a captain

- GIVEN the captain of `shop` has the task `rebuild-checkout`, and a lieutenant works on it with a task file of its own
- WHEN the lieutenant adds a task
- THEN the task is in the file of the lieutenant, and the file of the captain still holds one task for the whole scope

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::one_owner_per_file)'`

### `tasks:readiness-is-computed` — Ready and blocked are computed

The program MUST report a `todo` task as ready only when each task in `depends_on` is closed as `done` and each entry of `waits_for` is settled.

A `todo` task that is not ready is blocked. The file stores neither word.

| Entry           | Is settled when                                  |
| --------------- | ------------------------------------------------ |
| `decision:<id>` | the user answered it, whatever the answer is     |
| `script:<id>`   | the script ended as `ok`                         |
| `reboot`        | the host started again after the entry was added |

An entry that cannot settle without a new step, such as a failed script or the id of no item, shows with its cause. A new version of the script keeps the id, also after the soldier withdrew the earlier one, so the entry settles when that version ends as `ok`. An entry that a command adds is added at that moment. An entry that the list already holds keeps its moment, also when `agents-army task edit` names it again. An entry that a person writes into the file is added when the file last changed before the program first read the entry. `agents-army task validate` does not count as a reading. Each other command that refuses the file for a problem still counts, for each entry that it can assign to one task. It then records only the moment, and the task file stays as it is. So a restart of the host after that change settles `reboot`, also when no command read the file before the restart. A later change of the file does not move the moment of an entry that the program already read.

#### Scenario: A dependency was cut

- GIVEN `add-login` depends on `store-the-tokens`, which is closed as `cut`
- WHEN the owner runs `agents-army task ready`
- THEN `add-login` is not in the list, and the output names `store-the-tokens` and its outcome

#### Scenario: The user writes a restart into the file

- GIVEN the user added `reboot` to `waits_for` of a task in an editor, and no command read the file since then
- WHEN the host starts again and the owner runs `agents-army task ready`
- THEN the task is ready

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::readiness_is_computed)'`

### `tasks:track-is-optional` — A track is offered and never required

The program MUST accept a task with no track, a track with no branch, and two tracks in one worktree.

A track groups the tasks of one unit of work, such as a feature or a plan. The rules and the skills that the program ships advise one worktree, one branch, and one worker for each track. The captain or the lieutenant decides what fits the work.

#### Scenario: A small fix needs no track

- GIVEN a task file with the track `login`
- WHEN the owner adds the task `fix-a-typo` with no track, and starts it with `--dir ~/Projects/shop`
- THEN a worker runs in that folder, and `agents-army task validate` reports no problem

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::track_is_optional)'`

### `tasks:domain-says-what-belongs` — A domain says which work belongs to it

When the user or a soldier lists the tasks of a file, the program MUST print each domain of the file first, with its text and the number of its open tasks.

A domain is a part of the project that can change on its own. Its text says what belongs to it, so that the owner can compare new work with it. A track or a task can name one domain. A task with no domain of its own has the one of its track. A file with no domain is valid, and so is a task with none. A domain that a track or a task names cannot be removed.

#### Scenario: New work for a captain with one domain

- GIVEN a captain whose task file has the domain `checkout` with the text `The cart, the payment, and the order mail.`, and two open tasks in it
- WHEN the general runs `agents-army task list --owner captain-shop`
- THEN the output starts with `checkout`, that text, and the number 2, so the general sees that a search page is a new domain

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::domain_says_what_belongs)'`

### `tasks:worker-stays-in-its-track` — A worker keeps its track by default

When the owner starts the next task of a track whose worker runs and has no task in `doing`, the program MUST give the task to that worker.

With `--new-worker`, another worker takes the task. Of several such workers, the one that got a task of the track last gets it.

#### Scenario: The second task of a feature

- GIVEN a worker of the track `login`, whose first task is closed
- WHEN the owner starts the second task of `login`
- THEN the same worker gets it as a message, and no new soldier opens

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::worker_stays_in_its_track)'`

### `tasks:ready-tasks-by-track` — The ready tasks show by track

When the owner asks for the ready tasks, the program MUST print them by track, with the worktree and the worker of each track, and then the ready tasks with no track.

Where ready or running tasks of two tracks change the same path, the output adds a warning about the later merge.

#### Scenario: Three features at once

- GIVEN the tracks `login`, `search`, and `docs`, each with a worktree of its own and one ready task, and `login` and `search` both change `src/http/mod.rs`
- WHEN the owner runs `agents-army task ready`
- THEN all three tracks show as ready, and one warning names `login`, `search`, and the path

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::ready_tasks_by_track)'`

### `tasks:list-shows-by-status` — The list shows the tasks by status

When the owner lists the tasks, the program MUST print them by status, with the track, the worker, and what a blocked task waits for.

#### Scenario: What waits for a review

- GIVEN six tasks, two of them in `review`
- WHEN the owner runs `agents-army task list --status review`
- THEN the two show, each with its worker

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::list_shows_by_status)'`

### `tasks:start-is-atomic` — A start takes one task once

When the owner starts a ready task, the program MUST write the brief from the task, open the soldier or tell the worker of the track, set the status to `doing`, and record the soldier as one step.

Below the order and the condition of completion, the brief also holds each reason of a return or a reopening that the history kept since the task was last closed, from the oldest to the newest. For a task that was never closed, these are all of them. A line of the program above each reason names who gave it, when, and for which change, and the reason has the marks of the contract of `SPEC-messages.md`. If the soldier does not open, the program undoes the whole step. A soldier that waits for a report of `soldiers:start-is-confirmed` keeps the task in `doing`, and `agents-army task start` ends with 1. The task is `todo` as before only when the process of that soldier is gone.

#### Scenario: Two starts at the same moment

- GIVEN one ready task
- WHEN two calls of `agents-army task start` for it arrive together
- THEN one worker gets it, and the other call fails and names that worker

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::start_is_atomic)'`

### `tasks:start-refuses-an-overlap` — Two running tasks never change one file in one worktree

If a task in `doing` works in the same worktree and changes a path of the task to start, then the program MUST refuse the start and name that task and the path.

#### Scenario: A second worker joins a track

- GIVEN `limit-search` runs in the track `limits` and changes `src/http/limit.rs`
- WHEN the owner starts `limit-login` of the same track with `--new-worker`, and it changes the same file
- THEN no soldier opens, and the task can start when `limit-search` leaves `doing`

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::start_refuses_an_overlap)'`

### `tasks:report-moves-to-review` — A report of the worker sets the review

When the worker of a task reports its result, the program MUST set the status to `review`, keep the report with the task, and tell the owner once.

#### Scenario: A worker finishes

- GIVEN a worker on `limit-search`
- WHEN it runs `agents-army task report` with its result
- THEN the task is in `review`, and the owner gets one message with the id and the result

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::report_moves_to_review)'`

### `tasks:only-the-owner-closes` — Only the owner closes a task

If a worker asks to close a task, then the program MUST refuse and name `agents-army task report`.

#### Scenario: A worker is sure of its work

- GIVEN a task in `review`
- WHEN its worker runs `agents-army task close` with the outcome `done`
- THEN the task stays in `review` until its owner closes it

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::only_the_owner_closes)'`

### `tasks:status-changes-follow-the-table` — A status changes only along the table

If a command asks for a status change that the table does not hold, then the program MUST refuse, write nothing, and name the current status.

| From     | To       | Command                               | Meaning                                                                                                               |
| -------- | -------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `todo`   | `doing`  | `task start`                          | a worker takes the task                                                                                               |
| `doing`  | `review` | `task report`                         | the worker delivers its result                                                                                        |
| `review` | `doing`  | `task return`                         | the owner sends the work back, with a reason                                                                          |
| `doing`  | `todo`   | `task return`                         | the worker ended, and the task is free again                                                                          |
| `doing`  | `todo`   | `retire --now`, `prune`, `open --new` | the program archives the worker                                                                                       |
| `todo`   | `doing`  | `resume`, `recover`                   | the soldier comes back that had the task before a prune or `retire --now`, by `soldiers:soldier-comes-back-as-it-was` |
| `review` | `closed` | `task close`                          | the owner accepts the result, or ends the task                                                                        |
| `todo`   | `closed` | `task close`                          | the owner cuts or reshapes the task                                                                                   |
| `closed` | `todo`   | `task reopen`                         | the work was not complete                                                                                             |

A return from `review` sends the reason to the worker. The history keeps each reason of a return or a reopening, `agents-army task show` prints it, and the brief of each later start holds it until the task closes, by `tasks:start-is-atomic`. A return from `doing` is refused while the worker runs. `task remove` works only for a task in `todo` that no other task depends on.

#### Scenario: A task closes without a check

- GIVEN a task in `doing`
- WHEN its owner closes it as `done`
- THEN the command fails, because the result was never in `review`

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::status_changes_follow_the_table)'`

### `tasks:reshaped-names-its-successor` — A reshaped task names its successor

When the owner closes a task as `reshaped`, the program MUST require the id of its successor and replace the closed id with it in each `depends_on` list.

#### Scenario: A task turns into another one

- GIVEN `add-login` depends on `store-the-tokens`
- WHEN the owner closes `store-the-tokens` as `reshaped`, with the successor `use-the-keyring`
- THEN `add-login` depends on `use-the-keyring`

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::reshaped_names_its_successor)'`

### `tasks:writes-are-checked-first` — A change is checked before it is written

When a command changes a task file, the program MUST run every check of `agents-army task validate` on the result first, and leave the file unchanged when one fails.

The program reads its own result back, and then replaces the file with it in one step. If the result is wrong, the command stops with an error, and the old file stays. The command changes only what it must change, so each other line stays as a person wrote it, with its comments.

#### Scenario: A new dependency closes a circle

- GIVEN `b` depends on `a`
- WHEN the owner makes `a` depend on `b`
- THEN the file is unchanged, and the error names the circle `a`, `b`, `a`

#### Scenario: A comment of the user

- GIVEN a task file with the comment `# ask Ana first` above the field `order` of `add-login`
- WHEN the owner starts `add-login`
- THEN the status is `doing`, and the comment stands above `order` as before

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::writes_are_checked_first)'`

### `tasks:validate-names-each-problem` — The validation names each problem with its line

When the user or a soldier validates a task file, the program MUST print each problem with the file and the line, and change nothing.

The checks are the size and the shape of the file, an unknown or repeated id, a circle, and a status that the dependencies do not allow. A problem of the size names the file, its size, and the limit, and no line. A problem of the nesting or the aliases names its line where one is known.

- An empty text in a required field, and a `summary` of a task or a track with more than one line, are problems of the shape.
- Only the id of a task, a track, or a domain counts as unknown, because the file itself holds them. An agent, a soldier, a decision, or a script that does not exist is no problem of the file. `agents-army task start` names a missing agent.
- A task in `doing`, in `review`, or closed as `done` is a problem when one of its dependencies is not closed as `done` and never was, by the history of the status changes. A task that was closed as `done` when a command changed it counts too, also when a person wrote that status by hand. So the owner can open a dependency again. The successor of a task that was closed as `done` counts in the same way, and so does a successor of that one.

While a file holds a problem, `agents-army task list`, `task ready`, `task show`, and `task graph` print no task and no domain of it, name each problem on stderr in the same way, and end with 1. Each other place of the program that shows the tasks of this file shows one line instead of them, with the file, the cause, and what to do. No place shows an empty list, as if there were no tasks. When the service itself reads the file and refuses it, `program:failure-without-a-screen-is-seen` applies. The files of the other owners work.

#### Scenario: A hand edit breaks two rules

- GIVEN a task file with a repeated id and a dependency that does not exist
- WHEN `agents-army task validate` runs
- THEN it prints two lines, one for each problem, and exits with 1

#### Scenario: The list of a file with a circle

- GIVEN two tasks in one file that depend on each other after a hand edit
- WHEN the owner runs `agents-army task ready`
- THEN no task shows as ready, the error names the circle with the file and the line, and the exit code is 1

#### Scenario: A mistake in finished work

- GIVEN `add-login` in `doing`, which depends on `store-the-tokens`, closed as `done`
- WHEN the owner opens `store-the-tokens` again
- THEN it is in `todo`, `add-login` stays in `doing`, and `agents-army task validate` reports no problem

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::validate_names_each_problem)'`

### `tasks:history-keeps-each-change` — Each status change is recorded

When a status changes, the program MUST record the time, the caller, the old status, the new one, and the reason of a return or a reopening.

If the history of an owner cannot be read and its task file is right, then only what needs the history stops:

| Command                                       | Result                                                                                                                                                        |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `task list`, `task ready`, `task graph`       | they work and end with 0. Where the history decides whether a status is allowed, the status counts as allowed, and a warning on stderr names the damaged file |
| `task show`                                   | it shows the task, says that its history cannot be read, and ends with 0                                                                                      |
| `task validate`                               | it prints each problem that it finds, names the damaged file, and ends with 1                                                                                 |
| each command of `task` that changes a status  | it is refused with 1, writes nothing, and names the damaged file                                                                                              |
| each other command that changes the task file | it works. Only where the history decides whether the result is allowed, it is refused with 1 and names the damaged file                                       |
| `retire --now`, `prune`, `open --new`         | the soldier closes. Its task stays in `doing`, and the output names the damaged file and `agents-army task return`                                            |

#### Scenario: The user asks how long a task took

- GIVEN the task `limit-search`, which its owner closed, opened again with the reason `The limit fails at 0.`, and started
- WHEN the user runs `agents-army task show limit-search`
- THEN the output lists each status change with its time and its caller, and this reason below its change. The brief of the worker holds the reason too, with the name of the owner

#### Scenario: The history is damaged

- GIVEN an owner with a right task file, one ready task, and a damaged history
- WHEN the owner runs `agents-army task ready`, and then starts that task
- THEN the task shows as ready, the start fails and names the damaged file, and no soldier opens

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::history_keeps_each_change)'`

### `tasks:views-show-the-order` — The graph and the tree show the order

When the owner asks for the graph, the program MUST print each open task with its status, its worker, and the tasks that it depends on.

#### Scenario: A captain comes back from a refresh

- GIVEN six tasks, two of them in `doing`
- WHEN the captain runs `agents-army task graph --tree`
- THEN each task stands under the tasks that it depends on, and the two running tasks show their workers

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::views_show_the_order)'`
