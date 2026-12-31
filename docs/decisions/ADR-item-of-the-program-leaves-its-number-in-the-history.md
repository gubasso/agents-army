# An item of the program leaves its number in the history

## Context and Problem Statement

The program makes items itself: for a prompt, for an unsent text, and for failures. Such an item ends with no trace. If the record of the last number is lost after that, nobody knows the highest number, and an id comes back.

## Considered Options

- give each such item a file and a version in the history of the items, as a question has — chosen.
- continue with the time in microseconds as the number — rejected: the ids get long, and a later clock can be wrong.
- keep a second copy of the record — rejected: one fault of the folder takes both.

## Decision Outcome

Chosen option: a file and a version in the history — one look then finds the last number of each letter. The item gets its number, its file, its version, and the new record in one change. When the item ends, the file goes away, and the history keeps it.

An item begins with no number, and no list shows it before it has one. While the number is lost, the item waits. The program looks at its start, when an item needs a number, and once a minute while one waits.

The record of a last number is the number and one line feed. A record that is cut at any place has no line feed, so it is damaged and never a lower number.

This replaces `ADR-own-file-counts-the-waits`. The place of the record is now `waits/last-number`.

Enforced by `service:damaged-file-stops-only-itself` and `agents:stuck-soldier-is-noticed`.

## Consequences

- Good: no fault of the record gives an old id to a new item.
- Good: a cut record starts a look, with no repair.
- Bad: each prompt adds two versions to the history.
- Bad: while a place is closed that can name a number, a prompt is not in the list, and only `agents-army doctor` tells why.
- Bad: a person who writes the record must end it with a line feed.

## Status

Accepted
