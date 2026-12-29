# A conflict of two rule files needs a project that exists

## Context and Problem Statement

Two rule files that change one rule for the same project are a mistake, and a mistake stops each opening. A `*` in the path of a project stands for any text, so almost any two paths can fit some path that nobody has. The program must decide which projects count.

## Considered Options

- the project of the command alone, and in `agents-army doctor config` also each project that a path names without a star — chosen.
- each project that a path names, for every command — rejected: a mistake about one project then stops the work in another one.
- compare the two patterns with each other — rejected: it stops the work for a project that does not exist.
- search the disk for each repository that a pattern fits — rejected: `~/*` then reads the whole home folder at each command.

## Decision Outcome

Chosen option: the project of the command alone, and in `agents-army doctor config` also each project that a path names without a star — only the project with the mistake stops, and the check still finds what it can find with no search. An opening reads the mistakes in the context of its own project, before it looks for a session that fits. Two tables with no `projects` hold for every project, so they always conflict. This replaces `ADR-patterns-that-share-a-path-are-a-conflict`.

Enforced by `rules:user-changes-any-rule`.

## Consequences

- Good: only a real project stops, and no other one with it.
- Bad: two patterns with a star show their conflict only in a project that both fit, so `agents-army doctor config` can be clean in one folder and name the mistake in another one.

## Status

Accepted
