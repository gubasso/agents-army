# A marked copy shows what a change takes

## Context and Problem Statement

A command names each comment that goes, with its line before the change. It also stops where an anchor carries the change into another entry, and it names the line of that anchor. Two comments can have the same text, and two anchors can have the same name. A comparison of the old and the new text then names the wrong line.

## Considered Options

- change a copy of the text where each comment and each anchor has a name of its own — chosen.
- compare the comments of the old and the new text — rejected: of two equal comments, nobody knows which one went.
- let each command report what it removes — rejected: each new command needs its own case, and one can forget it.

## Decision Outcome

Chosen option: the marked copy. The program makes the same change twice, first in the copy and then in the text. The names that are gone from the copy name the lines. The copy never reaches the file.

An anchor stops the change in three cases. An alias loses its anchor, the library moves the anchor into another entry, or the value of an alias differs after the change. For the last case, the program reads the value of each anchor in both copies. It does so only where the new text does not hold the wanted values.

Enforced by `tasks:writes-are-checked-first`.

## Consequences

- Good: one comparison covers every command, also a later one.
- Bad: a file with a comment or an anchor takes the time of two changes.

## Status

Accepted
