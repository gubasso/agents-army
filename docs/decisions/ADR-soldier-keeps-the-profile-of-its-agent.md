# A soldier keeps the profile of its running agent

## Context and Problem Statement

A soldier keeps the id of its agent, and each new process uses the present entry with this id. The user can change the profile of that entry, or remove the entry, while the process still runs. The events of this process keep the form of the old profile.

## Considered Options

- keep the name of the profile in the record of the soldier, from the start of each process — chosen.
- look the profile up through the id at each event — rejected: a change of the list then makes the events of a running agent unreadable.
- keep the whole text of the profile — rejected: a correction of a profile then does not reach a running soldier.

## Decision Outcome

Chosen option: keep the name of the profile in the record of the soldier, from the start of each process — the id leads to the command of the next process, and the name leads to the form of the events of this one. A record with no such name takes the id as the name.

Enforced by `agents:command-comes-only-from-the-list`.

## Consequences

- Good: a change of the list breaks no running soldier.
- Bad: the record holds two names that are the same in most soldiers.

## Status

Accepted
