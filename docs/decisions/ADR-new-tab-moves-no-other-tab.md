# A new tab moves no other tab

## Context and Problem Statement

The tabs of a session stand in the order of the ranks. The user can move tabs, and can have own tabs between them.

## Considered Options

- find a place for the new tab, and leave each other tab where it is — chosen.
- sort the whole session at each opening — rejected: it undoes what the user moved, and a terminal profile has no action that moves a tab.

## Decision Outcome

Chosen option: find one place. A new tab stands before the first soldier with a later rank, or else at the end. A tab of the user never counts. An aide stands after its superior and the other aides of that superior. Where its superior has no tab in the session, an aide stands at the end.

The program computes the place from the list of the tabs, so it needs no memory of the order.

Enforced by `places:tabs-follow-the-ranks`.

## Consequences

- Good: a session that the user arranged stays as it is.
- Bad: after the user moved a tab, a new one can stand at a surprising place.

## Status

Accepted
