# The command line names a running agent

## Context and Problem Statement

A running process must lead to its agent profile. Several agents run in an interpreter or are a file with a version as its name, and two profiles can have the same program.

## Considered Options

- compare the program and its script in the command line with `process` of each profile — chosen.
- compare only the name of the process — rejected: an agent in Node.js has the name `node`.
- read the environment of the process — rejected: only some agents set a variable of their own.

## Decision Outcome

Chosen option: compare the command line with `process` — an entry with a `/` is a pattern for the whole path, and another entry is the name of a file. For an interpreter, the program knows which options take a value and which ones take the place of a script, such as `-c` of a shell and `-m` of Python. Where several profiles match, only those whose files hold the conversation count, or all of them where none does. Among these, the default agent wins, and then the first name of the alphabet.

The options come from the help of each interpreter, and a trial of each option with a value and a script behind it, on 2026-12-28: bash 5.3.20, dash 0.5.13.6, zsh 5.9, ksh 2020.0.0, fish 4.8.1, Python 3.13.18, Node.js 26.15.1, bun 1.4.5, deno 2.9.8, perl 5.44.0, and Ruby 4.0.10. An option of bun or deno that takes its value only after `=` has no entry.

Enforced by `agents:profile-adds-an-agent`.

## Consequences

- Good: one process always leads to one profile, also with two profiles for the same program.
- Bad: each interpreter needs a list of its options, and an unknown option with a value in the next word hides the script. A script with a general name, such as `main.js`, stays unknown, unless its program sets the title of its process.

## Status

Accepted
