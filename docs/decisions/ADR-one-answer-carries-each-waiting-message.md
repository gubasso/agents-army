# One answer carries each waiting message

## Context and Problem Statement

An event of an agent can carry a text back to it. Several messages can wait for the same event, and an agent can limit the size of this text.

## Considered Options

- put each waiting message into one answer, in the order of sending — chosen.
- put one message into each answer — rejected: the last message waits for many turns.
- stop at a size and leave the rest for the next event — rejected: the limit is a fact of one agent, and the profile has no field for it.

## Decision Outcome

Chosen option: one answer with each waiting message. A message above `messages.inline` gives only its first line and its id, so one message stays small. The answer of the user to a question and a question for an aide arrive whole, whatever their size is.

Claude Code keeps an answer above 10,000 characters in a file, and gives the agent the path and the first 2,000 characters. So no text is lost there. The page `code.claude.com/docs/en/hooks.md`, read on 2026-12-28 with version 2.1.358, states it.

The event never waits: a message that a command or the terminal gives at the same moment stays out of the answer. An event that denies a menu carries only the reason, and the messages come with the next one.

Enforced by `messages:message-arrives-once`.

## Consequences

- Good: an agent has each message after one event.
- Bad: an agent with another limit can cut a long answer. `agents-army message list` still shows each message in it.

## Status

Accepted
