# The end of a turn gives Claude Code no text

## Context and Problem Statement

Three hooks of Claude Code report the end of a turn: `Stop`, `StopFailure` after an error of the model, and `Interrupt` after the Esc of the user. All three run `agents-army event turn_ended`. A text in an answer that Claude Code ignores is lost, although it counts as delivered.

## Considered Options

- give no text at `turn_ended`, and let `agents-army message wait` bring it after `Stop` — chosen.
- give the text at each of the three hooks — rejected: Claude Code ignores the output of two of them.
- let a profile name the hooks that take a text — rejected: it needs a new key, and the waiting command brings the text anyway.

## Decision Outcome

Chosen option: no text at `turn_ended`, in both profiles of Claude Code. The event still changes the state of the soldier. The fact comes from `code.claude.com/docs/en/hooks.md`, read on 2026-12-28 for Claude Code 2.1.358: the output and the exit code of a hook for `StopFailure` and for `Interrupt` are ignored.

The page does not say that the end of a background command wakes the agent after `StopFailure`. The settings therefore start `agents-army message wait` only at `SessionStart` and at `Stop`.

Enforced by `messages:message-arrives-once`.

## Consequences

- Good: no text goes into an answer that Claude Code ignores.
- Bad: a text that came during a turn starts one more turn after `Stop`.
- Bad: after an error of the model, a message waits for the next event.

## Status

Accepted
