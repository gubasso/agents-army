# Two rule files conflict when their patterns can fit one path

## Context and Problem Statement

Two files can change the same rule for different projects. The program must name a conflict before a soldier starts, and a pattern such as `~/work/*` can fit projects that do not exist yet.

## Considered Options

- compare the two patterns with each other — chosen.
- compare both with the project of the caller — rejected: the same files are then right in one folder and wrong in another.
- take the longer pattern, as for a section of a project — rejected: the specs call two files about one rule in the same place a mistake.

## Decision Outcome

Chosen option: compare the two patterns with each other — the result depends on the files alone, so one check finds every conflict.

Enforced by `rules:user-changes-any-rule`.

## Consequences

- Good: `agents-army doctor config` shows the conflict in each folder, and before the project exists.
- Bad: two patterns can conflict about a path that no project has.

## Status

Accepted
