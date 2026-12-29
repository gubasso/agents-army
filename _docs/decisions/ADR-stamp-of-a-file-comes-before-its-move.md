# The stamp of a file is the last look before its move

## Context and Problem Statement

A person can save `tasks.yaml` in an editor while a command changes it. The command reads the file, checks the change, and writes its new files to the disk, which takes a while. It must lose no save.

## Considered Options

- a look at the text and then at the stamp of the file, right before its move — chosen.
- a look before the change of the state begins — rejected: the wait for the disk comes after it.
- a swap of the two files, with a look at the old one after it — rejected: a crash between the swap and the look leaves a wrong file in place.
- a lock — rejected: no editor takes part in it.

## Decision Outcome

Chosen option: the look at the text and the stamp. The stamp holds the device, the number, the size, and the time of the last change. The program takes it before and after the read of the text. The move is the next system call.

Where the file changed, the command begins again from the new text. After five tries, it ends with an error.

The journal holds the new text of such a file. A step back replaces the file only where it still has this text, so a crash loses no save of a person either.

Enforced by `tasks:writes-are-checked-first` and `service:failure-loses-nothing`.

## Consequences

- Good: the task file, the history, and a new question land together or not at all.
- Bad: a save between the last look and the move, two system calls in a row, is still lost.
- Bad: an editor that writes in place during the move loses its later text.
- Bad: an editor that read the file before a command changed it can write its old text over the change.
- Bad: after a save behind the move and then a crash, the text of the person stays, and the other files go back.

## Status

Accepted
