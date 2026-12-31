# A damaged record closes the look for a lost number

## Context and Problem Statement

The look for a lost last number reads each place that can name an id. A record in such a place can be damaged too. The text that is gone possibly named the highest id, so a number from the rest can name an earlier item again.

## Considered Options

- a damaged record is a place that nobody can read, and no new id comes — chosen.
- count each id that is left in the damaged record — rejected: nobody knows what the lost part named.
- close the place only where the text is no JSON — rejected: `agents-army doctor service` also calls JSON of another form damaged, and two checks would disagree.

## Decision Outcome

Chosen option: close the place — the check that tells `agents-army doctor service` about a damaged record also decides here. The name of the file and the text that is left still count for the number that the doctor shows. The file of an item is free text, so it closes the place only when nobody can open it.

This replaces only "also in a damaged file" in `ADR-lost-number-comes-from-each-place`. The rest of that record holds.

Enforced by `service:damaged-file-stops-only-itself`.

## Consequences

- Good: no id names a second item, also after two files are damaged.
- Good: new ids come again with no restart, after a person repairs or moves the file.
- Bad: one damaged record stops the new ids of each letter whose last number is lost.

## Status

Accepted
