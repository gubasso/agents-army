# The id of a soldier stands apart from its name

## Context and Problem Statement

A soldier can get a new name later, and other soldiers refer to it as their superior. The program needs one value for a soldier that never changes.

## Considered Options

- an id from the time of the opening, beside the name — chosen.
- the name as the id — rejected: a new name then changes the record of each other soldier.
- a random id — rejected: it does not sort, so the order of the soldiers needs a second value.

## Decision Outcome

Chosen option: an id from the time of the opening — it is the count of milliseconds as 16 hexadecimal digits, and always greater than each id before it. The folder `soldiers/<id>/` of the state holds the record. The list of the folders is thus the list of the soldiers from the oldest to the newest.

Enforced by `soldiers:soldier-has-its-own-name`.

## Consequences

- Good: a new name changes one record, and the order needs no clock of its own.
- Bad: a person who reads the state sees ids and not names.

## Status

Accepted
