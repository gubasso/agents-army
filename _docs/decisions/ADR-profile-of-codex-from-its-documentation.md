# The profile of Codex comes from its documentation

## Context and Problem Statement

The program ships a profile for Codex. A wrong fact in it can lose a message or stop the agent.

## Considered Options

- take each fact from the public documentation, and name each gap in `cannot` — chosen.
- try the behavior with a real session — rejected: it shows one version once, and it costs money.

## Decision Outcome

Chosen option: the public documentation at `developers.openai.com/codex/`, read on 2026-12-28, and the help text of `codex-cli` 0.167.0.

- `cli/reference` and the help text: `resume`, `queue --thread --message`, and `--config`.
- `codex --help`, `codex resume --help`, `codex queue --help`, and the error texts of 0.167.0: `--config`, `--thread`, and `--message` take a value after `=`. `--config` also stands after the id of `resume`. An unknown option stops the program.
- `hooks`: the events, their fields, the answers, and `hooks.json`. The user must trust each hook in `/hooks`.
- `config-reference` and `config-advanced`: `developer_instructions` and `tui.notifications`.
- `environment-variables`: `CODEX_HOME`, below which the conversations stand.
- `skills`: the folder of the skills.

The registry data of the package `@openai/codex` 0.180.0 names the program `bin/codex.js`. It gives the second name in `process`.

Enforced by `agents:gap-is-stated`.

## Consequences

- Good: `codex queue` reaches an idle session, so no message waits for the next event.
- Bad: the documentation states no form of the entries of a conversation, and no tool with one path for an edit. Both are in `cannot`.

## Status

Accepted
