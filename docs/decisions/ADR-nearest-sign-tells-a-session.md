# The nearest sign above a command tells whether a session runs it

## Context and Problem Statement

An action of `agents-army adapter` belongs to the service and to the user, and a session cannot call it. The command asks no service, because the service itself calls it, and because the refusal also holds while no service runs. So the command has to find out alone who calls it.

## Considered Options

- take the nearest process above the command that is the service or an agent, and else the own variable `AGENTS_ARMY_SOCKET` — chosen.
- look only at the own variable — rejected: a service that a session started passes the variable on, and an agent can start a command without it.
- ask the service — rejected: each action of the service would wait for the service, and a stopped one refuses nobody.

## Decision Outcome

Chosen option: take the nearest process above the command that is the service or an agent, and else the own variable `AGENTS_ARMY_SOCKET` — the service keeps its actions, whoever started it, and an agent without the variable stays an agent.

A process is the service when it runs a file with the name of this program and the words `service run`. An update can replace that file while the service runs, so the name counts and not the file. A process is an agent when a profile names its program, or when the list of the agents that the service saw holds it. The command opens no environment of another process. A profile or a list that nobody can read tells nothing, so it refuses nobody.

Enforced by `service:session-has-a-fixed-list`.

## Consequences

- Good: one function answers the question for each command, also with no service.
- Bad: an agent that leaves its line of processes and takes the variable out counts as the user. The rule prevents mistakes there, and no attack.

## Status

Accepted
