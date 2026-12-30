# A failure leaves its folder in one change

## Context and Problem Statement

A hook of an agent can fail while the service does not run. Its line then waits in the scratch folder of the session. One failure must make one item, also after a crash at any step.

## Considered Options

- move the file into the state folder, then commit the items with the removal of the moved file — chosen.
- read the file where it is, and delete it — rejected: a line that a hook adds between the two steps is lost.
- give each line an id and remember the ids — rejected: the list grows without a limit, and a session can write each id.

## Decision Outcome

Chosen option: move the file into the state folder, then commit the items with the removal of the moved file — the move takes the file from its writers in one step, and the journal of the state makes the rest one change. After a crash before the change, the next start takes the moved file first.

The name of the moved file holds the id of the session, so its lines count only for that session. The service opens the file without a link and accepts only a plain file with one name. It reads at most 64 KiB. The log of the program has a counter in the same change, because the user keeps this file.

If the list of failures is damaged, each file and each line stays in its place until the repair. A failure that the service takes then gets a mark in the log, and a later start makes its item again.

The running service also looks every 10 seconds.

Enforced by `program:failure-without-a-screen-is-seen`.

## Consequences

- Good: no step of a crash makes a second item or loses one.
- Good: a session can add false failures only about itself.
- Bad: a scratch folder must stay on the file system of the state folder, because only there a move is one step.

## Status

Accepted
