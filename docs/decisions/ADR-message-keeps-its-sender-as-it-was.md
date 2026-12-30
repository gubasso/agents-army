# A message keeps whether its sender was the superior

## Context and Problem Statement

`agents-army message show` can print a message long after its arrival. The first line then gives the rank and the words `your superior` as they were at the time of sending. The program must know them after a change of the chain.

## Considered Options

- keep one more value in the file of the message — chosen.
- read the earlier chain from the log of the changes — rejected: a damaged log then changes who gave an order.
- keep the whole first line — rejected: a later name of the sender does not show, and another reader gets another line.

## Decision Outcome

Chosen option: keep one more value in the file of the message — the file already holds the sender with its rank.

Enforced by `messages:sender-is-shown`.

## Consequences

- Good: one file gives the first line for each reader.
- Bad: the fact stands in the file of each message, also where nobody reads it later.

## Status

Accepted
