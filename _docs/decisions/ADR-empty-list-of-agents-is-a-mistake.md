# An empty list of agents is a mistake

## Context and Problem Statement

A list of the user replaces the default one. With `list = []`, no agent is left, and the default agent is the first entry of the list.

## Considered Options

- name it as a mistake with its line — chosen.
- use the default list — rejected: the program then starts an agent that the user took out.
- accept it, and refuse each opening — rejected: the cause then shows late, and far from its line.

## Decision Outcome

Chosen option: name it as a mistake with its line — each opening ends with 78, as with each other mistake of the list.

Enforced by `config:mistake-is-found-before-the-start` and `agents:command-comes-only-from-the-list`.

## Consequences

- Good: the default agent always exists where the configuration is right.
- Bad: a user who wants no agent at all must stop the service instead.

## Status

Accepted
