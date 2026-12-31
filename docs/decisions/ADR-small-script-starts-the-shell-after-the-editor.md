# A small script starts the shell after the editor

## Context and Problem Statement

The first tab of a session shows the editor of the user. When the editor ends, a shell takes its place. A terminal profile starts one command for each part of a tab, and closes the part when that command ends.

## Considered Options

- `/bin/sh` with a fixed script, which gets the editor and the shell as arguments — chosen.
- a command of `agents-army` that waits for the editor — rejected: the program would run beside each editor for hours, only to wait.
- one text for the shell, with the editor in it — rejected: a sign in the path of the editor would then act as code.
- an option of the terminal that keeps the part open — rejected: each terminal profile would need its own one, and it shows no shell.

## Decision Outcome

Chosen option: `/bin/sh` with a fixed script — each POSIX system has it, and the script reads the editor only as arguments. After the editor, the script becomes the shell, so nothing else stays.

The editor is only `EDITOR` of the login shell. Where it is not set, the shell alone starts, and the opening prints a warning. This replaces the choice of `VISUAL` and `vi` in `ADR-shlex-splits-the-commands-of-the-first-tab`, whose other parts still hold.

Ctrl-C reaches each program in the part of the tab. The script takes the signal and does nothing, so that an editor which ends by Ctrl-C still gives its place to the shell.

Enforced by `places:first-tab-is-the-users`.

## Consequences

- Good: it works in each terminal with no change of its profile.
- Bad: the list of the processes shows `/bin/sh` above the editor.

## Status

Accepted
