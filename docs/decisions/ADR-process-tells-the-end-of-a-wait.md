# The process of an agent tells the end of a wait

## Context and Problem Statement

A session waits at a prompt, and the user ends its agent there. Such an agent sends no last event, so its item stays in the list for ever.

## Considered Options

- look every half second whether the process of a waiting session still runs — chosen.
- wait for the end with a file descriptor of the process — rejected: it needs one open file and one task for each session, and a restart of the service must build them again.
- look only when somebody reads the list — rejected: a notification of the same item stays without a reader.

## Decision Outcome

Chosen option: look every half second whether the process still runs — it reads one small file for each waiting session, and none where nobody waits.

Enforced by `agents:stuck-session-is-noticed`.

## Consequences

- Good: the item goes away within a second, also after a restart of the service.
- Bad: the record holds the start time of the process too, because the kernel gives a number again.

## Status

Accepted
