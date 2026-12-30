# The state remembers the windows of a project

## Context and Problem Statement

A session opens in the window of its project. A tab of a session tells the project of its window, but a window can hold only the tab of the user after each session ended. Two openings at the same time must not make two windows.

## Considered Options

- keep the terminal, the ids, and the project of each window that opened, beside the tabs that the terminal lists — chosen.
- use only the tabs with a session — rejected: an empty window stays, and each new session would open another one.
- read the project from the folder of each program in a window — rejected: a shell of the user can go to each folder, so a window of the user would get sessions.

## Decision Outcome

Chosen option: keep each window in `windows.json` of the state. A window counts only while the terminal lists it with the same id and the same id for the desktop, because a terminal can use an id again after its restart. Each new window drops the ones of the same terminal that are gone.

One lock for each project holds from the list of the windows to the tab of the session. Openings in other projects do not wait.

Where a terminal cannot tell the id for the desktop, its window counts on each desktop, because nothing can place it.

Enforced by `places:one-window-per-project`.

## Consequences

- Good: a project keeps its window, also over a restart of the service.
- Bad: a slow terminal delays the other openings of the same project, up to the time limit of each action.

## Status

Accepted
