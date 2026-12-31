# Doctor Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`doctor:each-problem-has-a-next-step` — Each problem names its next step](#doctoreach-problem-has-a-next-step--each-problem-names-its-next-step)
  - [`doctor:category-runs-alone` — One category runs alone](#doctorcategory-runs-alone--one-category-runs-alone)
  - [`doctor:doctor-changes-nothing` — A check changes nothing](#doctordoctor-changes-nothing--a-check-changes-nothing)
  - [`doctor:doctor-runs-on-a-broken-host` — The checks run when nothing else does](#doctordoctor-runs-on-a-broken-host--the-checks-run-when-nothing-else-does)
  - [`doctor:failure-shows-in-the-exit-code` — The exit code tells whether all is well](#doctorfailure-shows-in-the-exit-code--the-exit-code-tells-whether-all-is-well)

<!--TOC-->

## Purpose

The command that says whether the program can work on this host, and what to do if not. What one category checks belongs to the spec of its domain. The categories and the output are in [the interface contract](./SPEC-doctor/interface-contract.md).

## Requirements

### `doctor:each-problem-has-a-next-step` — Each problem names its next step

When a check finds a problem, the program MUST print what is wrong, the cause, and one next step.

#### Scenario: A missing tool

- GIVEN a host without `uv`
- WHEN the user runs `agents-army doctor`
- THEN one line says that scripts in Python cannot run, that `uv` is missing, and how to get it

Verify: `cargo nextest run --test acceptance -E 'test(=doctor::each_problem_has_a_next_step)'`

### `doctor:category-runs-alone` — One category runs alone

When a caller names a category, the program MUST run the checks of that category only.

#### Scenario: Only the configuration

- GIVEN a host with a problem in the service and one in the configuration
- WHEN the user runs `agents-army doctor config`
- THEN the output names only the second one

Verify: `cargo nextest run --test acceptance -E 'test(=doctor::category_runs_alone)'`

### `doctor:doctor-changes-nothing` — A check changes nothing

The program MUST change no file, no soldier, and no setting while it checks.

A folder that a check makes for itself belongs to no soldier, and is gone when the check ends. A program that a check starts can still do its own work, as at each start of the user, such as the clean-up of old conversations by codex-session.

#### Scenario: A broken unit

- GIVEN a service that does not run
- WHEN the user runs `agents-army doctor`
- THEN the service still does not run, and the next step names the command that starts it

#### Scenario: The test of a sandbox leaves nothing

- GIVEN a Codex in use
- WHEN the user runs `agents-army doctor agents`
- THEN no soldier and no conversation is new, and no folder of the test is left

Verify: `cargo nextest run --test acceptance -E 'test(=doctor::doctor_changes_nothing)'`

### `doctor:doctor-runs-on-a-broken-host` — The checks run when nothing else does

If the service, the configuration, or an outside tool is broken, then the program MUST still run each check that does not need it, and mark each other one as `skipped` with the cause.

#### Scenario: No service

- GIVEN the service does not start
- WHEN the user runs `agents-army doctor`
- THEN the lines of the configuration show, and the lines that need the service are `skipped`

Verify: `cargo nextest run --test acceptance -E 'test(=doctor::doctor_runs_on_a_broken_host)'`

### `doctor:failure-shows-in-the-exit-code` — The exit code tells whether all is well

When every check is `ok`, `note`, or `skipped` because the host does not use it or because it runs only inside a sandbox, the program MUST end with 0, and otherwise with 1. When only the configuration has a problem, it ends with 78.

#### Scenario: An agent that nobody uses

- GIVEN a host without `pi`, and no configuration that names it
- WHEN the user runs `agents-army doctor agents`
- THEN the line of `pi` is a note, and the exit code is 0

#### Scenario: A sandbox that closes the service

- GIVEN an `agents.list` with `claude` and `codex`, and a Codex with its default sandbox
- WHEN the user runs `agents-army doctor agents`
- THEN the line of the test is `failed` and names the setting and the skill `agents-army-setup`, and the exit code is 1

Verify: `cargo nextest run --test acceptance -E 'test(=doctor::failure_shows_in_the_exit_code)'`
