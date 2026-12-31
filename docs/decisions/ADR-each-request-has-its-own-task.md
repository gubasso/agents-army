# Each request has its own task on one thread

## Context and Problem Statement

The start of a soldier waits for the login shell and for the terminal, which can take seconds. Other callers must get their answers in this time.

## Considered Options

- one task for each request on one thread — chosen.
- one request after the other — rejected: a slow terminal stops every caller.
- a pool of threads — rejected: each change of the soldiers then needs a lock.

## Decision Outcome

Chosen option: one task for each request on one thread — another task runs only at an `await`, so the code between two of them sees and changes whole records with no lock. `open` decides once before its waits and once more after them, and it writes the record in the same step as the second decision. Two callers therefore never get the same name.

Enforced by `soldiers:environment-is-clean` and `soldiers:fitting-soldier-is-reused`.

## Consequences

- Good: a slow program of the user stops only its own caller.
- Bad: a long computation with no `await` stops everybody, and each new wait needs a second look at the state.

## Status

Accepted
