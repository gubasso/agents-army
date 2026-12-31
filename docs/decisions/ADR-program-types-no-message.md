# The program types no message

## Context and Problem Statement

The program could type a message into the terminal of an agent. It looked at the screen first, and then sent one paste. A key of the user or a dialog of the agent could still come between the look and the paste.

## Considered Options

- type no message, and let the profile leave `message.way` out — chosen.
- type after a second look — rejected: the time between a look and the keys stays.
- keep the way for a profile of the user only — rejected: a text of the user is at risk there too.

## Decision Outcome

Chosen option: a message goes only in a way of the agent itself. A profile with no `message.way` is valid. Each message to such a soldier waits until the soldier reads it with `agents-army message show`. The sender learns that, and `doctor agents` names the gap. The answers of the profile then carry only the reminder and the story.

A terminal profile has no action `type` any more. The action `screen` stays, and a message needs no look at it.

Enforced by `messages:message-never-answers-a-prompt`.

## Consequences

- Good: no key of the program can answer a prompt or change a text of the user.
- Bad: an agent with no way of its own gets no message by itself.

## Status

Accepted
