# The recorded process tells the session of an agent

## Context and Problem Statement

The list shows each agent that no session started. The program must know which agents belong to a session, and the environment of a process can hold a secret.

## Considered Options

- compare the processes above an agent with the ones in the records — chosen.
- read `AGENTS_ARMY_SOCKET` of the agent and of each process above it — rejected: it opens the environment of processes that have nothing to do with the program, and an agent can lose the variable.

## Decision Outcome

Chosen option: the record of a session names the process that became its agent and the process that sent its last event. An agent belongs to that session when one of the two is the agent itself or stands above it. The id and the start time name a process together. This replaces the first part of the outcome of `ADR-each-look-searches-the-processes`, and the rest of that record holds.

The same comparison finds the tab of a session and the caller of a command. `list --live` shows a session that starts once its first process runs another program than this one.

Enforced by `chain:unknown-session-stands-under-user`.

## Consequences

- Good: no environment is read, and an agent without the variable keeps its session.
- Bad: an agent in the background whose parent ended counts as one of the user, also when a session started it.

## Status

Accepted
