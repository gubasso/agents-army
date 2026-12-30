# The crate etcetera names the XDG folders

## Context and Problem Statement

The program keeps its files in the folders of the XDG variables, with the defaults of the standard. A relative path in a variable does not count.

## Considered Options

- the crate `etcetera` — chosen.
- the crate `directories` — rejected: it needs `option-ext` with the license MPL-2.0, which `deny.toml` does not allow.
- read the variables with own code — rejected: the program then owns the defaults and the edge cases of a standard.

## Decision Outcome

Chosen option: the crate `etcetera` — it follows the standard on Linux, gives also the folders for the state and the sockets, and has a license that the project allows.

Enforced by `program:files-follow-the-xdg-folders`.

## Consequences

- Good: one module names each folder of the program.
- Bad: the crate has one more way for other systems, which the program does not use.

## Status

Accepted
