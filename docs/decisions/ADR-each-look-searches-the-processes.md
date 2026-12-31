# Each look searches the processes for the agents of the user

## Context and Problem Statement

The user can start an agent outside the program. The list must show it as long as it runs, and an event of it can tell its conversation. The program gets no message at its start or at its end.

## Considered Options

- read `/proc` for each list and each opening, and keep only a name and the last events in memory — chosen.
- keep a record of each such agent in the state — rejected: after a crash or a restart of the host, the record names a process that is gone.
- learn of an agent only from its events — rejected: an agent without the settings of its profile sends none.

## Decision Outcome

Chosen option: read `/proc` at each look — the answer is always what runs now. A process belongs to a soldier when its environment holds `AGENTS_ARMY_SOCKET`, or when an agent stands above it. An id of a process can come back, so the id and the start time name one together. An agent gets a name such as `agent-shop`, and keeps it until its process ends or the service restarts.

An event on the socket of the user counts for the agent above the process that sent it. The kernel gives the id of that process with the connection. Each profile reads the conversation with its own field, because the profile of the agent can depend on that conversation.

Enforced by `chain:unknown-soldier-stands-under-user`.

## Consequences

- Good: no file about these agents can be wrong, and nothing has to clean up.
- Bad: after a restart of the service, two agents of one project can change their names, and a state is `unknown` until the next event.

## Status

Accepted
