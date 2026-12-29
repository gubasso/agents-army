# A start tries again for a moment

## Context and Problem Statement

A child process holds a copy of each open file until its own program starts. If a crash ends the service in this moment, the child keeps the lock of the state and each socket for some milliseconds. A service that starts then takes the child for another service and ends.

## Considered Options

- try again for one second, for the lock and then for the sockets — chosen.
- take a lock that no child inherits — rejected: the start then meets the sockets that the child still holds, and a session whose socket is in use has no way to the service until the next start.
- leave the second try to systemd — rejected: a service that the user starts by hand has no systemd, and the log then tells of another service that does not exist.

## Decision Outcome

Chosen option: try again for one second, for the lock and then for the sockets — it covers both, and a service that really runs holds its lock for longer.

The tries for all sockets share one second, so a start with many sessions waits no longer. Only the start waits. A session that opens later tries its socket one time, because the answer to one caller never waits for another one.

This serves `service:session-is-known-by-its-socket`.

## Consequences

- Good: a start right after a crash works, and each session keeps its socket.
- Bad: a second service ends after one second, and not at once.

## Status

Accepted
