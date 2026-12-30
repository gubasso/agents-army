# One look comes before each paste

## Context and Problem Statement

The program can type a message into the terminal of an agent. A key that arrives in a menu answers it, and a key in the text of the user changes it. The state can change between the look and the keys.

## Considered Options

- type only while no turn runs, after a look at the input line, and as one paste — chosen.
- type during a turn too — rejected: a prompt can open at each moment of a turn.
- keep the keys of the user back during the paste — rejected: the profile of a terminal has no action for it.

## Decision Outcome

Chosen option: the program reads the screen, and types only if the input line is there and empty. Nothing waits between the result of the look and the start of the action. If an event of the agent arrived during the look, the program looks again. All waiting messages go into one paste with one Enter. After it, the program waits for the event of the new turn, for at most five seconds, before it types again. Each control character except a line end and a tab goes in as its escape, such as `\u001b`, so no text ends the paste or presses a key.

If an unsent text stops a message, the list for the user shows it as an item `draft`. The item goes away with the text or with the message. The state of the session stays, because its agent works.

This stays open: after the look, the action needs some milliseconds. A key of the user in that time can stand before the message. A dialog that the agent opens with no turn, and that comes in that time, gets the paste and the Enter.

Enforced by `messages:message-never-answers-a-prompt`.

## Consequences

- Good: no known prompt gets a key of the program.
- Bad: a message to an agent in a turn waits for the end of that turn.

## Status

Superseded by [The program types no message](ADR-program-types-no-message.md).
