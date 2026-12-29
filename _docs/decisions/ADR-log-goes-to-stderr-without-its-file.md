# The log goes to stderr without its file

## Context and Problem Statement

The service writes its log to a file of the state. When nobody can write that file, the service did not start.

## Considered Options

- write the log to stderr — chosen.
- start with no log — rejected: the cause of a later failure is lost.
- stop the start — rejected: one file stops everything.

## Decision Outcome

Chosen option: stderr, which systemd keeps in its journal. `doctor service` names the file.

Enforced by `service:damaged-file-stops-only-itself`.

## Consequences

- Good: the service works, and each line of the log is still somewhere.
- Bad: the user finds the log in two places after such a start.

## Status

Accepted
