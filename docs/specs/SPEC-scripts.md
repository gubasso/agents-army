# Scripts Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`scripts:runs-exactly-as-checked` — A script runs exactly as it was checked](#scriptsruns-exactly-as-checked--a-script-runs-exactly-as-it-was-checked)
  - [`scripts:script-environment-is-stated` — A script runs in the environment of the user](#scriptsscript-environment-is-stated--a-script-runs-in-the-environment-of-the-user)
  - [`scripts:only-the-user-starts-a-script` — Only the user starts a script](#scriptsonly-the-user-starts-a-script--only-the-user-starts-a-script)
  - [`scripts:script-is-shown-before-the-start` — The user sees a script before its start](#scriptsscript-is-shown-before-the-start--the-user-sees-a-script-before-its-start)
  - [`scripts:changed-tools-show-first` — Changes of the project tools show before the start](#scriptschanged-tools-show-first--changes-of-the-project-tools-show-before-the-start)
  - [`scripts:each-script-runs-once` — Each script runs once](#scriptseach-script-runs-once--each-script-runs-once)
  - [`scripts:stop-ends-only-one-script` — A stop ends only the script that it names](#scriptsstop-ends-only-one-script--a-stop-ends-only-the-script-that-it-names)
  - [`scripts:time-limit-ends-a-script` — A time limit ends a script](#scriptstime-limit-ends-a-script--a-time-limit-ends-a-script)
  - [`scripts:result-reaches-its-soldier-once` — A result reaches its soldier once](#scriptsresult-reaches-its-soldier-once--a-result-reaches-its-soldier-once)
  - [`scripts:withdrawn-script-is-skipped` — A soldier replaces or withdraws only what did not start](#scriptswithdrawn-script-is-skipped--a-soldier-replaces-or-withdraws-only-what-did-not-start)
  - [`scripts:done-keeps-a-needed-script` — A clean-up keeps what another script needs](#scriptsdone-keeps-a-needed-script--a-clean-up-keeps-what-another-script-needs)

<!--TOC-->

## Purpose

The commands that a soldier sends to the user because only the user can run them: the script on its way from the soldier to its result. The order and the parallel run belong to `SPEC-queue.md`. How a script is written and checked belongs to `SPEC-script-files.md`, how it asks the user belongs to `SPEC-prompts.md`, and the screen belongs to `SPEC-board.md`. The commands, the states, and the machine output are in [the interface contract](./SPEC-scripts/interface-contract.md).

## Requirements

### `scripts:runs-exactly-as-checked` — A script runs exactly as it was checked

If the file that the soldier sent, or the copy that the program keeps, differs from the text that passed its checks, or if that file is gone, then the program MUST hold the script, run nothing of it, and tell its soldier the reason once.

The checks run again directly before the start. A script that fails one of them is held in the same way. A start counts only for the version that the user saw. If its soldier sent a new version in the meantime, the start does nothing, the new version is still `waiting`, and the program says so to the user. With `agents-army run --yes`, the version that counts is the one that waits when the command starts.

A script from stdin has only the copy.

#### Scenario: A soldier edits a script after it sent it

- GIVEN a waiting script that the user sees in the list
- WHEN its soldier changes the file and the user starts it
- THEN the script is held with `integrity/changed`, and none of its commands ran

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::runs_exactly_as_checked)'`

### `scripts:script-environment-is-stated` — A script runs in the environment of the user

When a script runs, the program MUST give it the environment of a new login shell of the user, with the variables of `run.variables` from the login session of the user on the desktop.

It gets no variable of a soldier, and no development environment of its folder. A script that needs one starts its command through the tool of the project.

#### Scenario: A push with a key in the agent

- GIVEN the SSH agent of the login session of the user on the desktop holds the key of the user
- WHEN a script pushes over SSH
- THEN the push works with no password

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::script_environment_is_stated)'`

### `scripts:only-the-user-starts-a-script` — Only the user starts a script

If a soldier or a running script asks to start a script, then the program MUST refuse and leave the script where it is.

Each script comes from a soldier, and the user sees a script before its own start. The user saw the script that runs, and possibly not the one that it wants to start. A script that has to run after another one names it with `--needs`, and the error says so. The refusal holds for each program that the running script started, also in the background. This is no wall: a script has the rights of the user, and each other call of it counts as one of the user. A program of the user that is no script of the queue starts scripts as the user does.

#### Scenario: A soldier in a sandbox asks for a start

- GIVEN a waiting script
- WHEN its soldier runs `agents-army run --yes` on its socket
- THEN the command fails, and the script still waits

#### Scenario: A running script asks for a start

- GIVEN a script that the user started, and `deploy`, which waits
- WHEN a command of the running script calls `agents-army run deploy --yes`
- THEN that command ends with 1 and names `--needs`, and `deploy` still waits

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::only_the_user_starts_a_script)'`

### `scripts:script-is-shown-before-the-start` — The user sees a script before its start

Before the user starts a script, the program MUST show its soldier, reason, folder, needs, commands or Python code, findings, and kinds of input.

A script stands below the script that it needs. Where a command calls `sudo`, directly or behind another program, the script also shows `sudo?` beside its kinds of input, because it can ask for a password.

#### Scenario: Two chains of two soldiers

- GIVEN `deploy` needs `push`, and another soldier sent `rotate-token`, which asks for a secret
- WHEN the user opens the list of the scripts
- THEN `deploy` stands below `push`, and `rotate-token` shows that it asks for one secret

#### Scenario: A command that can ask for a password

- GIVEN a script with the step `run: [sudo, systemctl, restart, nginx]` and no prompt
- WHEN the user opens the list of the scripts
- THEN the script shows `sudo?`

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::script_is_shown_before_the_start)'`

### `scripts:changed-tools-show-first` — Changes of the project tools show before the start

When a script runs in a git worktree, the program MUST show each change of the files that `run.watch` names since the worktree left the default branch.

An agent can edit the files that decide what a command does, such as `justfile`. Only `run.watch` decides which files are watched, git hooks included, and the program has no list of its own. With an empty list, which is the default, the program checks nothing here, and a change of a git hook or of a `justfile` shows nowhere before a script starts. Committed, uncommitted, and untracked changes all count, as the files stand on disk. A long difference is cut after 200 lines, with the count of the rest. A folder outside git, a repository with no default branch, and a branch with no common commit show that no check was possible. The list can also name a file that git does not keep, such as an ignored `.envrc` or a hook in `.git/hooks/`. git holds no earlier version of it, so the program shows it when it is new or changed since the last script that the user started there. In an ignored folder, a file that git does not keep counts only when a pattern names the folder that the ignore rule names, alone or as a part of a path. So `scripts/` finds nothing inside an ignored `node_modules/`. Where `.git` is no folder, such as in a linked worktree or a submodule, `.git/hooks/` means the hooks of the repository to which it leads. A script with such a change, or with no possible check, asks for one confirmation at its start.

#### Scenario: A changed recipe

- GIVEN `run.watch` names `justfile`, and a script in a worktree whose branch changes this file
- WHEN the user selects the script
- THEN the change shows with it, and its start asks for one confirmation

#### Scenario: Nobody named a file

- GIVEN a configuration with no `run.watch`, and a script in a worktree whose branch changes `justfile`
- WHEN the user starts the script
- THEN it starts with no confirmation, and no change shows

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::changed_tools_show_first)'`

### `scripts:each-script-runs-once` — Each script runs once

The program MUST run each script at most once, also when two terminals start it together or the program ends during the script.

When the program finds a script whose run ended with no result, it first ends each process that the script left behind, as a stop does. Only then does it record `interrupted` and tell the soldier. It ends no process of anything else, also when such a process now has the number of an earlier one. It finds these processes by what it recorded before the first command of the script ran, and it opens no environment for this.

#### Scenario: The host loses its power

- GIVEN a script that runs when the host stops
- WHEN the service starts again
- THEN the script is `interrupted`, its soldier gets that result, and it does not run again by itself

#### Scenario: The service fails during a deploy

- GIVEN a script whose command `deploy` runs on after the service was ended by force
- WHEN the service starts again
- THEN `deploy` is gone before the soldier gets the result `interrupted`

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::each_script_runs_once)'`

### `scripts:stop-ends-only-one-script` — A stop ends only the script that it names

When the user stops a script, the program MUST end every process of that script, record `interrupted`, keep its last output lines, and let the other scripts run.

It asks the processes to end, and ends them by force after two seconds. In the same way, a script that ends by itself takes each process with it that it left behind. A script that ended by itself before the stop reached it keeps its own result.

#### Scenario: A script ignores the request to end

- GIVEN two running scripts, one of which ignores the request to end
- WHEN the user stops that one
- THEN it is gone after two seconds, and the other one runs on

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::stop_ends_only_one_script)'`

### `scripts:time-limit-ends-a-script` — A time limit ends a script

If a script runs longer than its time limit, then the program MUST end it and record `failed` with the limit as the reason.

The time that a script waits for the user counts for no limit. The script ends in the same way as at a stop, by `scripts:stop-ends-only-one-script`. A script that ended as `ok` before the limit ended it stays `ok`.

#### Scenario: A command that never returns

- GIVEN a script with the limit `5m` and a command that waits forever
- WHEN five minutes pass
- THEN the script is `failed`, and the result names the limit of five minutes

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::time_limit_ends_a_script)'`

### `scripts:result-reaches-its-soldier-once` — A result reaches its soldier once

When a script ends, the program MUST send its state, exit code, and record to the soldier that sent it, once and at once.

The record holds the first 64 KiB of the output of each step. The soldier reads the whole output with a command.

#### Scenario: The soldier was closed for a moment

- GIVEN a script whose soldier restarts while it runs
- WHEN the script ends before the soldier is back
- THEN the soldier gets the result when it is back, and gets it one time

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::result_reaches_its_soldier_once)'`

### `scripts:withdrawn-script-is-skipped` — A soldier replaces or withdraws only what did not start

When a soldier sends a slug again, withdraws it, or cleans it up, the program MUST follow the table, and refuse each case with `no` with the state of the script.

| State                              | `script new` with this slug | `script withdraw` | `script done` |
| ---------------------------------- | --------------------------- | ----------------- | ------------- |
| `waiting`, `queued`, `held`        | replaces it                 | withdraws it      | no            |
| `running`                          | no                          | no                | no            |
| `ok`                               | no                          | no                | removes it    |
| `failed`, `interrupted`, `blocked` | replaces it                 | no                | removes it    |
| `withdrawn`                        | sends a new script          | no                | removes it    |

If a soldier does one of the three with a script of another soldier, then the program refuses it with the exit code 1. A script that `script done` removes leaves the queue, with its files. Its item stays in `Done`, by `board:queue-shows-the-order`.

A withdrawn script never runs. A new version waits for its own start, and keeps the scripts that need it. A start of the earlier version does not count for it.

#### Scenario: A soldier corrects a script in the queue

- GIVEN `deploy` in the execution queue behind `push`
- WHEN its soldier sends a new version of `deploy`
- THEN the old one never runs, and the new one waits for a start

#### Scenario: A worker names the script of another worker

- GIVEN `deploy` of `worker-cart`, which waits
- WHEN `worker-login` runs `agents-army script withdraw worker-cart/deploy`
- THEN the exit code is 1, and `deploy` still waits

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::withdrawn_script_is_skipped)'`

### `scripts:done-keeps-a-needed-script` — A clean-up keeps what another script needs

When a soldier cleans up a script that ended as `ok` and that another script still needs, the program MUST keep it and name the script that needs it.

A script needs another one until it ends as `ok`, is withdrawn, or is cleaned up, or until a new version of it no longer names the other one. So a failed or blocked script still needs it. The command then ends with 0, because it refuses nothing: the clean-up works as soon as no script needs this one.

#### Scenario: The need ends first

- GIVEN `push` ended as `ok`, and `deploy` still waits and needs it
- WHEN the soldier of `push` runs `agents-army script done push`
- THEN `push` stays, and the output names `deploy`

#### Scenario: The script that needs it failed

- GIVEN `push` ended as `ok`, and `deploy`, which needs it, ended as `failed`
- WHEN the soldier runs `agents-army script done push`, and then sends a new version of `deploy` that needs `push`
- THEN `push` stays, and the new version is accepted

Verify: `cargo nextest run --test acceptance -E 'test(=scripts::done_keeps_a_needed_script)'`
