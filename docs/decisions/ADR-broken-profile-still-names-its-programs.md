# A broken profile still names its programs

## Context and Problem Statement

`process` of a profile tells which running program is an agent. A call from no known agent is a call of the user. If a mistake in the file takes the profile away, a running agent becomes the user and can answer a question for them.

## Considered Options

- count a readable `process`, and without one the last programs, the shipped ones, or the name of the profile — chosen.
- count only a profile with no mistake — rejected: one wrong letter gives an agent the rights of the user.
- refuse each call of the user while a profile is broken — rejected: one file then stops all work of the user.
- keep the last programs in the state folder — deferred: revisit if an agent with a broken profile outlives a restart of the service in practice.

## Decision Outcome

Chosen option: count a readable `process`, and without one the last programs, the shipped ones, or the name of the profile — it needs no new file, and it never gives an agent more rights.

A `process` is readable when the field has a right value, whatever else is wrong in the file, a mistake of the TOML form included. The last programs are those that the running service read. The service reads each profile at its start. The program counts them only to know an agent. Each other use of a broken profile stops with its mistakes, as before.

Enforced by `chain:caller-is-session-or-user`.

## Consequences

- Good: a running agent stays an agent while somebody edits its profile.
- Bad: a program that has only the name of a broken profile counts as an agent until the file is right.
- Bad: an agent counts as the user when the running service never read a right `process` of its profile, and its program is none of the shipped ones for that name and has another name than the profile.

## Status

Accepted
