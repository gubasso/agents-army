# A lost last number comes from each place that can name it

## Context and Problem Statement

The state holds the last number of each letter of an id in one file, which can be damaged or missing. An id must never name another item later, so the program needs the highest number again. A look at the history can take minutes.

## Considered Options

- read the records, the items, the messages, and each text in the history, once for each lost number — chosen.
- take the highest record that is left — rejected: an item that ended leaves no record, and a new one gets its id.
- start far above the last known number — rejected: nobody knows how far is enough, and the ids get long.

## Decision Outcome

Chosen option: one look at each place. It counts each whole word with the letter and up to 15 digits, also in a damaged file. git gives every text that it holds, so a version that a later one replaced counts too.

The look runs beside the other work of the service. It starts with the service, and again when something needs a new id. All who need one wait for the same look. A place that nobody can read ends it with no number, and the user can then write the number into the file.

A message of the program that has no number yet waits in the folder `messages-without-a-number`. It gets its number when the file works again, also after a restart.

This replaces the rule that a damaged file with a last number stays in its place. It gets the name `last-number.damaged-1` beside the new one.

Enforced by `service:damaged-file-stops-only-itself`.

## Consequences

- Good: no fault of this file gives an id to a second item.
- Bad: a text that names a high id by chance raises the next number.
- Bad: with git missing and a history there, no new id comes after the file is lost.

## Status

Accepted
