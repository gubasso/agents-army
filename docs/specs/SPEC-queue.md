# Queue Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`queue:start-moves-to-the-queue` — A start moves a script to the execution queue](#queuestart-moves-to-the-queue--a-start-moves-a-script-to-the-execution-queue)
  - [`queue:start-takes-the-needs-along` — A start takes the needs along](#queuestart-takes-the-needs-along--a-start-takes-the-needs-along)
  - [`queue:queued-script-can-go-back` — A queued script can go back](#queuequeued-script-can-go-back--a-queued-script-can-go-back)
  - [`queue:yes-holds-the-unclear-scripts` — A run with no question holds what needs a look](#queueyes-holds-the-unclear-scripts--a-run-with-no-question-holds-what-needs-a-look)
  - [`queue:plain-terminal-runs-the-queue` — A plain terminal can run the queue](#queueplain-terminal-runs-the-queue--a-plain-terminal-can-run-the-queue)
  - [`queue:needs-run-first` — A script runs only after each need ended well](#queueneeds-run-first--a-script-runs-only-after-each-need-ended-well)
  - [`queue:failed-need-blocks-only-its-chain` — A failure stops only what depends on it](#queuefailed-need-blocks-only-its-chain--a-failure-stops-only-what-depends-on-it)
  - [`queue:free-place-takes-the-next` — A free place takes the next script by itself](#queuefree-place-takes-the-next--a-free-place-takes-the-next-script-by-itself)
  - [`queue:queue-outlives-the-screen` — The queue goes on without its screen](#queuequeue-outlives-the-screen--the-queue-goes-on-without-its-screen)
  - [`queue:restart-empties-the-queue` — A restart of the host starts nothing by itself](#queuerestart-empties-the-queue--a-restart-of-the-host-starts-nothing-by-itself)

<!--TOC-->

## Purpose

The execution queue: how the scripts that the user started run in the right order, in parallel, and without their screen. The script itself, its states, and its result belong to `SPEC-scripts.md`, and the screen belongs to `SPEC-board.md`. The commands and the keys of the configuration are in [the interface contract](./SPEC-queue/interface-contract.md).

## Requirements

### `queue:start-moves-to-the-queue` — A start moves a script to the execution queue

When the user starts one script, several marked scripts, or all scripts of the list, the program MUST move exactly those to the execution queue.

There is one execution queue. The user can start more scripts at any time, and they join it. A script that arrives later waits for its own start.

#### Scenario: More scripts arrive during the work

- GIVEN three scripts that run, and two new ones that arrived after their start
- WHEN the user starts one of the two
- THEN it joins the queue, and the other one still waits for a start

Verify: `cargo nextest run --test acceptance -E 'test(=queue::start_moves_to_the_queue)'`

### `queue:start-takes-the-needs-along` — A start takes the needs along

If the user starts a script whose needs still wait for a start, then the program MUST name them and ask once whether to start them all.

A no starts nothing.

#### Scenario: Only the last script of a chain

- GIVEN `deploy` needs `push`, and both wait for a start
- WHEN the user starts `deploy` and confirms
- THEN both are in the queue, and `push` runs first

Verify: `cargo nextest run --test acceptance -E 'test(=queue::start_takes_the_needs_along)'`

### `queue:queued-script-can-go-back` — A queued script can go back

When the user takes back a script that is in the queue and does not run yet, the program MUST move it to the waiting scripts, with each queued script that needs it.

#### Scenario: The user changes the plan

- GIVEN `deploy` in the queue behind `push`, which runs
- WHEN the user takes `deploy` back
- THEN `push` runs on, and `deploy` waits for a new start

Verify: `cargo nextest run --test acceptance -E 'test(=queue::queued_script_can_go_back)'`

### `queue:yes-holds-the-unclear-scripts` — A run with no question holds what needs a look

When the user runs `agents-army run --yes`, the program MUST start every waiting script except each script with a change of a watched file, with no possible check, or with a prompt and no terminal, and each script that needs one of these.

Each script that stays back is still `waiting` in the box `Inbox`, and the summary names it with its reason.

#### Scenario: One of two scripts changed its tools

- GIVEN two waiting scripts, and only one of them runs in a worktree with a changed `justfile` that `run.watch` names
- WHEN the user runs `agents-army run --yes`
- THEN the other one runs, and the summary names the first one with its reason

Verify: `cargo nextest run --test acceptance -E 'test(=queue::yes_holds_the_unclear_scripts)'`

### `queue:plain-terminal-runs-the-queue` — A plain terminal can run the queue

When the user runs `agents-army run` in a terminal, the program MUST show the scripts, ask once, start them on a yes, and wait until they end.

Enter means no, and a no starts nothing. Another answer asks again, and after three of them nothing starts. Each line of output carries the name of its script. When a script needs input, it alone gets the keys until the user answered, and the others wait for their turn. Ctrl-C goes to the script that has the keys. Without one, it leaves the view, and the scripts run on. The command ends with 1 when, at its end, one of the scripts that it started ended in another way than `ok`, also after Ctrl-C left the view. With a `<slug>` and no `--list`, it also ends with 1 when a named script did not wait at the start of the command, or did not end as `ok`, also after a no. The output names that script with the reason. Otherwise it ends with 0, and with no `<slug>` also after a no, and when each script stayed back. With no terminal and no `--yes`, it starts nothing, says why, and names `--yes`. It then ends with 0, or with 1 for a named script. If the connection to the service breaks during the wait, the command says that it cannot know the results, names `agents-army inbox`, where they show, and ends with 1. The queue goes on, by `queue:restart-empties-the-queue`.

#### Scenario: Two scripts, one of which fails

- GIVEN two waiting scripts on a remote host
- WHEN the user runs `agents-army run`, answers `y`, and one script fails
- THEN both outputs carry their names, the summary shows both results, and the exit code is 1

#### Scenario: A named script does not run

- GIVEN `deploy`, whose file changed after its check
- WHEN a program runs `agents-army run deploy --yes`
- THEN nothing of `deploy` ran, the output says why, and the exit code is 1

Verify: `cargo nextest run --test acceptance -E 'test(=queue::plain_terminal_runs_the_queue)'`

### `queue:needs-run-first` — A script runs only after each need ended well

When a script names needs, the program MUST start it only after each of them ended as `ok`.

A need is a script of any soldier. A need that ended as `ok` counts as met. A need that does not exist, or that ended in another way, is refused when the soldier sends the script.

A new version of a waiting script can name other needs. If the needs of a script lead back to it, directly or through other scripts, then the program refuses it and names the circle.

#### Scenario: A deploy waits for a push

- GIVEN `deploy` needs `push`
- WHEN the user starts both
- THEN `push` runs first, and `deploy` starts by itself when `push` is `ok`

Verify: `cargo nextest run --test acceptance -E 'test(=queue::needs_run_first)'`

### `queue:failed-need-blocks-only-its-chain` — A failure stops only what depends on it

If a script does not end as `ok`, then the program MUST mark each script that needs it, directly or through other scripts, as `blocked`, tell each of their soldiers once, and run the others.

A script that is withdrawn stops them in the same way. A need names a slug, so a new script with the slug of a withdrawn need takes its place. A script that waits for the correction of a held need stays in its place. A blocked script is `waiting` again, with no action of its soldier, as soon as each script that it needs, directly or through other scripts, exists and is not `failed`, `interrupted`, or `withdrawn`. It then waits for a start of the user.

#### Scenario: One of three scripts fails

- GIVEN `deploy` needs `push`, `docs` needs nothing, and `push` fails
- WHEN the queue goes on
- THEN `docs` runs, and `deploy` is `blocked` and names `push`

Verify: `cargo nextest run --test acceptance -E 'test(=queue::failed_need_blocks_only_its_chain)'`

### `queue:free-place-takes-the-next` — A free place takes the next script by itself

While the execution queue holds a script whose needs ended well, and fewer scripts run than `run.jobs` allows, the program MUST start the next one with no action of the user.

The script that the user started first is the next one. Of scripts that one start covers, the one that its soldier sent first is the next one. `agents-army run` lists the waiting scripts in the order in which their soldiers sent them. A script whose need still runs keeps its turn, and takes no place.

#### Scenario: Six scripts and four places

- GIVEN `run.jobs` is 4, and the user started six independent scripts
- WHEN one of the four running scripts ends
- THEN the fifth one starts within one second, and the sixth one waits for the next free place

Verify: `cargo nextest run --test acceptance -E 'test(=queue::free_place_takes_the_next)'`

### `queue:queue-outlives-the-screen` — The queue goes on without its screen

When the user closes the dashboard or its terminal, the program MUST go on with the running scripts and with the queue.

#### Scenario: The terminal closes by mistake

- GIVEN four running scripts and one in the queue
- WHEN the terminal window closes, one script ends, and the user opens the dashboard again
- THEN the fifth script runs, and each one shows all of its output

Verify: `cargo nextest run --test acceptance -E 'test(=queue::queue_outlives_the_screen)'`

### `queue:restart-empties-the-queue` — A restart of the host starts nothing by itself

When the host starts again, the program MUST move each script of the execution queue that did not run yet back to the waiting scripts.

A script that needs an interrupted one is `blocked`, by `queue:failed-need-blocks-only-its-chain`. After a failure or a restart of the service alone, the queue goes on in its order.

#### Scenario: The host restarts at night

- GIVEN one running script and two in the queue
- WHEN the host restarts
- THEN the first one is `interrupted`, and the other two wait for a new start

Verify: `cargo nextest run --test acceptance -E 'test(=queue::restart_empties_the_queue)'`
