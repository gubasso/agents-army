# A record of another form counts as damaged

## Context and Problem Statement

The record of a soldier changes its form with the program. Earlier records had no profile, no order, and no rules, or a name in a wider form. No release of the program exists yet, so no user has such a record.

## Considered Options

- read only the present form, and count each other record as damaged — chosen.
- give each missing part a default — rejected: the program then works with a guess, and each command has one more case that no test of a real record covers.
- write each earlier record in the present form at the start of the service — deferred: revisit if a release changes the form of a record.

## Decision Outcome

Chosen option: read only the present form — one form has one meaning, and a damaged record stops only its own soldier. A part that can be missing in the present form, such as the process of the agent, stays optional.

This replaces what two earlier records say about a record with a missing part: in `ADR-record-keeps-what-an-agent-got`, that `whoami` gives the order `null` with a warning, and that `whoami --rules` fails, and in `ADR-soldier-keeps-the-profile-of-its-agent`, that the id counts as the name of the profile. The rest of both records holds.

Enforced by `service:damaged-file-stops-only-itself`.

## Consequences

- Good: `whoami` always knows the order and the rules of a soldier.
- Bad: after an update between two versions without a release, an open soldier leaves the list, and its agent counts as one that the user started by hand.

## Status

Accepted
