# A large request waits in a file

## Context and Problem Statement

One session can send many large requests at the same time. The service must not hold all of them in its memory. It has one thread for every caller, so a slow connection must not stop the others.

## Considered Options

- write the parts of a large request into a temporary file until it is whole — chosen.
- keep each request in memory — rejected: 32 connections of each session can then take 512 MiB.
- accept only small requests — rejected: the text of a message can be long.

## Decision Outcome

Chosen option: write the parts of a large request into a temporary file until it is whole — a small request stays in memory, and only a whole request becomes one text. The file has no name, so it goes away with the connection. A large answer waits in the same way.

A request has 30 seconds to arrive whole. For an answer, the limit of 30 seconds counts the time with no progress of the caller. Each limit ends only the connection. An accepted request runs to its end, also where nobody reads the answer.

The service reads no request before it counts the connections of the session. It refuses a request that is too large with an answer, and closes the connection then. The command reads this answer also when the writing failed. If the connection ends without an answer, the command says whether the request arrived whole.

Enforced by `service:session-has-a-fixed-list` and `service:request-runs-to-its-end`.

## Consequences

- Good: one session cannot fill the memory of the service or stop another session.
- Bad: a large request needs free space for temporary files.

## Status

Accepted
