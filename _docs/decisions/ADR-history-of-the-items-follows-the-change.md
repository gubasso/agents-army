# The history of the items follows the change

## Context and Problem Statement

The program keeps each version of the file of an item in a git repository, `items/`. git needs some processes and can fail. A crash between the file and the commit must leave nothing half written, and the user can have a hook, a signature, or a file monitor in the configuration of git.

## Considered Options

- write the file and a record of its version in one change, and let git take the version later — chosen.
- commit before the command answers — rejected: each question waits for git, and a git that fails stops the questions.
- compare the files with git after a start — rejected: two versions before a crash become one, and the author is not known.

## Decision Outcome

Chosen option: one change holds the question, its file, and the version with its author and its time in `item-versions/`. The service gives each version to git in this order, and then removes the record. After a crash, the next start goes on. A version that git has already changes nothing.

The content comes from the record and not from the file, because the file can have a later one. The author is the name of who changed the item, with no e-mail address. git reads no configuration of the user or of the host, and starts no hook, no file monitor, no signature, and no editor. At the start, the service removes the locks of a git that a crash stopped. Before the first version after a start or a failure, it runs `git init` again, because a crash can leave a part of a repository and git changes no version there.

If the host has no `git`, `agents-army ask` fails and names it.

Enforced by `inbox:history-is-kept`.

## Consequences

- Good: no caller waits for git.
- Bad: for a short time, the history has fewer versions than the item.

## Status

Accepted
