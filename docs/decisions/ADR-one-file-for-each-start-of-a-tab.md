# One file for each start of a tab

## Context and Problem Statement

The request to a terminal held the arguments of the agent. With kitty, a private file carried the start of a tab, and the command that takes it deleted each file that its path named. A session can call this command.

## Considered Options

- the service writes one file for the tab of a session, with each terminal, and the command in the tab takes only a prepared file — chosen.
- keep the file for kitty only — rejected: each other terminal still gets the arguments.
- let the tab ask the service — rejected: a first tab belongs to no session.
- lock the file while a tab reads it — rejected: the removal of a name works for one caller, so it already picks the winner.

## Decision Outcome

Chosen option: one file for each start — the tab runs `agents-army adapter start <file>`. The file holds its own name. The command looks before it opens anything: the folder has to be the one of the starts, and the file has to be a plain one with one name. The name in it has to be its own. Then only the caller whose removal of the file worked goes on. So a copy, a link, and each other file stay as they are.

The agent also gets each variable of the tab that the file does not name, because a terminal adds what describes it. kitty starts a program with its own environment, so its adapter adds `--in-kitty`. Then only the names of the earlier decision come from the tab.

Enforced by `service:session-has-a-fixed-list`, `service:state-is-private`, and `sessions:environment-is-clean`.

## Consequences

- Good: a call with a wrong path changes nothing, so the command is safe for each caller.
- Bad: while a file waits, a process of the user can take the start. The opening then fails.

## Status

Accepted
