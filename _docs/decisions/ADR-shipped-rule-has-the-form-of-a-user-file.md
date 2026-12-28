# A shipped rule has the form of a rule file of the user

## Context and Problem Statement

The program ships its rules, and the user changes each one with a file. The shipped texts need a form in the repository, and the program must find them on a host that holds only the binary.

## Considered Options

- one TOML file for each rule, in the form of the user, built into the program — chosen.
- the texts as constants in the code — rejected: a change of a text is then a change of code, and nobody can copy one as a start for a file.
- files beside the program — rejected: a missing or old file leaves a session with no rules.

## Decision Outcome

Chosen option: one TOML file for each rule, built into the program — the user reads and copies the same form that they write.

Enforced by `rules:shipped-set-is-complete` and `rules:user-changes-any-rule`.

## Consequences

- Good: one reader serves both kinds of files, and a rule of a later version arrives with the program.
- Bad: a list in the code names each file again, because its order is the order for a session.

## Status

Accepted
