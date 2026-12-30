# The waiting hook has the longest time that Claude Code keeps

## Context and Problem Statement

A hook of the shipped settings waits in the background until a message wakes the agent. Claude Code ends each hook after its `timeout`. A session that is idle for longer then gets no message until its next event.

## Considered Options

- 2,147,483 seconds, the longest time that Claude Code keeps — chosen.
- 2,000,000 seconds — rejected: it ends the wait almost two days earlier, with no gain.
- a larger number — rejected: Claude Code shortens it to the same time and tells the user nothing, so the text of the settings says something wrong.

## Decision Outcome

Chosen option: 2,147,483 seconds, the longest time that Claude Code keeps — it is about 24 days and 20 hours. This replaces only the number in `ADR-end-of-a-command-wakes-the-agent`, and the rest of that record holds.

Enforced by `messages:idle-session-wakes-up`.

## Consequences

- Good: an idle session stays reachable as long as the agent allows.
- Bad: the settings that a user copied earlier keep the shorter time until the user prints them again.

## Status

Accepted
