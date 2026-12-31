# The service asks a waiting agent for its state

## Context and Problem Statement

Some agents send no event when the user leaves a prompt. The item of that soldier then stays on the dashboard. A command of the agent can tell its state, and each call starts a program.

## Considered Options

- ask only while an item of the soldier is open, with a pause of 5 seconds — chosen.
- ask each soldier all the time — rejected: each question starts a program, also where nothing waits.
- end the item after a fixed time — rejected: the user then misses a prompt that is still open.

## Decision Outcome

Chosen option: ask only while an item of the soldier is open, with a pause of 5 seconds — the longest answer takes 5 seconds, so an item goes away within 20 seconds after its prompt.

An agent can write its state later than it sends its event. The first question therefore comes 5 seconds after the last event. An answer counts only for the wait that the question was about. If the agent sent another event since then, the service drops the answer.

The question needs the environment of the login shell, which can take longer than the answer. The service therefore starts the shell at the first wait and keeps the result for the next questions. After a question that fails, it starts the shell again, because the user can change its files.

An error, a late answer, and an answer in another form change nothing. The value of `status.live` must have the type of the value in the answer. The text `"1"` and the number `1` are therefore two values.

Enforced by `agents:stuck-soldier-is-noticed`.

## Consequences

- Good: a soldier that waits for nothing costs no program.
- Good: an agent without this command works as before.
- Bad: an item can stay for some seconds after the user answered in the tab.
- Bad: with a login shell of more than 15 seconds, the first question can come too late.

## Status

Accepted
