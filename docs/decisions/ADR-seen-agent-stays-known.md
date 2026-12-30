# An agent that the service saw stays known

## Context and Problem Statement

`process` of a profile tells which running program is an agent. A call from no known agent is a call of the user. When the user removes a profile, or a mistake makes it unreadable, its running agents must not become the user. A restart of the service must not change that.

## Considered Options

- keep the process and the profiles of each agent that a look saw, in one file of the state — chosen.
- keep the last programs of each profile in the state — rejected: a program that starts later then counts as an agent of a profile that is gone.
- keep the agents only in memory — rejected: a restart of the service gives a running agent the rights of the user.

## Decision Outcome

Chosen option: keep the process and the profiles of each agent that a look saw, in one file of the state — it names exactly the processes that the rule protects.

The file is `agents.json`. An entry holds the id and the start time of a process, and the file holds the id of the boot, because both numbers start again with the computer. An entry goes at the first look after the end of its process.

A present profile that fits the process counts before the kept ones. A kept profile gives only its name: with no readable file, its agent gets no text at an event, and each text waits.

This replaces the last option of `ADR-broken-profile-still-names-its-programs`, and the choice of `ADR-each-look-searches-the-processes` to keep nothing in the state.

A damaged file stays as it is, and the agents then stay in memory only.

Enforced by `agents:profile-adds-an-agent` and `chain:caller-is-session-or-user`.

## Consequences

- Good: no change of a file gives a running agent the rights of the user.
- Bad: an agent that starts and calls the service after its profile went counts as the user, unless its program is a last or a shipped one.

## Status

Accepted
