# A quiet file alone ends the first turn

## Context and Problem Statement

A soldier whose agent sends no event has only the file of its conversation to tell that the first turn is over. A text that the user types ends no turn, because the agent can still work on both texts. And an agent whose profile names no event of a start had no item before such a text.

## Considered Options

- an entry of the agent, and then 20 seconds with no change of the file — chosen.
- the next text of the user too — rejected: the user can type it in the middle of the turn, and with no such text the end stays unknown.
- an exception for a profile that names neither `started` nor `prompt` — rejected: its user learns nothing about the missing settings.

## Decision Outcome

Chosen option: one rule for each profile. Where the profile has no `conversation.author`, each entry counts as one of the agent. The next text of the user changes only the time of the file, so the 20 seconds start again.

This replaces what `ADR-conversation-shows-that-events-are-missing` says about the next text of the user, and about the agents that report the start of a conversation or of a turn. The rest of that record holds.

Enforced by `agents:missing-events-are-found`.

## Consequences

- Good: the user learns about the missing settings with no second text.
- Bad: a tool that runs for more than 20 seconds can bring the item too early. The item goes away with the first event.

## Status

Accepted
