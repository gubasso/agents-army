# An open folder shortens the path of a socket

## Context and Problem Statement

The socket of a soldier carries its name, which has up to 64 characters. The address of a Unix socket holds at most 107 bytes, so a long name in a long runtime folder does not fit.

## Considered Options

- address the socket through `/proc/self/fd/<number>/` of its open folder — chosen.
- limit the names further — rejected: the contract accepts 64 characters.
- change the current folder before each connection — rejected: the folder belongs to the whole process, and the service has many tasks.
- give each socket a short random name — rejected: a person cannot tell which soldier it serves.

## Decision Outcome

Chosen option: address the socket through its open folder — only a path over the limit takes this way, and each command of the program uses it for both ends.

Enforced by `soldiers:soldier-has-its-own-name`.

## Consequences

- Good: every accepted name works in every runtime folder.
- Bad: another program cannot connect to a socket with a long path unless it knows this way.

## Status

Accepted
