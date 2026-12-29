# doctor asks the service for its files

## Context and Problem Statement

`doctor service` names each damaged file of the state. A session can run in a sandbox that closes the state, and the check must also work when no service runs.

## Considered Options

- ask the service, and read the files in the command where no service answers the user — chosen.
- always read the files in the command — rejected: in a session, each closed file looks damaged.
- always ask the service — rejected: the check fails when the user needs it most.

## Decision Outcome

Chosen option: both ways call the same function, which writes nothing. For a session with no service, the check is `skipped`. The answer holds only the path and the line of a file, because its text can be private. For a task file, the next step is `agents-army task validate`.

The files have a request of their own, because git reads each version of each item. That took 9 seconds for 15,000 versions, and the first answer of the service must come in 2 seconds. The look at the history can take 2 minutes. If git is missing or does not come to its end, nobody knows whether the history is damaged, and the check is `skipped` with that cause.

Enforced by `service:damaged-file-stops-only-itself` and `doctor:doctor-runs-on-a-broken-host`.

## Consequences

- Good: one function holds the check.
- Bad: each check reads every file of the state again.

## Status

Accepted
