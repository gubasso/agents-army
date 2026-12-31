# The rank alone places a new tab

## Context and Problem Statement

The tabs of a session stand in the order of the ranks: general, colonel, aide, captain, lieutenant, worker. The user can move tabs, and can have own tabs between them. The program must find the place of a new tab.

## Considered Options

- the place directly before the first tab of a soldier with a lower rank, or else the end — chosen.
- an aide after its superior, and each other rank by the order — rejected: the place of an aide then depends on who stands where, and an aide of a captain breaks the order.
- sort the whole session at each opening — rejected: it undoes what the user moved, and a terminal profile has no action that moves a tab.

## Decision Outcome

Chosen option: the first tab of a lower rank — one look at the ranks from the left gives the place, and a new soldier stands after the others of its rank. A tab with no soldier never counts and never moves. This replaces `ADR-new-tab-moves-no-other-tab`.

Enforced by `places:tabs-follow-the-ranks`.

## Consequences

- Good: a session that the user arranged stays as it is.
- Bad: with two captains in one session, nothing shows which aide belongs to which captain, except the name of the aide.

## Status

Accepted
