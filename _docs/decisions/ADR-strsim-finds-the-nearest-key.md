# The crate strsim finds the nearest key

## Context and Problem Statement

A caller or a file can hold a key with a typing error, such as `run.job`. The error must name the next step, and the best one is the key that the person wanted.

## Considered Options

- the crate `strsim` — chosen.
- name no key, and point to the list of all keys — rejected: the person must then look for the difference.
- write the comparison of two words in the program — rejected: it is a known algorithm with a tested crate.

## Decision Outcome

Chosen option: the crate `strsim` — `clap` already brings it for the names of the commands, so the build gets no new code.

Enforced by `program:error-names-the-next-step`.

## Consequences

- Good: a wrong key and a wrong command get the same kind of help.
- Bad: a new major version of `clap` can bring a second copy of the crate.

## Status

Accepted
