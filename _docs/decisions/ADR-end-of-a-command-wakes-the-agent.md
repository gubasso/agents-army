# The end of a command wakes the agent

## Context and Problem Statement

A message must start a turn of an idle agent, and the unsent text of its input line must stay. Claude Code and Pi take a message only with the answer to an event, and an idle agent sends none.

## Considered Options

- let the settings of the agent start `agents-army message wait` in the background, whose end starts a turn — chosen.
- type the message into the terminal — rejected: the user can have unsent text there, and neither profile can read it.
- start a second process of the agent on the same conversation — rejected: the user looks at the first process, and the turn runs in the second one.

## Decision Outcome

Chosen option: the background command. Each fact comes from public documentation, read on 2026-12-28:

- Claude Code 2.1.358, `code.claude.com/docs/en/hooks.md`: a hook with `asyncRewake` runs in the background. When it ends with 2, it wakes an idle session, and the agent gets its stdout if its stderr is empty. The field `timeout` still ends such a hook, with 600 seconds as the default. The shipped value is 2,000,000 seconds, about 23 days. The hook does not run after an interrupt.
- Pi 1.12.0, `docs/extensions.md` of the package `@earendil-works/pi-coding-agent`: `sendMessage` with `triggerTurn` starts a turn of an idle agent. The page tells an extension to start a background process at `session_start` and to end it at `session_shutdown`. Later calls fail.
- Codex, `learn.chatgpt.com/docs/hooks`: the end of a background hook starts no turn. `codex queue` reaches an idle session, so the profile `codex` keeps the way `command`. The profile `codex-session` states the gap.

The documentation of Claude Code names no first version of `asyncRewake`, so `version.lowest` stays as it is.

Enforced by `messages:idle-session-wakes-up`.

## Consequences

- Good: no key reaches the terminal, and the user keeps the unsent text.
- Bad: after an interrupt or an error of Claude Code, a message waits for the next event.
- Bad: each idle session has one more process, which sleeps.

## Status

Accepted
