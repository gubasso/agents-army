# One item holds the failures of a soldier

## Context and Problem Statement

A hook of an agent can fail many times, each time with another text. An item for each text hides every other item. The user still needs to know how often the hook failed, and when.

## Considered Options

- one item for each soldier, with a number, the first failure, and the last one — chosen.
- one item with each failure in it — rejected: a soldier can write thousands of lines, and the log holds them already.
- one item for each error text — rejected: a text with a time or a number in it makes an item each time.

## Decision Outcome

Chosen option: one item for each soldier, with a number, the first failure, and the last one — its size stays the same. All agents that are no soldier share one item, so each of the two failures keeps its caller.

A command of the user keeps one item for each command with its error text.

A `failures.log` above 64 KiB adds no failure to the number, because nobody knows how many are missing. The item keeps only the fact. An item that comes only from this fact has the number 1.

The kind of an event counts also where its text is no JSON. The event is a failure too, and the agent gets no text for it.

Enforced by `program:failure-without-a-screen-is-seen`.

## Consequences

- Good: a hook that fails all day makes one item.
- Bad: only the log has the failures between the first and the last one.
- Bad: an older line that comes late takes the title, so the title of an open item can change. The file of the item then gets a new version.

## Status

Accepted
