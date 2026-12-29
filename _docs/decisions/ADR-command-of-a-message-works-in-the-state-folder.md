# The command of a message works in the state folder

## Context and Problem Statement

The profile of an agent can name a command that gives a message to a running conversation. The service runs it with no caller, so no folder and no environment comes with the call. Many agents read a configuration from the folder where they start, and a project can put code there.

## Considered Options

- run it in the state folder of the program — chosen.
- run it in the folder of the session — rejected: the agent then reads the files of a project, and the service must start nothing that a project names.
- run it in the home folder — rejected: an agent can take the home folder for a project of its own.

## Decision Outcome

Chosen option: the state folder, which only the service writes. The command gets the environment of a login shell, as the start of a session does, without the marks of a wrapper. It also gets the socket of the receiver in `AGENTS_ARMY_SOCKET`, so the program does not list it as an agent that the user started.

The message is one argument, and no shell reads it. Its stdin is empty. After 20 seconds, the program ends the command with each process that it started.

Linux gives a program at most 131,071 bytes in one argument. A longer message waits for the next event that can carry it, or until the session runs `agents-army message list`. The sender learns that.

Enforced by `messages:message-arrives-once`.

## Consequences

- Good: no file of a project changes what the command does.
- Bad: an agent that finds a conversation only from its folder needs `{dir}` in its command.

## Status

Accepted
