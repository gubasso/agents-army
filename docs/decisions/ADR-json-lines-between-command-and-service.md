# One JSON line for each request and each answer

## Context and Problem Statement

The command and the service are two processes of the same program. They talk over a Unix socket, and each later command adds a request. The form of a message decides how a person can read it, and how both sides find its end.

## Considered Options

- one line of JSON for each message — chosen.
- a length before a binary message — rejected: a person cannot read it, and it needs one more library.
- HTTP over the socket — rejected: the program needs no path, no header, and no second client.

## Decision Outcome

Chosen option: one line of JSON for each message — the types of the requests are the whole protocol, and `serde_json` already writes the machine output.

Enforced by `program:error-names-the-next-step` and `config:list-shows-the-values-in-use`.

## Consequences

- Good: each request is one Rust type, and an answer carries its error with the exit code.
- Bad: a message cannot hold raw bytes, so an output of a script needs another form.

## Status

Accepted
