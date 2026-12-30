# Board Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`board:start-is-one-key` — One key starts a script](#boardstart-is-one-key--one-key-starts-a-script)
  - [`board:queue-shows-the-order` — The queue shows what runs and what comes next](#boardqueue-shows-the-order--the-queue-shows-what-runs-and-what-comes-next)
  - [`board:screen-never-moves-while-typing` — The screen never moves while the user types](#boardscreen-never-moves-while-typing--the-screen-never-moves-while-the-user-types)
  - [`board:keys-reach-only-one-target` — Keys go either to the script or to the dashboard](#boardkeys-reach-only-one-target--keys-go-either-to-the-script-or-to-the-dashboard)
  - [`board:leaving-asks-about-running-scripts` — Leaving asks what happens to running scripts](#boardleaving-asks-about-running-scripts--leaving-asks-what-happens-to-running-scripts)
  - [`board:summary-names-each-result` — A summary names each result](#boardsummary-names-each-result--a-summary-names-each-result)

<!--TOC-->

## Purpose

The part of the dashboard where the user starts scripts and follows them. The list of everything that waits belongs to `SPEC-inbox.md`, the order and the run belong to `SPEC-queue.md`, and the prompts belong to `SPEC-prompts.md`. The keys are in [the interface contract](./SPEC-board/interface-contract.md).

## Requirements

### `board:start-is-one-key` — One key starts a script

When the user presses the start key on a script, the program MUST start it and show it in the box `Queue`, with no other command.

A second key starts every script of the list, after one confirmation that names them. The rules of `SPEC-queue.md` decide what else needs a confirmation. Enter means no at each confirmation of the dashboard, except at the question of what happens to running scripts.

#### Scenario: Three scripts, one after the other

- GIVEN three waiting scripts
- WHEN the user presses the start key on two of them
- THEN those two are in `Queue`, and the third one is in `Inbox`

Verify: `cargo nextest run --test acceptance -E 'test(=board::start_is_one_key)'`

### `board:queue-shows-the-order` — The queue shows what runs and what comes next

While the box `Queue` is open, the program MUST show each script below the script that it needs, with its state, its place in the order, and what it waits for.

A running script shows its live output and how long it runs. One that ended as `ok` shows how long it ran, and a failed one its exit code. The output of an ended script opens at its end. A script that waits shows its reason, its needs, and its commands. A script that ended keeps its output in `Done`, also after its session cleaned it up. When a new version takes its place, the history of the item shows the output of the earlier one.

#### Scenario: Two scripts run and two wait

- GIVEN `run.jobs` is 2, two running scripts, `docs` that needs nothing, and `deploy` that needs the running `push`
- WHEN the user opens `Queue`
- THEN `docs` shows that it waits for a free place, and `deploy` stands below `push` and waits for it

#### Scenario: The session cleans up at once

- GIVEN `push`, which failed
- WHEN its session runs `agents-army script done push` before the user looked at it
- THEN `push` is in `Done`, and shows its output

Verify: `cargo nextest run --test acceptance -E 'test(=board::queue_shows_the_order)'`

### `board:screen-never-moves-while-typing` — The screen never moves while the user types

While the selected script needs input or its output has the focus, the program MUST keep it selected.

The program also keeps the selection while no script is selected, and while an answer, a filter, a question, a confirmation, the help, the scroll, or the summary is open. When a script starts to need input, the terminal rings once, and its title names the first script of the list that needs input. When no script needs input, the title names none. When another script than the selected one starts to need input, or when the selected one no longer needs input, the program selects the first script of the list that needs input, at once or as soon as it no longer must keep the selection. After that, the user can select any other script, also while one still needs input.

#### Scenario: A second script asks at the wrong moment

- GIVEN the user types a password for `deploy`
- WHEN `rotate-token` starts to need input
- THEN `deploy` stays on the screen, and `rotate-token` is selected after the user went back to the list

#### Scenario: The user looks at another script first

- GIVEN `rotate-token` needs input and is selected, and the list has the focus
- WHEN the user selects `backup`, which runs
- THEN `backup` stays selected, although `rotate-token` still needs input

Verify: `cargo nextest run --test acceptance -E 'test(=board::screen_never_moves_while_typing)'`

### `board:keys-reach-only-one-target` — Keys go either to the script or to the dashboard

While the live output of a script has the focus, the program MUST send each key to that script, except the prefix key, the key after it, and a repeated move of the interface contract.

Only the user gives the focus to the output, in two ways: a key after the prefix key that selects a running script, or `enter` on a running script. Nothing else does it: not a start, not a script that starts to run, and not a script that needs input. A move with the keys of the list never moves the focus.

The dashboard opens with the focus in the list. The list gets it back after `ctrl-b l`, after a click on an item, and after a key after the prefix key that selects a script that does not run. When the script with the focus ends, its output stays on the screen and keeps the focus. Then only the prefix key and the key after it work, and each other key does nothing. When the selected item leaves the open box, the list selects the next one, or the last one when none follows. An open question, confirmation, help, or scroll takes the keys until it closes. While the list has the focus, `ctrl-c` does nothing. The last line of the screen says where the keys go. It names `enter` while the list has the focus and the selected script needs input, and `ctrl-b l` after the script with the focus ended.

#### Scenario: The letter that also stops a script

- GIVEN a script that asks for a name, and `x` is the stop key of the dashboard
- WHEN the user types `x`
- THEN the letter is in the name, and the script runs on

Verify: `cargo nextest run --test acceptance -E 'test(=board::keys_reach_only_one_target)'`

### `board:leaving-asks-about-running-scripts` — Leaving asks what happens to running scripts

When the user leaves the dashboard while scripts run, the program MUST ask whether the running scripts and the queue go on or stop, with going on as the default.

#### Scenario: The user presses Enter

- GIVEN two running scripts
- WHEN the user leaves and presses Enter at the question
- THEN the dashboard closes, and both scripts run on

Verify: `cargo nextest run --test acceptance -E 'test(=board::leaving_asks_about_running_scripts)'`

### `board:summary-names-each-result` — A summary names each result

When the execution queue is empty again, the program MUST show one summary of the scripts that the user started since its first start: each one that ended with its result, each blocked one with the script that blocks it, and each one that its session withdrew. It also names each script that a start since then held back, with its reason.

The summary of `agents-army run` also says how many scripts arrived during the run.

When no dashboard is open at that moment, the summary shows at the next opening. While an output has the focus, the summary shows as soon as the list gets it.

#### Scenario: One of six failed

- GIVEN six started scripts, one of which failed, and one of which needs that one
- WHEN the last one ends
- THEN the summary shows four `ok`, one `failed` with its last output line, and one `blocked` with the name of the failed one

Verify: `cargo nextest run --test acceptance -E 'test(=board::summary_names_each_result)'`
