# A message in doubt comes by its name

## Context and Problem Statement

A message must arrive one time. The program gives it to an agent through a command, the answer to an event, or a terminal, and no agent confirms that it has the text. A crash between the hand-over and the record leaves a message that possibly arrived.

## Considered Options

- write `moves` to the disk before each hand-over, and give only the name of the message where the end is not known — chosen.
- record the message after the hand-over, and give it again after a crash — rejected: the text can arrive two times.
- record the message before the hand-over as delivered — rejected: a crash can lose the text without a word.
- search the conversation of the agent for the text — rejected: not each agent has a file with its conversation.

## Decision Outcome

Chosen option: a message waits, moves, and arrives. Three ends leave it in doubt: a crash of the service, a command that reaches its time limit, and an action of the terminal that fails. Then the receiver gets one line that names the message and `agents-army message show <id>`. A command of an agent that ends with an error did not deliver, so the message waits. The program tries it again after one second, and each pause is longer, up to eight seconds. An event can carry it before that.

`agents-army message list` and `agents-army message show` count as the delivery of a message to the session that calls. The answer to an event counts once the command `agents-army event` has the whole answer.

Enforced by `messages:message-arrives-once`.

## Consequences

- Good: no text arrives two times, and no message goes away without a word.
- Bad: after a crash, the agent possibly reads one line about a message that it has.
- Bad: if the agent stops while it takes the answer to an event, the program counts the message as delivered. `agents-army message list` still shows it.

## Status

Accepted
