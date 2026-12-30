# The folder of the call gives the root where git does not

## Context and Problem Statement

The root of a project is its main checkout. Where the git folder stands apart from the checkout, and `core.worktree` is missing, no file of git names that checkout. A bare repository has no main checkout at all.

## Considered Options

- take the root from the folder of the call, and from the calling session for a linked worktree — chosen.
- take the git folder as the root — rejected: the user then writes a path into the configuration that is no place of their work, and a captain gets a home in no checkout.
- keep the last known main checkout of each repository in the state — rejected: the folder can move, and the root then depends on what ran before.

## Decision Outcome

Chosen option: take the root from the folder of the call, and from the calling session for a linked worktree. The files of git still come first, as `ADR-project-root-from-the-files-of-git` says in its steps 1 and 2. This replaces step 3 of that record, the shared folder itself. A bare repository is no project, and `core.bare` counts from `config.worktree` too, because git can keep it there.

The program looks for the root of a session one time, at its opening. Each later look uses the root in the record of the session.

Enforced by `config:highest-level-wins` and `sessions:session-works-at-its-home`.

## Consequences

- Good: the root is always a checkout with files.
- Bad: the user and a session can get two different roots in the same linked worktree, until `core.worktree` names the main checkout.

## Status

Accepted
