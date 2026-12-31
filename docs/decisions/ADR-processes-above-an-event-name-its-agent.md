# The processes above an event name its agent

## Context and Problem Statement

An agent can start another agent, for example for a small question. The inner one inherits the variables of the soldier, so its events reach the socket of the soldier too. They must change nothing.

## Considered Options

- look for agents in the processes above the caller of the event — chosen.
- compare the id of the conversation in the event with the known one — rejected: the first event has no known id, and an agent can change its conversation.
- remove the variables from the inner agent — rejected: the program does not start it.

## Decision Outcome

Chosen option: look for agents in the processes above the caller of the event — the kernel knows them, whatever the event says.

Some agents start themselves as their own child, for example a script that starts a binary. An agent directly below another one counts as the same agent when their programs differ and one profile names both in `process`. A script of an interpreter and a binary with the same name are two programs, and the script is the outer one. An agent of another kind never counts.

An agent in the background loses its parent, so the outer agent is not above it. While the last known agent of the soldier runs, the event of another agent counts only when that agent is above it. After its end, the next agent takes its place. Before the first event, the oldest agent of the soldier stands for the last known one.

Enforced by `agents:event-counts-for-its-own-soldier`.

## Consequences

- Good: no agent needs a field for this, and an event with no text counts too.
- Bad: the user can stop an agent with Ctrl-Z and start another one in the same terminal. The events of the second one count only after the end of the first one.

## Status

Accepted
