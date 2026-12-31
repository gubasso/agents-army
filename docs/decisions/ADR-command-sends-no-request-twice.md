# A command sends no request twice

## Context and Problem Statement

The service can end after it took a request and before its whole answer arrived. The command then does not know whether the work was done. What does it do with a request that only reads, and with one that changes something?

## Considered Options

- send no request a second time after the service took it — chosen.
- send only a request that reads a second time — rejected: each new request then needs a correct entry in a list of the harmless ones, and one wrong entry does a work twice.
- give each request an id that the service remembers — deferred: revisit if a lost answer is a problem in practice.

## Decision Outcome

Chosen option: no second time — the command says that it cannot know the result, and ends with 1. The person or the agent that ran it can look at the result and run it again.

These commands have their own way: `agents-army message wait` tries again, `agents-army doctor` goes on and looks itself, `agents-army service restart`, `agents-army setup`, and `agents-army uninstall` start or stop the service themselves, `agents-army event` ends with 0, and `agents-army open --here` and `agents-army resume --here` give the exit code of an agent that started.

Two choices of the earlier record stay. While nothing took the request, a command tries again for up to ten seconds. An agent whose socket is closed while the one of the user is open asks there at once, because it outlived its soldier.

Enforced by `service:request-runs-to-its-end` and `service:missing-service-is-named`.

## Consequences

- Good: one rule holds for each request, and no list decides about a new one.
- Bad: a look fails too when the service ends in the middle of it, and somebody has to run it again.
- Bad: a new tab whose service ends in that moment starts no agent, so its opening fails.

## Status

Accepted
