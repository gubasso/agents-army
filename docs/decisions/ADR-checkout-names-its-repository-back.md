# A checkout names its repository back

## Context and Problem Statement

`core.worktree` of a repository can name each folder of the host. The root of a project selects the agent and the options of its ranks. A repository that names the folder of another project would get the section of that project.

## Considered Options

- count the value only when the `.git` in that folder leads to the same repository — chosen.
- count each value, as git does — rejected: a cloned repository then selects the section of another project.
- ignore the value — rejected: a submodule then has the name of its git folder.

## Decision Outcome

Chosen option: count the value only when the `.git` in that folder leads to the same repository — a file or a folder `.git` counts, and a linked worktree leads to the repository that it shares. If the value does not count, the search goes on as with no value. This adds a condition to the first step of `ADR-project-root-from-the-files-of-git`, and the rest of that record holds.

The file `commondir` of a git folder counts only when that folder stands in the folder `worktrees` of the repository that it names, after each link, as each worktree does. Without this condition, a soldier that writes its own git folder takes the keys that the user chose for another project, `args` and `edits` included.

A file `.git` or a link in a checkout needs no way back. Such a check takes the keys from a worktree that somebody moved, or that a container mounts at another path, with no reason that the user sees. The keys of a project are a choice and no barrier. A limit that must hold belongs in the command of `agents.list`.

Enforced by `config:highest-level-wins`.

## Consequences

- Good: only a folder that belongs to a repository gives it a name.
- Bad: a soldier that replaces its `.git` with a path to another project gets its keys.
- Bad: a checkout with no `.git`, which works in git with the variable `GIT_DIR`, gives no root.

## Status

Accepted
