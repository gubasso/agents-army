# A pointer of a checkout needs its way back

## Context and Problem Statement

A file or a link `.git` can lead to the repository of another project. A folder with such a pointer then gets the keys that the user chose for that project. `ADR-checkout-names-its-repository-back` accepted this for a pointer in a checkout.

## Considered Options

- count a pointer only when the repository names the folder too — chosen.
- count each pointer, as git does — rejected: one written file selects the agent and the options of another project.
- refuse a folder with such a pointer — rejected: a worktree that somebody moved then opens no session.

## Decision Outcome

Chosen option: count a pointer only when the repository names the folder too — the file `gitdir` of a linked worktree must lead back to the folder, and in every other case the main checkout must be the folder itself. If the pointer does not count, the folder is a project of its own. One line on stderr tells this, so the user sees why the keys of the project are missing.

A repository that names no main checkout gives no keys of another project. Its pointer counts, and no line shows.

This replaces the paragraph of `ADR-checkout-names-its-repository-back` about the way back of a file `.git`. The rest of that record holds.

Enforced by `config:highest-level-wins`.

## Consequences

- Good: a pointer alone gives no folder the keys of another project.
- Bad: a worktree that somebody moved loses the keys of its project until `git worktree repair`.
- Bad: a session that can write both sides still gets the keys. The specs accept this risk.

## Status

Accepted
