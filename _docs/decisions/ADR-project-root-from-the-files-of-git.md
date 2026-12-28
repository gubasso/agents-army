# The root of a project comes from the files of git

## Context and Problem Statement

A section of the configuration stands for a repository with all of its worktrees. For each request, the service must find one name for the repository, which is the same in each worktree.

## Considered Options

- read the files of git directly — chosen.
- start `git rev-parse` — rejected: it starts a process for each path of each request, and git refuses a folder with another owner.
- add a git library — rejected: it is a large dependency for a few small files.

## Decision Outcome

Chosen option: read the files of git directly — `.git` and `commondir` lead from each worktree to the folder that all of them share, and the name comes from that folder alone. It is the first of these that exists:

1. The checkout that `core.worktree` names, as in a submodule.
2. The folder above, where its `.git` is or names the shared folder.
3. The shared folder itself, as for a bare repository.

The caller picks the folder, so the service reads only regular files, with a limit for their size.

Enforced by `config:highest-level-wins` and `config:list-shows-the-values-in-use`.

## Consequences

- Good: the lookup needs no process, and it works when `git` is missing.
- Bad: a repository from `git clone --separate-git-dir` has the name of its git folder, and the program does not know `GIT_DIR`.

## Status

Accepted
