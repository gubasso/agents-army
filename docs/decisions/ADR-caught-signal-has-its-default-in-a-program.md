# A caught signal has its default in a program

## Context and Problem Statement

A process inherits each signal that its parent ignores. If somebody starts the service with an ignored signal, each program of the service ignores it too. Such a program does not end when the user asks it to.

## Considered Options

- catch each ignored signal at the start of the service — chosen.
- set each signal between the fork and the start of the program — rejected: this needs `unsafe`, which the crate forbids.
- start each program through a helper — rejected: a shell cannot restore a signal that it already ignores at its start.

## Decision Outcome

Chosen option: catch each ignored signal at the start of the service — the kernel gives a caught signal its default action when a process starts another program. The service reads the ignored signals from `/proc/self/status`, and its handler does nothing.

The library that catches the signals refuses SIGILL, SIGFPE, and SIGSEGV, because they tell a fault of the program itself. SIGKILL and SIGSTOP can never be ignored. The standard library already restores SIGPIPE.

Enforced by `scripts:script-environment-is-stated`.

## Consequences

- Good: each program starts with the default actions, and the code has no `unsafe`.
- Bad: an ignored SIGILL, SIGFPE, or SIGSEGV stays ignored in the programs.

## Status

Accepted
