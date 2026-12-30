# A file of its own counts the waits

## Context and Problem Statement

Each item needs an id that no earlier item had. Otherwise a click on an old notification can open a new item.

## Considered Options

- the last number in one file of the state — chosen.
- one more than the highest number of the open waits — rejected: the number of a finished wait comes back.
- a random id — rejected: the user types it, and the list has an order.

## Decision Outcome

Chosen option: the last number in one file of the state — the id stays short, and a restart does not repeat one.

Enforced by `agents:stuck-session-is-noticed`.

## Consequences

- Good: each id names one wait for all time.
- Bad: a damaged file stays as it is, and until the user repairs it, the time in microseconds gives a long number.

## Status

Superseded by [An item of the program leaves its number in the history](ADR-item-of-the-program-leaves-its-number-in-the-history.md).
