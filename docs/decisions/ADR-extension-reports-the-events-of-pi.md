# An extension reports the events of Pi

## Context and Problem Statement

The program ships a profile for Pi. Pi calls no command at an event. It loads extensions in TypeScript, which take the events in its own process.

## Considered Options

- ship a small extension as the text of the settings — chosen.
- ship no events for Pi — rejected: the state of a session then stays unknown, and no message arrives.
- take each message with a command — rejected: the documentation shows no command that reaches a running session.

## Decision Outcome

Chosen option: ship a small extension — it starts `agents-army event` for each event, and gives the answer back to Pi. A failure of the command changes nothing in Pi.

The facts come from the documentation of Pi 1.11.0, read on 2026-12-28: `extensions.md`, `session-format.md`, `message-types.md`, `sessions.md`, `skills.md`, and `pi --help`. The registry data of the package `@earendil-works/pi-coding-agent` 1.12.0 names its program `dist/bundle/cli.js`.

The form of each option comes from `dist/cli/args.js` of the package 1.12.0. `--name`, `--append-system-prompt`, and `--session` take the value only as the next argument. After `--`, each word is a message, but a word that starts with `@` is a file.

The extension writes its own text for an event, so the names in `fields` come from the extension and not from Pi.

Enforced by `agents:gap-is-stated` and `agents:profile-adds-an-agent`.

## Consequences

- Good: Pi gets every event that the program knows, and its conversations are readable.
- Bad: a change of the extension interface of Pi can break the text. Pi asks for no permission by itself, so this kind of wait is in `cannot`.
- Bad: Pi reads a message that starts with `@` as the name of a file, also after `--`. No message that the program writes starts so.

## Status

Accepted
