# A session remembers the other conversation of its agent

## Context and Problem Statement

An agent can be in a conversation that is not the own one of its session. The line of the event tells the user, but only in the terminal of the agent, where a later text hides it. `agents-army doctor service` must still tell it, also after a restart of the service.

## Considered Options

- keep the id and the process of the agent in the record of the session, and look at the rest at each check — chosen.
- keep the whole text of the line — rejected: the other agent can end, and then the next step is wrong.
- read the open conversation from the terminal at the check — rejected: not each terminal shows one.

## Decision Outcome

Chosen option: the id and the process — the check looks again who has the conversation, so the next step fits the present state. The word goes away with the next event in an own conversation, with the end of the session, and with the end of this process.

For an agent that the user started by hand, the program looks for its tab. The service keeps the event first, and no text for the agent is on its way in this time. All looks of one command take at most 10 seconds together. After that, the line names the process and its folder. It does not say that no tab exists, because nobody knows it.

`agents-army event` waits for this answer with no limit of its own, so a slow terminal takes no text from the agent.

Enforced by `service:file-is-read-as-the-caller` and `doctor:category-runs-alone`.

## Consequences

- Good: the note and the line give the same next step.
- Bad: while a terminal hangs, each event in such a conversation holds the agent for up to 10 seconds.
- Bad: a service that hangs holds the agent until it ends.

## Status

Accepted
