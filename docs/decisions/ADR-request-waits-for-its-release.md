# A request waits for its release

## Context and Problem Statement

A service that hangs still has each connection in its queue. When it goes on, it finds the requests of commands that ended long ago with an error. The user then possibly sent the same message again. How does the service know that the command of a request still waits for it?

## Considered Options

- the service confirms the whole request, the command releases it, and only then the service acts — chosen.
- the service looks whether the connection is still open — rejected: the command can end right after that look, and then its error says that nothing changed.
- each request carries the time at which its command gives up — rejected: both sides then judge the same moment alone, and one of them can be late.

## Decision Outcome

Chosen option: a confirmation and a release — the command alone decides whether the request counts, and it decides before it ends. The release is a part of the request, so one limit of time covers both. A refusal of the service comes in place of the confirmation.

Enforced by `service:request-runs-to-its-end`.

## Consequences

- Good: a command that ended at its limit or by Ctrl-C leaves no late message and no late soldier.
- Good: a late call of an ended `agents-army message wait` cannot end a newer one.
- Good: the confirmation shows a service that hangs, also where the answer itself can take long.
- Bad: each request needs one more exchange on the socket.
- Bad: when the service ends after the release, nobody can tell whether it read it.

## Status

Accepted
