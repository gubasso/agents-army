# Open folders lead to the file of a conversation

## Context and Problem Statement

The service reads the files of a conversation with the access of the user, and a session can write in their folders. A link there can lead the service to a file that is closed for the session.

## Considered Options

- open each folder from the one above it, and follow no link — chosen.
- resolve the whole path, and compare it with the folder — rejected: the session can put a link there between the comparison and the read.
- open the path with `openat2` — rejected: a filter for system calls can refuse it, and each `*` needs a list of the folder first.

## Decision Outcome

Chosen option: open each folder from the one above it, and follow no link — the walk starts at the folder that `conversation.files` names before its first `*` or `{conversation}`. This folder can be a link, because the user chose it. The read and the time of the last change come from the open file.

Enforced by `service:file-is-read-as-the-caller`.

## Consequences

- Good: a change during the search cannot lead to another file.
- Bad: a user who links a folder below the start of the path loses what the program reads there.

## Status

Accepted
