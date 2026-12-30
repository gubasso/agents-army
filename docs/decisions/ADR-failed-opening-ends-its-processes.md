# A failed opening ends its processes, and a late tab starts no agent

## Context and Problem Statement

A terminal can start the agent of a new session and then fail. It can also fail first and open the tab later. In both cases an agent runs on with nobody above it.

## Considered Options

- mark the session in its record, let each new tab ask the service first, and end the process that asked — chosen.
- look at the environment of each process, for a fixed time — rejected: a tab can start later, and the environment of another program can hold a secret.
- close the tab with the terminal profile — rejected: the terminal failed, and it gave no place of the tab.

## Decision Outcome

Chosen option: mark the session in its record, let each new tab ask the service first, and end the process that asked — no agent starts late.

The command of a tab is this program, with the id of the session and the command of the agent. It asks the service whether the opening still counts. If so, the process becomes the agent, with the same process id and environment. If not, it prints the reason and ends, and the tab closes. It waits up to ten seconds for a service.

The record keeps the process that asked, so no gap stays before the agent. After a failure, the service sends the signal `TERM` to it, `KILL` after 5 seconds, and the same to what runs below it. It also ends each agent whose environment names the socket of the session. Then the session leaves the list, and the command waits up to 3 seconds for that.

A marked session fits no order, leads nobody, and its events change nothing. The next service finds the mark in the record.

Enforced by `sessions:start-is-confirmed`.

## Consequences

- Good: a failed opening leaves no agent behind, and its name is free at once.
- Bad: each tab of a session starts one more program before its agent.

## Status

Accepted
