# An event takes the start of a long text

## Context and Problem Statement

An agent waits while it runs `agents-army event`, and it writes its report to stdin. A report can hold a whole file, can stay open, or can be no JSON. None of these can stop the agent.

## Considered Options

- keep the first 16 MiB, read the rest without a use, and wait five seconds for the end — chosen.
- refuse a long text — rejected: the kind of the event is known, and it alone tells the state.
- close stdin after the limit — rejected: an agent that still writes gets a broken pipe, and can stop.

## Decision Outcome

Chosen option: keep the first 16 MiB, and read the rest — the agent can always write its whole text.

Enforced by `agents:event-counts-for-its-own-session`.

## Consequences

- Good: the event counts also where nobody can read its text.
- Bad: the text after the limit is no JSON any more, so such an event has no fields.

## Status

Accepted
