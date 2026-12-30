# A login shell gives the environment of a session

## Context and Problem Statement

A session must get the environment of a new login shell of the user. Each shell has its own files for the login, and these files can print text, wait, or fail.

## Considered Options

- start the login shell and read `/proc/self/environ` of a program that it starts — chosen.
- read the environment of the service manager — rejected: it does not hold what the files of the login shell set.
- run `env` in the shell — rejected: a value with a line break looks like two variables.

## Decision Outcome

Chosen option: start `$SHELL -l -c` with a few variables of a login, and read `/proc/self/environ` — the kernel ends each variable with a zero byte, so no value can be mistaken for another one. A fixed line stands before the variables, and all text before that line is dropped. The text of the command is fixed, so no value reaches the shell as text. The shell has 20 seconds.

The variables of the desktop, such as `DISPLAY`, come from the environment of the service, because a login shell does not know them.

Enforced by `sessions:environment-is-clean`.

## Consequences

- Good: each shell works, and nothing of the caller reaches the session.
- Bad: each opening waits for the files of the login shell. A service without the variables of the desktop gives none to its sessions.

## Status

Accepted
