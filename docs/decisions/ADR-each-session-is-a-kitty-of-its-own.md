# Each session is a kitty of its own

## Context and Problem Statement

One kitty process can hold several windows, and its end closes all of them. The service also needs a session when no kitty runs yet, and a way to find each session again.

## Considered Options

- one kitty process for each session, with a socket in the folder `$XDG_RUNTIME_DIR/kitty/` — chosen.
- a new session in a kitty that runs — rejected: the end of that kitty ends the session too, and with no kitty nothing opens.
- a search for the sockets of each kitty in `/proc` — rejected: it reads the environment of processes.

## Decision Outcome

Chosen option: one process for each session. The adapter starts kitty with `--listen-on` and `allow_remote_control=socket-only`, waits for the first `ls`, and then sets the title and the name of the soldier. It asks each socket in the folder. This replaces the search and the place of a new session in `ADR-kitty-takes-commands-on-its-socket`. The messages and the order of the tabs stay as that record says.

The name of a socket stands in each id of a session and of a tab, because no other kitty in the folder has it. The time of the socket file gives the order. A socket that refuses a caller has no program, and one that gives no answer makes the list incomplete.

The facts come from `kitty --help` of version 0.51.1 and from the page `rc_protocol`, read on 2026-12-29. A trial with that version on a private X server showed that `close-window` with the last part ends the program, and that kitty ignores an address above the length limit of a socket.

Enforced by `places:any-terminal-works`.

## Consequences

- Good: the end of one session ends no other one, and no environment is read.
- Good: a kitty of the user counts too, when it listens in that folder.
- Bad: each session needs the memory of one more process.
- Bad: a kitty of the user that listens at another place is not in the list.

## Status

Accepted
