# A look at the history and a new version take turns

## Context and Problem Statement

git writes the parts of a version one after the other. A check of the history at that moment finds a part missing, and the program then calls a healthy history damaged. A look can take two minutes, and no command can wait for that long. `doctor` also looks where no service runs.

## Considered Options

- a lock on the folder of the history, shared by the looks — chosen.
- a second check after a failed one — rejected: a version can come into each of them.
- a lock inside the service — rejected: a look of `doctor` does not see it.
- a check of a copy — rejected: a copy of years of versions takes long too.

## Decision Outcome

Chosen option: the lock on the folder. Several looks hold it at the same time, and a version holds it alone. The system takes it back when a process ends, so no crash leaves one.

No command waits for a turn to write. A command writes the version into `item-versions`, together with its change, and one task of the service brings it into the history. Only that task waits for the looks.

Who waits for the folder holds a second lock on `.git`, and everybody passes there first. So a row of looks lets a version in, and a row of versions lets a look in. A look ends with an error when it gets no turn in two minutes.

Enforced by `service:damaged-file-stops-only-itself`.

## Consequences

- Good: a healthy history is never called damaged because of a new version.
- Bad: during a long look, a new version is in `item-versions` and not yet in the history.
- Bad: on a file system without such locks, the turns do nothing.
- Bad: a git command of a person in that folder takes no turn.

## Status

Accepted
