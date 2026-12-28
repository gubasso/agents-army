# The profile of Claude Code comes from its documentation

## Context and Problem Statement

The program ships a profile for Claude Code. A wrong fact in it can lose a message or stop the agent.

## Considered Options

- take each fact from the public documentation, and name each gap in `cannot` — chosen.
- try the behavior with a real session — rejected: it shows one version once, and it costs money.

## Decision Outcome

Chosen option: the public documentation at `code.claude.com/docs/en/`, read on 2026-12-28, with version 2.1.358.

- `cli-reference`: `--name`, `--append-system-prompt`, `--resume`, and the message as the last word.
- `claude --help` and the error texts of 2.1.358: `--name`, `--append-system-prompt`, `--resume`, and `--settings` take a value after `=`. An unknown option stops the program.
- `hooks`: the events, their fields, and the answers. `Interrupt` exists since 2.1.335, so this is the lowest version.
- `settings` and `settings-reference`: the settings file, `--settings`, and `preferredNotifChannel`.
- `sessions`: the file of a conversation. The page calls its entries internal, so each field for them is in `cannot`.
- `tools-reference` and `skills`: the names of the tools, and the folder of the skills.
- `agent-sdk/typescript`: the field `notebook_path` of `NotebookEdit`.

The registry data of the package `@anthropic-ai/claude-code` 2.1.358 names the program `bin/claude.exe`. It gives the second name in `process`.

Enforced by `agents:gap-is-stated`.

## Consequences

- Good: each fact has a source that a person can read again.
- Bad: the documentation does not show a `--` before the message, so the profile has none.

## Status

Accepted
