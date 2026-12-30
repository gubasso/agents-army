# A new task has an empty history

## Context and Problem Statement

A task that is removed frees its id, and a new task can take it. The history has one list for each id. With the old list, the new task counts as a task that was done before.

## Considered Options

- a command that adds or removes a task takes the list of its id away — chosen.
- keep the list, and start a new part in it — rejected: each reader of the history then needs to find the last part.
- refuse an id that the history has — rejected: no rule asks for it, and a person cannot see the reason in the task file.

## Decision Outcome

Chosen option: the list goes away in the same change that adds or removes the task. With a damaged history, both commands work on and leave it as it is.

Enforced by `tasks:history-keeps-each-change`.

## Consequences

- Good: a new task takes nothing from an earlier one with its id.
- Bad: the history of a removed task is gone.

## Status

Accepted
