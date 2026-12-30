# The moment of a restart entry has its own file

## Context and Problem Statement

An entry `reboot` settles when the host starts again after the entry was added. A person who writes it into `tasks.yaml` gives no time. Each later change of the file moves the time of the file.

## Considered Options

- keep the moment of each entry at the first look, in a file of the program — chosen.
- take the time of the file at each look — rejected: a later edit moves the moment, and a restart before that edit no longer counts.
- write the moment into `tasks.yaml` — rejected: the contract names each field.

## Decision Outcome

Chosen option: `task-restarts.json` in the folder of the owner. It holds the time of the last change of the file, and the id that the kernel gives the present start of the host. `task list` and `task ready` keep it. `task validate` and `doctor service` keep nothing, because they must change nothing.

Enforced by `tasks:readiness-is-computed` and `doctor:doctor-changes-nothing`.

## Consequences

- Good: a restart settles the entry, whatever the person changes in the file later.
- Bad: after only `task validate` read an entry, a later edit still moves its moment.

## Status

Accepted
