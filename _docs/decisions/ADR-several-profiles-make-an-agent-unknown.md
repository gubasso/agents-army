# Several profiles make an agent unknown

## Context and Problem Statement

Several profiles can fit one agent that the user started by hand. The conversation can leave one of them. Where it does not, the list, the events, and the messages have no certain profile.

## Considered Options

- show the agent as `unknown`, print nothing at its events, and let its texts wait — chosen.
- take the default agent, then the order of the list — rejected: the agent can get a text in the form of another agent, and the list shows a guess.
- refuse each call of such an agent — rejected: it can still ask and send messages with no profile.

## Decision Outcome

Chosen option: show the agent as `unknown`, print nothing at its events, and let its texts wait — a text that waits is not lost, and a text in a wrong form can be.

The state follows the events, because an event names itself with no profile. The program reads no kind of a wait and no turn from a profile then.

The same holds for the id of an entry. The list shows it where exactly one entry has the profile. Where none or several have it, the list shows the name of the profile.

This replaces the choice of `ADR-list-orders-the-profiles-of-a-process`, and the last step of `ADR-command-line-names-a-running-agent`, where one of several profiles wins.

Enforced by `agents:profile-adds-an-agent` and `sessions:list-shows-the-real-state`.

## Consequences

- Good: a change of the default agent changes nothing for an agent that runs.
- Bad: with two entries for one profile, a message that needs the command of an entry waits for the next event.

## Status

Accepted
