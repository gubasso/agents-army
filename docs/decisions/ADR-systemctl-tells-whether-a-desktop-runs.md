# systemctl tells whether a desktop runs

## Context and Problem Statement

`doctor service` names a missing notification service as a problem only where the systemd of the user holds `DISPLAY` or `WAYLAND_DISPLAY`. The program must read these variables from systemd.

## Considered Options

- `systemctl --user show-environment` — chosen.
- the D-Bus interface of systemd — rejected: where the session bus does not answer, it needs a second connection with its own mistakes.
- the environment of the service itself — rejected: it holds the values of the moment of its start, and a desktop can start later.

## Decision Outcome

Chosen option: `systemctl`, which the program needs for its setup already. The program asks it only where no service shows a notification. A variable with an empty value counts as not held.

The program keeps only whether one of the two names is held, and no value. The looks at the host have a request of their own, because a slow host is no broken service. The answer tells what each look found and judges nothing. `doctor` turns that into a result, also for a look of its own where the service gives no answer.

Enforced by `doctor:category-runs-alone`.

## Consequences

- Good: a desktop that starts after the service counts at once.
- Good: a host with no desktop gets no problem that nobody can solve.
- Bad: `doctor` waits up to 10 seconds for a `systemctl` that hangs.

## Status

Accepted
