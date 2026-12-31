# Each message and each question has its own file

## Context and Problem Statement

A message and a question have ids with a number, such as `m42` and `d12`. A number must never come back, and one damaged file must stop only itself.

## Considered Options

- one file for each record, and one file with the last number — chosen.
- one file with all records of a kind — rejected: one damaged byte stops all of them, and each change writes them all.
- the highest number of the files alone — rejected: a number comes back after its record goes away.
- a database — rejected: the state is a folder of files, and one journal covers each change of it.

## Decision Outcome

Chosen option: `messages/<number>.json`, `questions/<number>.json`, and `last-number` in each folder. The record and the last number are one change, and only the service writes them. So two callers at the same moment get two numbers. After a start, the last number is the highest one of the file and of the names of the records. A damaged record or counter stays as it is, and the log names it.

A record keeps the sender, the receiver, and the asker by the id of the soldier, and the name of that time beside it. The program shows the present name.

The service keeps all records in memory. No contract gives a time to remove them.

Enforced by `questions:question-carries-its-context`.

## Consequences

- Good: a renamed soldier still gets its messages and its answers.
- Bad: the folder and the memory grow with each message.

## Status

Accepted
