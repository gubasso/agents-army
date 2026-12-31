# The state remembers the sessions of a project

## Context and Problem Statement

A soldier opens in the session of its project. A tab of a soldier tells the project of its session, but a session can hold only the tab of the user after each soldier ended. Two openings at the same time must not make two sessions.

## Considered Options

- keep the terminal, the ids, and the project of each session that opened, beside the tabs that the terminal lists — chosen.
- use only the tabs with a soldier — rejected: an empty session stays, and each new soldier would open another one.
- read the project from the folder of each program in a session — rejected: a shell of the user can go to each folder, so a session of the user would get soldiers.

## Decision Outcome

Chosen option: keep each session in `sessions.json` of the state. A session counts only while the terminal lists it with the same id and the same id for the desktop, because a terminal can use an id again after its restart. Each new session drops the ones of the same terminal that are gone.

One lock for each project holds from the list of the sessions to the tab of the soldier. Openings in other projects do not wait.

Where a terminal cannot tell the id for the desktop, its session counts on each desktop, because nothing can place it.

Enforced by `places:one-session-per-project`.

## Consequences

- Good: a project keeps its session, also over a restart of the service.
- Bad: a slow terminal delays the other openings of the same project, up to the time limit of each action.

## Status

Accepted
