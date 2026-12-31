# A private file starts a tab

## Context and Problem Statement

A terminal profile starts a command with exactly the environment that `open` gets. kitty adds the variables of its own process to each program, and it takes other variables only as arguments.

## Considered Options

- write the command and its environment to a private file, which a small helper in the tab reads, removes, and follows — chosen.
- give each variable to `launch` — rejected: the variables of kitty stay, and `launch` gives some words such as `@selection` a meaning of their own.
- start `env -i` with each variable — rejected: every user of the computer can read the arguments of a process.

## Decision Outcome

Chosen option: a private file — the file stands below `XDG_RUNTIME_DIR`, only the user can read it, and the helper is this program. The helper becomes the program of the tab, so the tab holds one process. It keeps only the variables that describe the terminal: `TERM`, `COLORTERM`, `TERMINFO`, `WINDOWID`, and each name that starts with `KITTY_`.

The facts come from the page `launch` of the documentation of kitty 0.51.1, read on 2026-12-28.

Enforced by `places:profile-adds-a-terminal`.

## Consequences

- Good: a secret in the environment reaches no command line, and no name of a soldier or a folder reaches a shell.
- Bad: if the computer stops between the file and the start, the file stays until the user logs out.

## Status

Superseded by [One file for each start of a tab](ADR-one-file-for-each-start-of-a-tab.md).
