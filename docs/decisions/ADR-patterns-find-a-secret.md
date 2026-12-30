# Patterns of known tokens find a secret

## Context and Problem Statement

The program must treat a token, a key, or a password in the configuration as a mistake. A text does not say what it is, so the program needs a way to recognize it.

## Considered Options

- a fixed list of the forms of known tokens and of named passwords, with the crate `regex` — chosen.
- measure how random a text is — rejected: the hash of a commit or an id in an argument stops the program for no reason.
- start a scanner such as gitleaks — rejected: the host then needs one more tool for each load.

## Decision Outcome

Chosen option: a fixed list of the forms of known tokens and of named passwords, with the crate `regex` — a match is nearly always a real secret, and the message can name its key and its line. The crate reads a text in linear time, so no value stops the service.

Enforced by `config:secret-is-no-value`.

## Consequences

- Good: a normal value causes no false mistake, and an option such as `--no-password` takes no value.
- Bad: a token of an unknown service passes, until the list holds its form. An option that is unknown to the list and takes no value can stop the program.
- Bad: two more kinds of a secret still show. One is a separate word after an option that usually takes no value, such as `--require-password hunter2222`. The other is the value of an option with a short name, such as `--pass=…` and `--pw …`.

## Status

Accepted
