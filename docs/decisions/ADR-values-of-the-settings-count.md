# The values of a settings file count, and not its form

## Context and Problem Statement

`agents-army doctor agents` says whether the file of an agent holds the settings of its profile. The user adds them by hand to a file that can hold other settings, and an agent can write the file again in its own form.

## Considered Options

- compare the values of JSON and TOML, and the text of each other form — chosen.
- compare the text — rejected: another indent is then a problem.
- look only for the words `agents-army event` — rejected: one of seven events is then enough.

## Decision Outcome

Chosen option: compare the values of JSON and TOML, and the text of each other form — each value of the profile must be there, and the file can hold more.

Enforced by `agents:gap-is-stated`.

## Consequences

- Good: a file with more hooks of the user is right.
- Bad: a narrower condition that the user adds to a hook does not show. `agents:missing-events-are-found` finds only a soldier with no event at all.

## Status

Accepted
