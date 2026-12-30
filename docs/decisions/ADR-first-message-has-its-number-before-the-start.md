# The first message has its number before the agent starts

## Context and Problem Statement

The first message of a session starts with a line that holds its number. The command of the agent holds this message or a notice of it, so the number must exist before the command. The record of the message comes later, together with the record of the session.

## Considered Options

- read the next number, and make the record with no wait between the two — chosen.
- write the record of the message first — rejected: an opening that fails then leaves a message to nobody.
- leave the number out of the first message — rejected: the session cannot name the message for `agents-army message show`.

## Decision Outcome

Chosen option: read the next number, and make the record with no wait between the two — the service makes one change at a time, so no other message can take the number.

Enforced by `messages:sender-is-shown`.

## Consequences

- Good: a failed opening uses no number.
- Bad: a wait between the two steps in later code breaks this. A test compares the number in the message with the one in the list.

## Status

Accepted
