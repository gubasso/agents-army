# The agents run on without the service

## Context and Problem Statement

systemd starts the service again after a failure. The program must do that within five seconds, and the sessions of the agents must run on. The service starts terminals and commands, so an agent can be in the control group of the unit.

## Considered Options

- `KillMode=process` with `Restart=always` — chosen.
- `KillMode=control-group`, the default — rejected: systemd then ends each process of the unit, the terminals and the agents too.
- a unit of its own for each terminal — rejected: a terminal of the user can open the window itself, and then the program starts no process to put into a unit.

## Decision Outcome

Chosen option: systemd ends only the main process. The unit waits one second before a new start. `StartLimitIntervalSec=0` turns off the limit of the starts, because a service that fails often must still start again. These facts come from the pages `systemd.kill`, `systemd.service`, and `systemd.unit` of systemd 262.

Enforced by `service:failure-loses-nothing`.

## Consequences

- Good: no failure and no restart of the service ends an agent.
- Bad: a child that hangs stays after a stop of the service.

## Status

Accepted
