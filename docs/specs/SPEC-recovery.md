# Recovery Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`recovery:restart-is-detected` — The program notices a restart of the host](#recoveryrestart-is-detected--the-program-notices-a-restart-of-the-host)
  - [`recovery:user-starts-the-recovery` — Sessions come back when the user says so](#recoveryuser-starts-the-recovery--sessions-come-back-when-the-user-says-so)
  - [`recovery:superior-comes-first` — A superior comes back before its subordinates](#recoverysuperior-comes-first--a-superior-comes-back-before-its-subordinates)
  - [`recovery:owner-continues-from-the-handoff` — The owner continues from its handoff](#recoveryowner-continues-from-the-handoff--the-owner-continues-from-its-handoff)
  - [`recovery:superior-learns-only-its-part` — A superior learns only who comes back below it](#recoverysuperior-learns-only-its-part--a-superior-learns-only-who-comes-back-below-it)
  - [`recovery:running-owner-gets-a-message` — An owner that runs already gets a message](#recoveryrunning-owner-gets-a-message--an-owner-that-runs-already-gets-a-message)
  - [`recovery:unplanned-restart-is-offered` — Work without a handoff is offered too](#recoveryunplanned-restart-is-offered--work-without-a-handoff-is-offered-too)

<!--TOC-->

## Purpose

How the work goes on after the host restarted, by plan or not. The folder that carries the work belongs to `SPEC-handoff.md`, and the tab that shows it belongs to `SPEC-inbox.md`. The commands are in [the interface contract](./SPEC-recovery/interface-contract.md).

## Requirements

### `recovery:restart-is-detected` — The program notices a restart of the host

When the host restarted after a handoff for it passed its check, the program MUST mark that handoff as ready, and show it in the tab for work after a reboot.

A handoff waits until the host restarts. The marks of a task that waits for the restart change at the same time.

#### Scenario: A new kernel

- GIVEN a handoff that waits for the start of a new kernel
- WHEN the host restarts and the user opens the dashboard
- THEN the item is ready, and its story shows

Verify: `cargo nextest run --test acceptance -E 'test(=recovery::restart_is_detected)'`

### `recovery:user-starts-the-recovery` — Sessions come back when the user says so

When the user starts the recovery with one key or command, the program MUST bring back the owner of each ready handoff, and each of its superiors that does not run.

An archived session comes back too, after a prune or a retirement, when it owns a ready handoff or is a superior of such an owner. The recovery brings back no other session. Without the go of the user, no session starts after a restart.

#### Scenario: One of five sessions has a handoff

- GIVEN five sessions ran before the restart, and only a worker of `captain-shop` owns a handoff
- WHEN the user starts the recovery
- THEN the general, `captain-shop`, and that worker run, and the other two do not

Verify: `cargo nextest run --test acceptance -E 'test(=recovery::user_starts_the_recovery)'`

### `recovery:superior-comes-first` — A superior comes back before its subordinates

While the recovery runs, the program MUST start each session only after its superior runs.

If a superior does not come back, the program skips the sessions below it, names each one, and goes on with the others.

#### Scenario: A captain cannot start

- GIVEN two captains, each with a worker to bring back, and the folder of the first captain is gone
- WHEN the recovery runs
- THEN the second captain and its worker run, and the output names the first captain, its worker, and the cause

Verify: `cargo nextest run --test acceptance -E 'test(=recovery::superior_comes_first)'`

### `recovery:owner-continues-from-the-handoff` — The owner continues from its handoff

When the owner of a ready handoff comes back, by the recovery or by a resume, or starts its next generation after a refresh, the program MUST give it the handoff, with what changed since then, by `handoff:first-read-is-short`, as its first message.

After a refresh, the ready handoff stands after the one of the refresh, also when an earlier generation got it already. The owner runs the check of the handoff before the first of its next steps. The program never runs it.

#### Scenario: The check needs a graphics driver

- GIVEN a handoff whose check starts a program on the new driver
- WHEN its owner comes back
- THEN the owner reads the story, runs the check, and adds the result to the log

#### Scenario: Nobody knows the conversation of the owner

- GIVEN a worker whose agent gives no id of its conversation, with a ready handoff after a restart of the host
- WHEN the user starts the recovery
- THEN the worker runs in a new conversation, and its first message is the handoff

#### Scenario: The owner refreshes before it closed the work

- GIVEN an owner that got its ready handoff after the restart and did not close it
- WHEN it refreshes
- THEN the first message of its next generation holds the handoff of the refresh, and then the ready one

Verify: `cargo nextest run --test acceptance -E 'test(=recovery::owner_continues_from_the_handoff)'`

### `recovery:superior-learns-only-its-part` — A superior learns only who comes back below it

When the recovery brings back sessions below a superior with no handoff of its own, the program MUST tell that superior their names, also when it ran already, and no story.

#### Scenario: The general comes back for one worker

- GIVEN a worker two levels below the general owns the only handoff
- WHEN the general comes back
- THEN its first message names the worker, and the story is not in it

Verify: `cargo nextest run --test acceptance -E 'test(=recovery::superior_learns_only_its_part)'`

### `recovery:running-owner-gets-a-message` — An owner that runs already gets a message

If the owner of a ready handoff runs at the recovery, then the program MUST start nothing, and send it the handoff as a message when it did not get it yet.

An owner that the user resumed or that refreshed since the restart has its handoff already, by `recovery:owner-continues-from-the-handoff`, and gets no second one.

#### Scenario: The user resumed the captain by hand

- GIVEN the user resumed `captain-shop` after the restart
- WHEN the user starts the recovery
- THEN `captain-shop` runs on in the same conversation, which holds the handoff one time

Verify: `cargo nextest run --test acceptance -E 'test(=recovery::running_owner_gets_a_message)'`

### `recovery:unplanned-restart-is-offered` — Work without a handoff is offered too

When the host restarted and a session with a task in `doing` or `review` no longer runs, the program MUST offer that session in the tab for work after a reboot, with its task and the last time it worked.

It comes back with its earlier conversation, and learns that the host restarted and what changed. Where the task file has a problem, the program takes the last status of each task from the history of the status changes. If it cannot read the history either, it offers each session that worked on a task of that file, no longer runs, and is not archived.

#### Scenario: A power failure

- GIVEN two workers with tasks in `doing`, and no handoff
- WHEN the power fails and the host starts again
- THEN both workers are in the tab, and one key brings them and their captain back

Verify: `cargo nextest run --test acceptance -E 'test(=recovery::unplanned_restart_is_offered)'`
