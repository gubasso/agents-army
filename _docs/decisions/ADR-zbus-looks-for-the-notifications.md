# zbus looks for the service of the notifications

## Context and Problem Statement

`doctor service` tells whether a service of the desktop notification runs. That is a question to the session bus.

## Considered Options

- the crate `zbus` — chosen.
- a program such as `busctl` — rejected: the host needs one more tool.
- an own client for the bus — rejected: the login to the bus is a protocol with its own mistakes.

## Decision Outcome

Chosen option: `zbus`, which the tests of the desktop use already. The command looks itself, because the bus belongs to the login of its caller. It asks only who owns the name, so it starts no service.

Enforced by `doctor:category-runs-alone` and `doctor:doctor-changes-nothing`.

## Consequences

- Good: the later notifications can use the same crate.
- Bad: the program gets a crate with many parts.

## Status

Accepted
