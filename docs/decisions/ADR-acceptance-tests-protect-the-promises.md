# Acceptance tests protect the promises of the program

## Context and Problem Statement

People and coding agents change the code of the program often, and the specs say what must stay true through each change. A test has to fail when a promise breaks, and to stay green when only the code behind the promise changes. Which tests carry that duty?

## Considered Options

- `Acceptance tests of the finished program, one for each rule` — chosen.
- `Unit tests alone` — rejected: they call the functions inside, so a refactoring breaks them with no broken promise, and none of them shows that a command works as a whole.
- `A stored copy of each output` — rejected: every new word fails the test, a quick update of the copy hides a real fault, and a copy does not say which part of the output is the promise.
- `A stored copy of a large output that has to stay the same` — chosen as the exception, where an acceptance test cannot judge the output well.

## Decision Outcome

Chosen option: `Acceptance tests of the finished program, one for each rule` — such a test sees what the user sees, and its failure names the rule that broke.

Unit tests stay beside them for the many cases of one function. They run fast, and they find the place of a fault.

Enforced by `spec-to-code:an-acceptance-test-proves-a-rule` and `tests:snapshot-only-for-a-large-output`.

## Consequences

- Good: the code can change its structure, and the same tests still judge it.
- Good: a rule can have its test before its code, so the open work is visible.
- Good: an assertion names the words that count, so a better text around them breaks nothing.
- Bad: each test starts processes, so these tests are slow and run only at the push stage.
- Bad: the host around the program needs stand-ins, and each stand-in needs its own proof.
- Bad: a change of the look of an output passes when no rule names it.

## Status

Accepted
