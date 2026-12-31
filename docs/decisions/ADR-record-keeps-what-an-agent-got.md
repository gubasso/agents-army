# The record of a soldier keeps what its agent got

## Context and Problem Statement

`agents-army whoami` gives a soldier its order and its rules again, for example after the agent shortened its context. The rule files can change after the start, and a brief can come from stdin. So the program cannot find either of them again later. A record from an older version of the program holds neither.

## Considered Options

- keep the text of the brief and the rules with their sources in the record of the soldier — chosen.
- keep the first message as one text — rejected: a reader of the JSON output cannot tell the order, the rules, and their sources apart.
- read the brief and the rules from the conversation of the agent — rejected: not each agent has a file with its conversation, and a rule has no source there.

For a record without them:

- say that they are not known — chosen.
- show the rules of now — rejected: the soldier possibly got other ones, and the output does not show the difference.

## Decision Outcome

Chosen option: keep both in one part of the record, `instructions` — each later start and each later brief changes that one part. Without that part, `whoami` gives the order `null` with a warning on stderr. `whoami --rules` fails, and names `agents-army rules show`, which prints the rules of a new soldier.

Enforced by `agents:soldier-gets-the-rules-of-its-rank`.

## Consequences

- Good: a mistake in the configuration does not change the output of `whoami`.
- Bad: each record holds the texts of all its rules, so it is some kilobytes larger.

## Status

Accepted
