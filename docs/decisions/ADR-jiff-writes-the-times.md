# The crate jiff writes the times

## Context and Problem Statement

The log of the service needs the time of each line in UTC. The durations and the times of the machine output need the same forms.

## Considered Options

- the crate `jiff` — chosen.
- the crate `chrono` — rejected: its types let a program mix a local time and a time in UTC more easily.
- the crate `time` — rejected: its lookup of the local time zone fails in a program with several threads.

## Decision Outcome

Chosen option: the crate `jiff` — it reads and writes the standard form of a time, and it knows the time zone of the host for a text that a person reads.

Enforced by `program:machine-output-is-clean`.

## Consequences

- Good: one crate serves the log, the machine output, and the dashboard.
- Bad: it is a younger crate than the other two.

## Status

Accepted
