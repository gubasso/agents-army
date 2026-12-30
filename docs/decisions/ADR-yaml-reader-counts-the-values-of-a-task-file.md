# The YAML reader counts the values of a task file

## Context and Problem Statement

A few lines of YAML can repeat millions of values with aliases. The contract gives a task file 200,000 values and 16 MiB of text, and it leaves the range up to the double free. Something must count, before the memory is full.

## Considered Options

- the limits of the YAML reader, set so that no file inside the contract reaches one — chosen.
- a counter of the program after the read — rejected: the memory is full by then.
- a counter of the program before the read — rejected: it needs a second YAML reader, which can disagree with the first one.

## Decision Outcome

Chosen option: the limits of the YAML reader. It stops during the read.

- Values: 400,000. The reader also counts the names of the fields, and a file has fewer names than values.
- Text: 32 MiB.
- Copies for anchors: 1,850,000. A right file with 200,000 values and an anchor at each place needs at most 1,822,222.
- Text of these copies: 160 MiB. A text has at most five anchors around it and on it.

In a measurement, files with 400,000 values and 32 MiB of text took from 73 MB to 449 MB, by the number of their anchors. This was a build for development, on 30 December 2026.

Enforced by `tasks:validate-names-each-problem`.

## Consequences

- Good: the same file gives the same result each time.
- Bad: a file with a wrong shape can put more anchors around each other. Then the program refuses it for its anchors below the two numbers.

## Status

Accepted
