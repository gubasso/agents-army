# The list orders the profiles that fit a process

## Context and Problem Statement

Several profiles can fit one agent that the user started by hand, for example one agent and a program that starts it. The list and the events need one of them. The agents of the user now have an order in `agents.list`.

## Considered Options

- take the agent of `agents.default`, then the first entry of the list, then the alphabet — chosen.
- take the default agent, then the alphabet alone — rejected: the name of a file then counts more than the order that the user wrote.
- count only the profiles that an entry has — rejected: an agent that the user started with no entry then has no name and no events.

## Decision Outcome

Chosen option: take the agent of `agents.default`, then the first entry of the list, then the alphabet — the conversation still counts first, as `ADR-command-line-names-a-running-agent` says. The session shows the id of the entry, and the name of the profile where no entry has it.

An opening that finds such an agent offers each entry whose profile fits, because only the user knows which command started the agent.

Enforced by `agents:profile-adds-an-agent` and `sessions:unknown-session-is-offered-first`.

## Consequences

- Good: the user changes the choice with the order of the list.
- Bad: a new entry at the start of the list can change the name of an agent that already runs.

## Status

Accepted
