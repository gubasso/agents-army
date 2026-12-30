# A running command tells the success of a start

## Context and Problem Statement

A session is `starting` until its start succeeded, and then its first text begins a turn. Many agents send no event at their start, so an event alone cannot tell this moment.

## Considered Options

- look at the process of the tab until it runs another program than `agents-army` — chosen.
- wait for the first event of the agent — rejected: an agent with no settings sends none, and its session stays `starting`.
- count the answer of the terminal as the success — rejected: the tab can still ask the service, or end before its agent starts.

## Decision Outcome

Chosen option: look at the process of the tab until it runs another program than `agents-army` — an opening in a tab waits for that, for at most 60 seconds. An event of the agent is a sign of the same success. One function of the service holds both signs, so another sign has one place.

The record of a session holds what its process did: whether it started and ended, its last turn, and what the profile shows of a turn. It holds no state. One function of the domain gives the state from these facts, so no two parts of the program can disagree.

Enforced by `sessions:list-shows-the-real-state`.

## Consequences

- Good: a session is `working` when its opening ends, also with no event.
- Bad: an opening ends a moment later, because it waits for its agent.

## Status

Accepted
