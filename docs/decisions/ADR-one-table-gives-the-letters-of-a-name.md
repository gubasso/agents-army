# One table gives the letters of a name

## Context and Problem Statement

A soldier gets its name from a folder or a scope, and a name holds only `a-z`, `0-9`, and dashes. The text can hold letters with accents, such as `ç`, letters with no plain form in Unicode, such as `ø`, and letters of another script. For some of them, more than one transcription is usual.

## Considered Options

- the table of the crate `deunicode`, called for one letter at a time — chosen.
- the decomposition of Unicode, which takes the accents off — rejected: it has no plain form for `ø`, `ł`, and `æ`, and none for another script.
- a table of our own — rejected: nobody here can judge the letters of each script, and the table would grow with each report.
- a dash for each letter outside ASCII — rejected: a folder in Cyrillic letters then gives no name at all.

## Decision Outcome

Chosen option: `deunicode` — one published table gives the same name for the same folder on each computer. It brings no other package.

The program asks it only for letters, because it also has words for symbols, such as `EUR` for `€`. Of its answer, only letters and digits stay, so the quote in `ob'ekt` goes with no dash. A character with an empty answer, such as an accent that stands after its letter, gives nothing.

Enforced by `soldiers:soldier-has-its-own-name`.

## Consequences

- Good: a user of each script recognizes the name of a folder.
- Bad: Han characters get their Mandarin reading, which a reader of Japanese does not expect. `--name` gives another name.
- Bad: a later version of the table can give another name to a new soldier. A soldier that exists keeps its own.

## Status

Accepted
