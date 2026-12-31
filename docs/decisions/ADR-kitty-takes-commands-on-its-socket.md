# kitty takes commands on its socket

## Context and Problem Statement

The shipped profile `kitty` must list, open, show, and close tabs. The background service runs in no terminal, and several kitty processes can run on one desktop.

## Considered Options

- write the JSON messages of the remote control to the socket of each kitty process — chosen.
- start `kitty @` for each command — rejected: it needs the address of the socket too, and one opening would start several programs.
- write a file for a new kitty process at each opening — rejected: no tab can join a window that exists.

## Decision Outcome

Chosen option: write to the socket — the adapter finds each kitty process of the user on the same `DISPLAY` or `WAYLAND_DISPLAY`. It takes the address of its sockets from `/proc`, so no variable must name it.

The facts come from the documentation of kitty 0.51.1, read on 2026-12-28: `rc_protocol` for the form of a message and `ls`, `launch`, `action`, `get-text`, and `send-text`, `remote-control` for the socket, and `conf` for `allow_remote_control` and `listen_on`.

A trial with version 0.51.1 showed three facts that the pages do not state. `keep_focus` keeps the active tab only in the window with the focus. `move_tab_forward` ignores `match_window`. A new tab stands only next to the active one. So the adapter shows the tab at the place with `goto_tab`, opens the new tab before it, and shows the former tab again.

A new session goes to the kitty process around the adapter, which `KITTY_PID` names, or else to the oldest one.

Enforced by `places:profile-adds-a-terminal`.

## Consequences

- Good: a kitty of the user works with two lines in `kitty.conf`, and no tab of the user moves.
- Bad: another tab of the same window is visible for a moment when a tab opens between two others.

## Status

Accepted
