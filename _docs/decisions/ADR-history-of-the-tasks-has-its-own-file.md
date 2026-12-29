# The history of the tasks has its own file

## Context and Problem Statement

The program records each change of a status, and the validation needs to know whether a task was closed as `done` before. The contract names no place for the history. A change to `closed` alone does not tell a finished task from a cut one.

## Considered Options

- a file of the program beside `tasks.yaml` of the same owner — chosen.
- a field of each task in `tasks.yaml` — rejected: the contract names each field, and an edit of a person can break the history.
- one file for all owners — rejected: one damaged file stops each owner.

## Decision Outcome

Chosen option: `task-history.json` in the folder of the owner, with one list for each id of a task. An entry has `at`, `by`, `from`, and `to`. It also has the outcome where `to` is `closed`, and the session where `to` is `doing`. No output shows these two. The session is there because a closed task does not name its worker, and a track gives its next task to the worker that got the last one.

Enforced by `tasks:history-keeps-each-change`, `tasks:validate-names-each-problem`, and `tasks:worker-stays-in-its-track`.

## Consequences

- Good: an edit of the task file changes no history, and a damaged history stops only what needs it.
- Bad: a person who gives a task another id leaves its history behind.

## Status

Accepted
