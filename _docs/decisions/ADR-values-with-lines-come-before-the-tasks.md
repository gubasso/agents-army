# The values with their lines come before the tasks

## Context and Problem Statement

A person edits `tasks.yaml`, and the validation must name each problem with its line in one run. A parser that reads the text directly into the types of the tasks stops at the first wrong value.

## Considered Options

- read the text into plain values, each with its line, and then the tasks from the values — chosen.
- read the text directly into the types of the tasks — rejected: it reports only the first wrong value.
- run the parser again after each problem without the wrong part — rejected: each change of the text moves the lines.

## Decision Outcome

Chosen option: plain values first. `serde-saphyr` gives the line of each value. The reader goes on after a problem, with a value in its place that causes no other problem. The checks of the ids, the circles, and the statuses take the tasks and name a field of an entry, not a line. So a command can run them before any text exists.

The parser gives each repeated key to the reader, so it is one problem beside the others. The first value of the key counts for the other checks. The reader writes each problem in its own words. It takes at most 16 levels.

The size of the file bounds its values, anchors, and aliases, so their counts have no limit. A few bytes can repeat much, so the reader limits the repeated values, their text, and the copies for anchors. Each limit comes from the largest file of the contract, which needs about 1 second and 850 MB. No file needs more than 1.1 GB. The library refuses some lines with `%`, so each becomes a comment, except a right tag.

Enforced by `tasks:validate-names-each-problem` and `tasks:writes-are-checked-first`.

## Consequences

- Good: one run shows each problem, and one function holds the checks for a person and for a command.
- Bad: a text that is no YAML hides each other problem until it is corrected.

## Status

Accepted
