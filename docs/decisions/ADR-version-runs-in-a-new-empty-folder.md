# The command of a version runs in a new empty folder

## Context and Problem Statement

The check of an agent runs its command to learn the version. A tool around the agent can take the folders of a soldier, and a check has no soldier. The tool can stop where a folder is missing, or open more than the check needs.

## Considered Options

- make one temporary folder with the crate `tempfile`, and use it for each folder — chosen.
- use the folder of the caller — rejected: the tool then opens the files of a project for a question about a version.
- use a fixed folder of the program — rejected: two checks at the same time share it, and an old file can stay there.
- make the folder with the standard library — rejected: a safe name, the rights, and the removal are then own code.

## Decision Outcome

Chosen option: make one temporary folder with the crate `tempfile`, and use it for each folder — the words `{dir}`, `{socket_dir}`, and `{scratch}` name it, the command runs there, and the variables of the socket folder and of the scratch folder name it too. The folder goes away after the check.

Enforced by `agents:command-comes-only-from-the-list` and `doctor:doctor-runs-on-a-broken-host`.

## Consequences

- Good: a check gives a tool the same words and variables as a soldier, and opens no file of the user.
- Bad: the check fails where nobody can write a temporary folder, and then it names this cause.

## Status

Accepted
