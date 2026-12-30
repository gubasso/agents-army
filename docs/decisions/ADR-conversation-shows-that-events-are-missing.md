# The conversation shows that events are missing

## Context and Problem Statement

The user forgets to install the settings of an agent. Its session then sends no event at all, and the service must find out that the first turn is over.

## Considered Options

- read the files of the conversation — chosen.
- compare the settings file with the profile — rejected: a file with the right text can still be off, for example when the agent asks the user to trust it.
- count the time since the start — rejected: a long first turn is then an error.

## Decision Outcome

Chosen option: read the files of the conversation — the agent writes them with and without its settings.

The first message names the scratch folder of the session, so the program finds the file without an id. Where the profile tells the author of an entry, the next text of the user ends the turn. Otherwise the turn is over when the agent answered and the file stayed as it is for 20 seconds. This second way counts only for an agent that reports the start of a conversation or of a turn.

Enforced by `agents:missing-events-are-found`.

## Consequences

- Good: the cause does not matter, so each kind of wrong settings is found.
- Bad: an agent whose profile has no `conversation.files` stays unknown, and `agents-army doctor agents` says so.

## Status

Accepted
