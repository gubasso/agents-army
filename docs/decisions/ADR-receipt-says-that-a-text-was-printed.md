# A receipt says that a text was printed

## Context and Problem Statement

`agents-army message wait` can wait for days before it prints a text. Its reader, its agent, or the service can end at each moment. A text must arrive one time, and none can go away without a word.

## Considered Options

- keep the connection open, and let the command send a receipt after it printed — chosen.
- count a text as delivered when the service sent it — rejected: the text is lost when the command cannot print it.
- let the command ask again after a pause — rejected: it uses processor time, and the text comes late.

## Decision Outcome

Chosen option: the receipt. The service marks the text as moving before it sends it. The receipt then says whether the text was printed. If not, the text waits for the next event. Both steps have ten seconds. A text that the command did not take waits for the next event. With only the receipt missing, the message is in doubt, and the agent gets its id.

The service knows only the newest waiting command of a soldier. A turn takes this place away, so the command ends without a text.

The command also waits for the end of its agent, through a `pidfd` of Linux. The agent is the outermost process above it with the socket of the soldier. While no service answers, the command tries again after one second. With no such agent, it ends.

After a printed text, the soldier has the state `working` until its next event `turn_ended`.

Enforced by `messages:message-arrives-once` and `messages:idle-soldier-wakes-up`.

## Consequences

- Good: a restart of the service loses no text and ends no waiting command.
- Bad: a pipe takes a text before its reader reads it. If the agent ends or changes its session then, the message counts as delivered, and `agents-army message list` still shows it.
- Bad: if the service misses the event `turn_ended`, the soldier stays `working`. A text then waits for its next event.

## Status

Accepted
