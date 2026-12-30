# Messages of EWMH move a window

## Context and Problem Statement

The shipped profile `dwm` must name the desktops, move a window, and show a window. dwm has no command for this from the outside.

## Considered Options

- send the messages of Extended Window Manager Hints (EWMH), a standard for window managers, with the crate `x11rb` — chosen.
- start `wmctrl` or `xdotool` — rejected: each one is one more program that the user must install.
- type the keys of dwm — rejected: each user can have other keys, and a key moves the window with the focus.

## Decision Outcome

Chosen option: the messages of EWMH — `_NET_WM_DESKTOP` moves a window, and `_NET_ACTIVE_WINDOW` shows one. The window manager can ignore a message, so the adapter reads the property for two seconds. If it does not change, the action fails.

The facts come from the EWMH specification 1.5, `wm-spec/latest-single`, and from the page of the patch `ewmhtags` for dwm, both read on 2026-12-28. The specification says that a window on every desktop has the number 0xFFFFFFFF, and that a desktop can have no name. Such a desktop gets its number, counted from 1.

dwm gives the focus to each new window. So the kitty adapter reads the active window before it opens one, and sends `_NET_ACTIVE_WINDOW` for it afterwards.

Enforced by `places:desktop-by-the-first-match`.

## Consequences

- Good: the adapter works with each window manager that supports both messages, and it needs no other program.
- Bad: a dwm without a patch for these messages cannot place a window, and the action says so.

## Status

Accepted
