# The next journal follows a damaged one

## Context and Problem Statement

The service reads the journal at its start. A journal that nobody can read stopped the whole service, although each other file was right. The program must leave a damaged file unchanged and keep the rest usable, and each change of the state empties the folder of the journal first.

## Considered Options

- leave the damaged journal, and use a new folder with the next number — chosen.
- rename the damaged journal — rejected: the file that the user has to look at is no longer at its place.
- stop the service until the user repairs the file — rejected: one file stops everything.

## Decision Outcome

Chosen option: `journal-2/` follows `journal/`, and so on, and only the last one is in use. A journal is also damaged when an old file of it is missing or when it names a place outside the state. `doctor service` names each damaged one.

Enforced by `service:damaged-file-stops-only-itself`.

## Consequences

- Good: the service starts, and the user can still read the damaged file.
- Bad: a part of the change in the damaged journal can stay, because nobody knows its old files.

## Status

Accepted
