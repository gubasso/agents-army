# The command line names a running agent

## Context and Problem Statement

A running process must lead to its agent profile. Several agents run in an interpreter or are a file with a version as its name, and two profiles can have the same program.

## Considered Options

- compare the program and its script in the command line with `process` of each profile — chosen.
- compare only the name of the process — rejected: an agent in Node.js has the name `node`.
- read the environment of the process — rejected: only some agents set a variable of their own.

## Decision Outcome

Chosen option: compare the command line with `process` — an entry with a `/` is a pattern for the whole path, and another entry is the name of a file. For an interpreter, the program knows which options take a value and which ones take the place of a script, such as `-c` of a shell and `-m` of Python. Where several profiles match, the one whose files hold the conversation wins. After it comes the default agent, and then the first name of the alphabet.

Enforced by `agents:profile-adds-an-agent`.

## Consequences

- Good: one process always leads to one profile, also with two profiles for the same program.
- Bad: each interpreter needs a list of its options, and an unknown option with a value in the next word hides the script. A script with a general name, such as `main.js`, stays unknown, unless its program sets the title of its process.

## Status

Accepted
