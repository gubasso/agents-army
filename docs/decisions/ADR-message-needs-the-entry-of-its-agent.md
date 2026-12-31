# A message needs the entry of its agent

## Context and Problem Statement

A profile holds only the arguments that give a message to a running agent. The command in front of them comes from `agents.list`. The user can change or remove an entry while its agent runs, and an agent that the user started by hand has no folders of a soldier.

## Considered Options

- take the present entry, and only while it has the profile of the running agent — chosen.
- keep the command of the start in the record of the soldier — rejected: a command that the user removed then still starts.
- take the first word of the running process — rejected: a soldier can change what that word is.

## Decision Outcome

Chosen option: the program puts the present command of the entry in front of `message.args`. The command gets the folders of the soldier in its words and in its variables, as the start of the soldier did.

In these cases no command starts, and the message waits for the next event that can carry it, or until the soldier runs `agents-army message list`:

- `agents.list` holds no entry with the id of the agent.
- The entry has another profile now, so its command can start another agent.
- The user started the agent by hand, and the command names a folder of a soldier.

The sender learns that the message waits. This adds the origin of the command to `ADR-command-of-a-message-works-in-the-state-folder`, and the rest of that record holds.

Enforced by `agents:command-comes-only-from-the-list`.

## Consequences

- Good: a changed sandbox counts for the next message too.
- Bad: a removed entry makes a message slower, although its agent still runs.

## Status

Accepted
