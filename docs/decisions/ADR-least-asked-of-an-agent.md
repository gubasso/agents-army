# Ask of an agent only what the program needs

## Context and Problem Statement

The program starts coding agents of several vendors, and each one has its own settings for the model, the permissions, the files, and the network. Codex runs each command in a sandbox whose default closes the way to the service of the program, so some setting is needed there. How much should the program ask of an agent, and for which purpose?

## Considered Options

- `The least that the program needs` — chosen.
- `Full recipes that also protect files and logins` — rejected: they are long, they replace choices of the user, and they promise a protection that each new version of an agent can break.
- `No word on the settings of an agent` — rejected: with the default sandbox of Codex, no command of a soldier reaches the service, and the user would have to find the cause alone.

## Decision Outcome

Chosen option: `The least that the program needs` — the user knows best how an agent has to work, and a short list of needs can be tested and kept true.

Each need stands in a list with its reason. Everything else of an agent stays as the user configured it. The program protects its own state, messages, and sockets. Protection of files, logins, and the network belongs to the agent, or to a jail that the user chooses.

Enforced by `program:agent-stays-as-configured`.

## Consequences

- Good: a new agent needs only a short profile, and an own configuration of the user keeps its meaning.
- Good: the setup and the checks stay short, and each check has a reason.
- Bad: a user with no jail has less protection. The setting for Codex opens the network and the sockets of the user to each command of the agent, and the program says so in one warning and offers no recipe against it.
- Bad: with no own permission profile, the smallest setting for Codex replaces the user's mode, and a commit needs full access.

## Status

Accepted
