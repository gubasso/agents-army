# The history keeps a task that a person closed

## Context and Problem Statement

A person can write the status `closed` with the outcome `done` by hand. After a command changed such a task, it counts as done, also when it opens again. The history holds only the changes of a status by a command, and the command changed no status here.

## Considered Options

- a second list in the history, with the ids of these tasks — chosen.
- an entry of a change from `closed` to `closed` — rejected: the program shows the history, and nobody made that change.
- a file of its own — rejected: one more file can be damaged, and the same checks need both.

## Decision Outcome

Chosen option: the list `done_by_hand` beside the changes in `task-history.json`. A command adds the id of each task that it changes, also of one that it does not name. The id goes when a command removes the task or adds a new one with this id. Where nobody can read the history, the command works and adds nothing.

Enforced by `tasks:validate-names-each-problem`.

## Consequences

- Good: the shown history holds only real changes.
- Bad: the program does not know when the person closed the task.

## Status

Accepted
