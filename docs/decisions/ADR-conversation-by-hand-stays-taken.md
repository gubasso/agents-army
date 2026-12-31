# A conversation of an agent by hand stays taken

## Context and Problem Statement

The user can start an agent by hand, and its events tell its conversations. A soldier must not take one of them, because it holds the texts of the user. The file of such a conversation can be newer than the soldier, so its age tells nothing. The agent can end, and the service can start again, before the soldier names it.

## Considered Options

- keep the ids of these agents in one file of the state, with no end — chosen.
- keep them in memory while the agent runs — rejected: after its end, or after a restart of the service, a soldier takes the conversation.
- write the time of each event, so that the last one with a conversation has it — rejected: a soldier then loses a conversation when the user goes on with it by hand in a second terminal.

## Decision Outcome

Chosen option: keep the ids of these agents in one file of the state, with no end — a conversation outlives its agent.

The file is `conversations.json`. An entry holds the id and the start time of a process, the id of the boot, and the ids of the conversations in their order. The last one is the present one, so the program knows whether `agents-army focus` can show it.

A soldier keeps each conversation that it had, whatever the user does by hand.

A damaged file stays as it is, and the ids of before are then not known. One line of the log says it, because a soldier can then take such a conversation.

Enforced by `service:file-is-read-as-the-caller` and `service:failure-loses-nothing`.

## Consequences

- Good: no end and no restart gives a soldier a conversation of the user.
- Bad: the file grows with each conversation of such an agent.
- Bad: an agent that sent no event is not known, and its conversation is not protected.

## Status

Accepted
