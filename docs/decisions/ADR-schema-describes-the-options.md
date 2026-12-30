# The options come from the schema of the types

## Context and Problem Statement

`config options` prints each key with its type, its accepted values, its default, and its meaning. The load and the check use Rust types. Two lists of the same keys drift apart.

## Considered Options

- generate a schema from the types, commit it, and embed it — chosen.
- write a table of the options by hand — rejected: nothing tells when a key is missing in it.
- generate the schema when the program runs — rejected: the released program then carries the generator.

## Decision Outcome

Chosen option: generate a schema from the types, commit it, and embed it — a unit test compares the committed file with the types, so the list holds exactly the keys that a file can hold.

Enforced by `config:options-show-what-exists`.

## Consequences

- Good: a new key needs one change in the types and one run of `just schema`.
- Bad: the repository holds a generated file of some hundred lines.

## Status

Accepted
