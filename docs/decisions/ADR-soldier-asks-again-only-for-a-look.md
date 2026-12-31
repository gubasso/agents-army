# A soldier asks again only for a look

## Context and Problem Statement

The command of a soldier waits up to ten seconds for a service that starts again. The service can also end after it took a request and before its answer arrived. The command then does not know whether the work was done.

## Considered Options

- try the closed socket again for each request, and repeat a lost request only when a second one adds nothing — chosen.
- repeat each lost request — rejected: a message or a question can arrive twice.
- give each request an id that the service remembers — deferred: revisit if a lost answer to a change is a problem in practice.

## Decision Outcome

Chosen option: a second try only where it does no work twice. An agent whose socket is closed while the one of the user is open asks there at once. It outlived its soldier, because the service opens the socket of the user last. The user gets each error at once.

Enforced by `service:failure-loses-nothing` and `service:missing-service-is-named`.

## Consequences

- Good: a restart of the service stops no agent, and no request runs twice.
- Bad: when the service ends in the middle of a change, the command fails although the change can be there.

## Status

Superseded by [A command sends no request twice](ADR-command-sends-no-request-twice.md).
