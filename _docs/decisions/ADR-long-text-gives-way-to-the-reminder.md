# A long text gives way to the reminder

## Context and Problem Statement

An agent takes only a limited number of characters from the answer to an event. At an input of the user, that answer can hold the waiting messages and the reminder about the waiting items. The program must say what stays out when both do not fit.

## Considered Options

- keep a place for the reminder, except beside one message that fits only alone — chosen.
- put the messages first, and the reminder only where place is left — rejected: a long message then hides the reminder at most inputs of the user.
- always keep a place for the reminder — rejected: a message that the agent can take whole then arrives cut, or waits at each input.

## Decision Outcome

Chosen option: keep a place for the reminder, except beside one message that fits only alone — a second message can wait for the next event, and a cut message only gets a little shorter.

The reminder that stays out comes with the next input of the user. The first line of a cut text keeps its form. The number of the missing characters and the command that prints the whole text stand behind it, in the same line.

Enforced by `agents:profile-adds-an-agent` and `questions:reminder-is-short`.

## Consequences

- Good: a whole message is never cut for the reminder.
- Bad: beside one message that is almost as long as the limit, the reminder waits for the next input.

## Status

Accepted
