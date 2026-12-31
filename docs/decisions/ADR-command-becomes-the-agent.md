# The command becomes the agent in its terminal

## Context and Problem Statement

With `--here`, the soldier runs in the terminal of the user. The service has no terminal, so the command of the user must start the agent.

## Considered Options

- replace the process of the command with the agent — chosen.
- start the agent as a child and wait for it — rejected: the command must then pass on each signal and each change of the terminal.
- let the service open a pseudo-terminal and copy it — rejected: it is a terminal inside a terminal.

## Decision Outcome

Chosen option: replace the process of the command with the agent — the service first makes the record and the socket, and gives the command, the folder, and the environment in its answer. If the program does not start, the process still exists, and it tells the service to forget the soldier.

Enforced by `places:caller-gives-the-place`.

## Consequences

- Good: the agent owns the terminal, and its exit code reaches the shell of the user.
- Bad: a command that ends by force between the two steps leaves a soldier in the list that never ran.

## Status

Accepted
