# A question remembers the task that waits for it

## Context and Problem Statement

The owner of a task file hears once that a task is ready after a question. The answer does not always make the task ready. Another question or an open dependency can block it, and an edit of a person can free it later. The service can also end between the answer and the message.

## Considered Options

- the record of the question names the task and says whether the message is owed — chosen.
- one look at the task in the step of the answer — rejected: a task that another entry blocks never gets its message.
- a file for each owner with the owed messages — rejected: one more file can be damaged, and the question has each value already.

## Decision Outcome

Chosen option: the record of the question. The question and its entry in `waits_for` arrive in one change. The program looks at each owed task after an answer, after a change by a command, at a reading of the tasks, and at its start. If the task is ready, the message and the end of the debt are one change. Several questions about one task give one message. A closed or removed task ends the debt with no message.

Enforced by `questions:waiting-task-is-blocked`.

## Consequences

- Good: no crash loses the message, and none repeats it.
- Good: a damaged task file never stops an answer. The message comes after the correction.
- Bad: after an edit in an editor, the message waits for the next look.

## Status

Accepted
