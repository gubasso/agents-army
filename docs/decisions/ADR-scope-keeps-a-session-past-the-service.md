# A scope of systemd keeps a session past the service

## Context and Problem Statement

A terminal that the service starts belongs to the unit of the service. A stop or a restart of that unit ends each process in it, also a session with unsaved text.

## Considered Options

- run the action `open` through `systemd-run --user --scope` — chosen.
- run it as a transient service — rejected: systemd starts it then, and stdin and stdout need more care.
- only `KillMode=process` in the unit of the service — rejected as the one way: it does not hold for a service that a person puts into a unit of their own.

## Decision Outcome

Chosen option: a scope for each call of `open`, for each terminal profile. `systemd-run` becomes the program of the action, so the streams, the process id, and the limit of time stay as before. The action of a shipped profile goes by `/proc/<id of the service>/exe`, because `/proc/self/exe` names `systemd-run` there.

Where the host has no `systemd-run`, the action runs with no scope. Where `systemd-run` fails, the opening fails with its cause.

The facts come from `systemd-run --help`, read on 2026-12-29.

Enforced by `service:failure-loses-nothing`.

## Consequences

- Good: a profile of the user needs nothing for it.
- Bad: with `systemd-run` and no systemd of the user, such as in some containers, no tab opens.

## Status

Accepted
