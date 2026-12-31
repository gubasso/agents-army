# shlex splits the commands of the first tab

## Context and Problem Statement

An entry of `places.first_tab` and the variables `VISUAL` and `EDITOR` hold a command as one text, such as `code --wait`. A terminal profile gets a list of words. An entry can also name a program that is missing.

## Considered Options

- split the text with the crate shlex 2.0.1, and find the program on the `PATH` of the login shell — chosen.
- start `sh -c` with the text — rejected: a `$` or a `;` in a value would run as a command, and the tab would show the shell as its main program.
- split at each space — rejected: a path with a space needs quotes.

## Decision Outcome

Chosen option: shlex — it follows the quotes of a POSIX shell and runs nothing, by [its documentation](https://docs.rs/shlex/2.0.1/shlex/). `editor` is `VISUAL`, else `EDITOR`, else `vi`. `shell` is `SHELL`, else `/bin/sh`. All variables come from the login shell.

A program that is missing leaves only its own place empty, and the command prints a warning. The soldier matters more than the tab beside it.

The same crate quotes the commands that the program prints for the user, such as `agents-army adopt`.

Enforced by `places:first-tab-is-the-users`.

## Consequences

- Good: no text of the configuration reaches a shell.
- Bad: a variable, a pipe, or `~` in an entry stays a plain text.

## Status

Accepted
