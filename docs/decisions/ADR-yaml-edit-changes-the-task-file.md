# yaml-edit changes only the named parts of a task file

## Context and Problem Statement

A person edits `tasks.yaml` too, and writes comments, an own order of the fields, and an own style of the texts. A command must change only what it names. A new text of the whole file loses the rest.

## Considered Options

- the library `yaml-edit`, which keeps each character of the text and changes single parts — chosen.
- write the whole file from the types of the tasks — rejected: it loses each comment and each style.
- own code that changes the lines — rejected: YAML has many forms of a text and a list, and a person can use each one.

## Decision Outcome

Chosen option: `yaml-edit` at exactly 0.3.6, with no default feature. The library is young, and one person carries it, so a new version enters only after a look at it. The program does not trust its result. It reads the new text with the reader of each task file, compares the values with the wanted ones, and runs each check. Only then it replaces the file in one step.

The library loses two comments that must stay. One stands behind a value in another line than its field, and one between the dash of a removed entry and its first field. So the program first moves the value or the comment.

All calls of the library stand in `write.rs` and `marks.rs` of `src/domain/task/`.

Enforced by `tasks:writes-are-checked-first`.

## Consequences

- Good: comments, the order of the fields, and the style of each other text stay.
- Good: a fault of the library stops a command and damages no file.
- Bad: a comment above a removed task stays, and it then stands above the next task.
- Bad: a text that a command replaces can get another style, such as quotes in place of a block.
- Bad: a file with a line that starts with `%` takes no change from a command, because the library refuses it.

## Status

Accepted
