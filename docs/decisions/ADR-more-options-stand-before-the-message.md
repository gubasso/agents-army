# More options stand before the message

## Context and Problem Statement

The user can pin more options for the agent of a rank. A profile gives the whole command of the agent, and its message can follow a `--` that ends the options. Without that `--`, an option with several values, such as `--add-dir` of Claude Code, takes the message too.

## Considered Options

- put them before the last option of the profile that ends them — chosen.
- put them directly before the message — rejected: without a `--`, such an option takes the message, and the soldier has no order.
- add a `--` before the message — rejected: the documentation of Claude Code and Codex does not show one.
- put them at the end — rejected: after a `--`, an option is a part of the message.
- put them directly after the program — rejected: `codex resume` and a wrapper with its own `--` need their first words in place.
- add a word for them to the profile — rejected: the contract states the words of a profile.

## Decision Outcome

Chosen option: put them before the last option of the profile that ends them — it is the `--` directly before the message, or else the last option of the form `--option=value`. The words of a wrapper up to its own `--` stay first. A command without a message gets the options at its end. If a profile has neither form, the opening ends with 78 and names the key. The options are no templates, so a word in braces stays as it is.

Enforced by `soldiers:brief-is-the-first-message`, `config:highest-level-wins` and `service:values-stay-values`.

## Consequences

- Good: no option of the user takes the message, and no shipped profile needs a change.
- Bad: a profile of the user with neither form takes no more options.

## Status

Accepted
