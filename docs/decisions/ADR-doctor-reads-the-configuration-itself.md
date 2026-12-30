# The check of the configuration works without the service

## Context and Problem Statement

The service loads the configuration, so it answers the commands that show it. The checks must also run on a host where nothing else does, and a mistake can be the reason why the service does not run.

## Considered Options

- ask the service, and load the same files in the command where no service answers — chosen.
- always load the files in the command — rejected: the command can have other XDG variables than the service, and then it shows values that nobody uses.
- always ask the service — rejected: the check fails on the host that needs it most.

## Decision Outcome

Chosen option: ask the service, and load the same files in the command where no service answers — both ways call the same function, so they find the same mistakes.

Enforced by `config:shown-value-is-the-used-value` and `doctor:doctor-runs-on-a-broken-host`.

## Consequences

- Good: one function holds the check, and the user needs no running service for it.
- Bad: without the service, the values come from the variables of the caller.

## Status

Accepted
