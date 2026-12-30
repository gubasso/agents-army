# The journal takes a failed change back

## Context and Problem Statement

One request can change several files of the state. A failure or a crash between two of them must leave all of the change or none of it. A command that reports a failure must also change nothing later. The state has no database.

## Considered Options

- a journal of the old files, which puts them back after a failure or a crash — chosen.
- a journal of the new files, which the next start applies again — rejected: a change that failed can land later, on top of a change of another caller.
- one file for the whole state — rejected: each change writes everything, and one damaged file stops everything.

## Decision Outcome

Chosen option: a journal of the old files — a change counts only after its last step, so nothing of a failed change stays. The journal holds a second name of each old file and copies none, because no file of the state changes in place. The disk has the journal before the first step back, and each step back can run twice with the same result. While a step back fails, nobody reads or changes the state. A change of one file needs a journal only for its step back, because a rename replaces the file in one step.

Enforced by `program:refused-command-changes-nothing`, `service:changes-at-one-moment-both-land` and `service:failure-loses-nothing`.

## Consequences

- Good: an obstacle in the way of one change stops no other change and no start.
- Bad: the folder of the state needs a file system with hard links, and a crash in the last moment takes a complete change back.

## Status

Accepted
