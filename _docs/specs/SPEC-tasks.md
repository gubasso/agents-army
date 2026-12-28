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

The task file of a coordinator: the tasks of its scope, their order, their status, and the workers that do them. The ranks belong to `SPEC-chain.md`, and the way a session opens belongs to `SPEC-sessions.md`. The commands, the fields, and the machine output are in [the interface contract](./SPEC-tasks/interface-contract.md).

## Requirements

### `tasks:one-owner-per-file` — A task file has one owner

If a session other than the owner of a task file asks to change it, then the program MUST refuse and name the owner.

A captain or a lieutenant owns one file for its scope. A worker changes only the task that it works on, through its report and through a question that names the task. The user can change every file, and a superior can read the file of a session below it.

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

An entry that cannot settle without a new step, such as a failed script, shows with its cause. A new version of the script keeps the id, so the entry settles when that version ends as `ok`.

#### Scenario: A dependency was cut

- GIVEN `add-login` depends on `store-the-tokens`, which is closed as `cut`
- WHEN the owner runs `agents-army task ready`
- THEN `add-login` is not in the list, and the output names `store-the-tokens` and its outcome

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::readiness_is_computed)'`

### `tasks:track-is-optional` — A track is offered and never required

The program MUST accept a task with no track, a track with no branch, and two tracks in one worktree.

A track groups the tasks of one unit of work, such as a feature or a plan. The rules and the skills that the program ships advise one worktree, one branch, and one worker for each track. The agent decides what fits the work.

#### Scenario: A small fix needs no track

- GIVEN a task file with the track `login`
- WHEN the owner adds the task `fix-a-typo` with no track, and starts it with `--dir ~/Projects/shop`
- THEN a worker runs in that folder, and `agents-army task validate` reports no problem

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::track_is_optional)'`

### `tasks:domain-says-what-belongs` — A domain says which work belongs to it

When the user or a session lists the tasks of a file, the program MUST print each domain of the file first, with its text and the number of its open tasks.

A domain is a part of the project that can change on its own. Its text says what belongs to it, so that the owner can compare new work with it. A track or a task can name one domain. A task with no domain of its own has the one of its track. A file with no domain is valid, and so is a task with none. A domain that a track or a task names cannot be removed.

#### Scenario: New work for a captain with one domain

- GIVEN a captain whose task file has the domain `checkout` with the text `The cart, the payment, and the order mail.`, and two open tasks in it
- WHEN the general runs `agents-army task list --owner captain-shop`
- THEN the output starts with `checkout`, that text, and the number 2, so the general sees that a search page is a new domain

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::domain_says_what_belongs)'`

### `tasks:worker-stays-in-its-track` — A worker keeps its track by default

When the owner starts the next task of a track whose worker runs and has no task in `doing`, the program MUST give the task to that worker.

With `--new-worker`, another worker takes the task.

#### Scenario: The second task of a feature

- GIVEN a worker of the track `login`, whose first task is closed
- WHEN the owner starts the second task of `login`
- THEN the same worker gets it as a message, and no new session opens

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

When the owner starts a ready task, the program MUST write the brief from the task, open the session or tell the worker of the track, set the status to `doing`, and record the session as one step.

If the session does not open, the program undoes the whole step, and the task is `todo` as before.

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
- THEN no session opens, and the task can start when `limit-search` leaves `doing`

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

| From     | To       | Command                 | Meaning                                        |
| -------- | -------- | ----------------------- | ---------------------------------------------- |
| `todo`   | `doing`  | `task start`            | a worker takes the task                        |
| `doing`  | `review` | `task report`           | the worker delivers its result                 |
| `review` | `doing`  | `task return`           | the owner sends the work back, with a reason   |
| `doing`  | `todo`   | `task return`           | the worker ended, and the task is free again   |
| `doing`  | `todo`   | `retire --now`, `prune` | the program archives the worker                |
| `review` | `closed` | `task close`            | the owner accepts the result, or ends the task |
| `todo`   | `closed` | `task close`            | the owner cuts or reshapes the task            |
| `closed` | `todo`   | `task reopen`           | the work was not complete                      |

A return from `review` sends the reason to the worker. A return from `doing` is refused while the worker runs. `task remove` works only for a task in `todo` that no other task depends on.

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

#### Scenario: A new dependency closes a circle

- GIVEN `b` depends on `a`
- WHEN the owner makes `a` depend on `b`
- THEN the file is unchanged, and the error names the circle `a`, `b`, `a`

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::writes_are_checked_first)'`

### `tasks:validate-names-each-problem` — The validation names each problem with its line

When the user or a session validates a task file, the program MUST print each problem with the file and the line, and change nothing.

The checks are the shape of the file, an unknown or repeated id, a circle, and a status that the dependencies do not allow.

#### Scenario: A hand edit breaks two rules

- GIVEN a task file with a repeated id and a dependency that does not exist
- WHEN `agents-army task validate` runs
- THEN it prints two lines, one for each problem, and exits with 1

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::validate_names_each_problem)'`

### `tasks:history-keeps-each-change` — Each status change is recorded

When a status changes, the program MUST record the time, the caller, the old status, and the new one.

#### Scenario: The user asks how long a task took

- GIVEN a closed task
- WHEN the user runs `agents-army task show limit-search`
- THEN the output lists each status change with its time and its caller

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::history_keeps_each_change)'`

### `tasks:views-show-the-order` — The graph and the tree show the order

When the owner asks for the graph, the program MUST print each open task with its status, its worker, and the tasks that it depends on.

#### Scenario: A captain comes back from a refresh

- GIVEN six tasks, two of them in `doing`
- WHEN the captain runs `agents-army task graph --tree`
- THEN each task stands under the tasks that it depends on, and the two running tasks show their workers

Verify: `cargo nextest run --test acceptance -E 'test(=tasks::views_show_the_order)'`
