# Program Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`program:exit-code-says-what-happened` — The exit code says what happened](#programexit-code-says-what-happened--the-exit-code-says-what-happened)
  - [`program:refused-command-changes-nothing` — A refused command changes nothing](#programrefused-command-changes-nothing--a-refused-command-changes-nothing)
  - [`program:error-names-the-next-step` — An error names the cause and the next step](#programerror-names-the-next-step--an-error-names-the-cause-and-the-next-step)
  - [`program:machine-output-is-clean` — The machine output is only data](#programmachine-output-is-clean--the-machine-output-is-only-data)
  - [`program:output-fits-its-reader` — The output fits its reader](#programoutput-fits-its-reader--the-output-fits-its-reader)
  - [`program:help-is-at-every-level` — Help is at every level](#programhelp-is-at-every-level--help-is-at-every-level)
  - [`program:manual-is-inside` — The manual is in the program](#programmanual-is-inside--the-manual-is-in-the-program)
  - [`program:shell-completes-names` — The shell completes commands and names](#programshell-completes-names--the-shell-completes-commands-and-names)
  - [`program:missing-tool-is-named-first` — A missing tool is named before the work starts](#programmissing-tool-is-named-first--a-missing-tool-is-named-before-the-work-starts)
  - [`program:files-follow-the-xdg-folders` — The files follow the XDG folders](#programfiles-follow-the-xdg-folders--the-files-follow-the-xdg-folders)
  - [`program:failure-without-a-screen-is-seen` — A failure that nobody sees reaches the dashboard](#programfailure-without-a-screen-is-seen--a-failure-that-nobody-sees-reaches-the-dashboard)
  - [`program:wait-says-what-it-waits-for` — A command that waits says why](#programwait-says-what-it-waits-for--a-command-that-waits-says-why)
  - [`program:newer-state-is-refused` — A state of a newer version stays as it is](#programnewer-state-is-refused--a-state-of-a-newer-version-stays-as-it-is)
  - [`program:no-data-leaves-the-host` — The program sends no data away](#programno-data-leaves-the-host--the-program-sends-no-data-away)
  - [`program:agent-stays-as-configured` — An agent stays as the user configured it](#programagent-stays-as-configured--an-agent-stays-as-the-user-configured-it)
- [Unenforced](#unenforced)

<!--TOC-->

## Purpose

Rules that hold for the whole of `agents-army`: the exit codes, the machine output, the errors, the help, and the host that it needs. The goals, the non-goals, and the feature inventory are in [the overview](./SPEC-program/overview.md). The exit codes and the global options are in [the interface contract](./SPEC-program/interface-contract.md).

## Requirements

### `program:exit-code-says-what-happened` — The exit code says what happened

When a command ends, the program MUST use the exit code of the contract: done, refused or failed, a wrong use, or a mistake in the configuration.

#### Scenario: Three ends

- GIVEN a worker `worker-login`
- WHEN the user retires it, retires it again, and then runs `retire` with no name
- THEN the exit codes are 0, 1, and 2

Verify: `cargo nextest run --test acceptance -E 'test(=program::exit_code_says_what_happened)'`

### `program:refused-command-changes-nothing` — A refused command changes nothing

If a command refuses or gets a wrong use, then the program MUST leave every file, soldier, and item as it was.

#### Scenario: Half of a change is possible

- GIVEN a promotion whose rank is allowed and whose new name is in use
- WHEN the user runs it
- THEN the soldier has its old rank and its old name

Verify: `cargo nextest run --test acceptance -E 'test(=program::refused_command_changes_nothing)'`

### `program:error-names-the-next-step` — An error names the cause and the next step

When a command fails, the program MUST print on stderr what it did not do, why, and one next step where one exists.

#### Scenario: A wrong name

- GIVEN no soldier `worker-logn`
- WHEN the user runs `agents-army resume worker-logn`
- THEN stderr says that no soldier was resumed, that the name is unknown, and names `worker-login`

Verify: `cargo nextest run --test acceptance -E 'test(=program::error_names_the_next_step)'`

### `program:machine-output-is-clean` — The machine output is only data

When a command runs with `--json`, the program MUST print one JSON value on stdout and nothing else there, also for an error.

The object holds `schema_version`. A field changes its meaning or goes away only with a new number.

#### Scenario: A warning at the same time

- GIVEN a soldier with older rules
- WHEN a script reads `agents-army list --json`
- THEN stdout is valid JSON, and the warning is on stderr

Verify: `cargo nextest run --test acceptance -E 'test(=program::machine_output_is_clean)'`

### `program:output-fits-its-reader` — The output fits its reader

When a command prints to a terminal, the program MUST use the layout with color, and otherwise plain lines with no color and no control characters.

A command that starts or changes something and has no `--json` gives its facts to a program as lines `key=value`, by the table of the contract.

`NO_COLOR` turns the color off in a terminal too, and so does a `TERM` that is empty or `dumb`. Where the locale does not name UTF-8, each mark and each line that the program draws itself is plain ASCII. The first of `LC_ALL`, `LC_CTYPE`, and `LANG` that holds a value gives the locale. Both hold for the dashboard too.

#### Scenario: A list in a pipe

- GIVEN three soldiers
- WHEN the user runs `agents-army list | grep worker`
- THEN each line is one soldier, with no color code in it

#### Scenario: A captain needs the name of its new worker

- GIVEN a captain in `shop`, and a worker with the name `worker-shop`
- WHEN the captain runs `agents-army open worker --new` with a brief
- THEN stdout holds the line `name=worker-shop-2`

#### Scenario: A plain console

- GIVEN a terminal where `TERM` is `dumb` and `LC_ALL` is `C`
- WHEN the user runs `agents-army run` with two waiting scripts, one of which needs the other
- THEN the list shows no color code, and its marks and lines are ASCII

Verify: `cargo nextest run --test acceptance -E 'test(=program::output_fits_its_reader)'`

### `program:help-is-at-every-level` — Help is at every level

When a caller passes `--help` or `-h`, or runs `agents-army help <command>`, the program MUST print the use of that command, its options, one example, and its exit codes, and do nothing else.

#### Scenario: An agent learns a command

- GIVEN a soldier that never used `task`
- WHEN it runs `agents-army help task add`
- THEN it reads the options with one full example, and no task exists

Verify: `cargo nextest run --test acceptance -E 'test(=program::help_is_at_every_level)'`

### `program:manual-is-inside` — The manual is in the program

When a caller runs `agents-army docs`, the program MUST print the list of the topics, and with a topic its text as Markdown, with no network.

The topics cover each domain of the overview and one guide for the first day. A topic holds the steps of each procedure of its domain, such as an opening, an adoption, a promotion, a move, a retirement, or a question to the user.

#### Scenario: A host without a browser

- GIVEN a soldier inside a sandbox with no network
- WHEN it runs `agents-army docs refresh`
- THEN it reads how a refresh works

Verify: `cargo nextest run --test acceptance -E 'test(=program::manual_is_inside)'`

### `program:shell-completes-names` — The shell completes commands and names

When the user presses the completion key in a supported shell, the program MUST offer the commands, the options, and the names of the soldiers, tasks, and items that fit.

#### Scenario: A long name

- GIVEN the soldiers `worker-login` and `worker-cart`
- WHEN the user types `agents-army focus worker-l` and presses the key
- THEN the name `worker-login` completes

Verify: `cargo nextest run --test acceptance -E 'test(=program::shell_completes_names)'`

### `program:missing-tool-is-named-first` — A missing tool is named before the work starts

When a command needs another program, the program MUST look for it before it changes anything, and name each one that is missing.

It uses no other program in its place.

#### Scenario: A script in Python without uv

- GIVEN a host without `uv`
- WHEN a soldier sends a script in Python
- THEN the script is refused, and the error names `uv` and what needs it

Verify: `cargo nextest run --test acceptance -E 'test(=program::missing_tool_is_named_first)'`

### `program:files-follow-the-xdg-folders` — The files follow the XDG folders

The program MUST keep its configuration, state, data, and sockets in the folders that the XDG variables name, and end with an error when `XDG_RUNTIME_DIR` is not set, except for the commands that the contract names and for a command of a soldier, which finds its socket in `AGENTS_ARMY_SOCKET`.

#### Scenario: Another folder for the configuration

- GIVEN `XDG_CONFIG_HOME` is `/data/conf`
- WHEN the user runs `agents-army config list`
- THEN the values come from `/data/conf/agents-army/config.toml`

Verify: `cargo nextest run --test acceptance -E 'test(=program::files_follow_the_xdg_folders)'`

### `program:failure-without-a-screen-is-seen` — A failure that nobody sees reaches the dashboard

When work of the service or a command with no terminal fails, the program MUST write it to the log and, where nobody reads the error, show one item in the tab for stuck soldiers, which the user ends with a key.

An agent that runs a command reads its error, so that failure goes only to the log. Nobody reads the error in three cases:

- work of the service, when no caller waits for its result
- a command of the user with no terminal on its stderr, such as from a menu or a key of the desktop
- `agents-army event` and `agents-army message wait`, which the settings of an agent run. An error of `agents-army event` counts here, although it ends with 0

While the service runs, an event counts as failed when the service refuses it or cannot read it, such as one with an unknown kind or a broken text on stdin. The state of the soldier on the dashboard can then be wrong. An event that the program leaves out on purpose is no failure, such as one of an agent that a soldier started inside its own work, by `agents:event-counts-for-its-own-soldier`, or one that comes after the soldier ended. One with the id of another conversation is none either, by `service:file-is-read-as-the-caller`. `agents-army message wait` counts only when it ends with an error. It does not count while it tries again to reach the service, or when it ends with the code of `--exit-code`, because it then printed a text.

The item counts in the one notification. After the user ended it, the next such failure makes a new item with a notification.

For the first two cases, the same command with the same error text adds no second item while the item is open, and the item in full shows the first and the last time. When it is a command of the user, the notification shows again, also after the user closed it. For work of the service, no new notification shows. An error text that differs only in a time or a number can make a second item.

For the third case, each soldier has at most one open item for all its failures, whatever their texts say. All agents that are no soldier share one more. Each further failure joins the open item, and no new notification shows. The title stays the cause of the first failure. The item in full shows the number of the failures, the first and the last one with their times, and the path of the log for the others.

When no service runs, a command of the user writes the log and shows a notification itself, which goes away by itself. `agents-army event` and `agents-army message wait` then write the line into the log themselves and show no notification. An event of an agent that is no soldier writes no line then, by `service:missing-service-is-named`. A service that runs and does not confirm in time counts as none here. When the service starts again, or within a minute after it goes on, each such line that did not count yet counts as one failure for the item of its soldier.

Where a sandbox closes the log, the command writes the line into the scratch folder of the soldier, and the service takes it from there at the same moment. The service reads only a plain file there, and follows no link. Each line counts as a failure of that soldier, whatever it says, and `inbox:text-is-shown-safely` holds for its text.

#### Scenario: A restart in the background

- GIVEN an accepted refresh, whose new conversation does not start
- WHEN nobody looks at the tab
- THEN one item names the soldier, the cause, and the next step

#### Scenario: A start from the menu of the desktop

- GIVEN a mistake in `config.toml`, and an entry of the desktop menu that runs `agents-army` with no terminal
- WHEN the user chooses the entry
- THEN one item and one notification name the command and the mistake

#### Scenario: The same start fails again

- GIVEN the item of that failure, whose notification the user closed
- WHEN the user chooses the entry of the menu again
- THEN the notification shows again, and there is still one item

#### Scenario: The user works on with no service

- GIVEN an agent that the user started by hand, with the settings of the program, and a service that the user stopped
- WHEN the agent runs `agents-army event` at a prompt
- THEN the command ends at once with 0, the log gets no line, and the next start of the service shows no item for it

#### Scenario: An event that the service cannot read

- GIVEN a worker whose hook sends the end of a turn with a broken text on stdin, two times
- WHEN `agents-army event` ends with 0 each time
- THEN one item names the worker and the cause, and shows the first and the last time

#### Scenario: A hook that fails with another text each time

- GIVEN a worker whose hook failed thirty times, each time with another error text, and a captain whose hook failed one time
- WHEN the user looks at the tab for stuck soldiers, ends the item of the worker, and the hook of the worker fails again
- THEN the tab first holds one item for each of the two soldiers, and the one of the worker shows the number 30. After the new failure, a new item of the worker and a notification show

#### Scenario: A worker uses a wrong name

- GIVEN a worker whose agent runs `agents-army message worker-logn 'Rebase first.'`
- WHEN the command ends with 1
- THEN the log holds the failure, and no item and no notification shows

Verify: `cargo nextest run --test acceptance -E 'test(=program::failure_without_a_screen_is_seen)'`

### `program:wait-says-what-it-waits-for` — A command that waits says why

While a command waits for more than one second, the program MUST print what it waits for.

A wait for an agent names its soldier and the reason, such as a turn that runs, a prompt, or the question for its state.

#### Scenario: A turn that takes long

- GIVEN a worker in a long turn
- WHEN the user retires it
- THEN the terminal names the worker, and shows that the command waits for the end of the turn

Verify: `cargo nextest run --test acceptance -E 'test(=program::wait_says_what_it_waits_for)'`

### `program:newer-state-is-refused` — A state of a newer version stays as it is

If the state has a higher number of its form than the program knows, then the program MUST change nothing in it but the log, and end each command that needs the service with both numbers and the next step: install the newer version again.

The interface contract of `SPEC-service.md` names the file of the number. The number goes up with each release that changes the form of a file of the state, also for one new field. A newer program takes a state with a lower number with no step of the user. The service runs, reads nothing else of the state, and answers with this error at once. `agents-army event` ends with 0, and its event counts as one of a time with no service: it adds no item now, and the newer service counts it at its start. `agents-army message wait` tries again. Before a restart ends a running service, also with `--now`, the program looks at the number. If the state is too new for it, it refuses, and the running service goes on. The agents, the sessions, and what runs in them go on in each case.

#### Scenario: The user goes back to an older version

- GIVEN two soldiers, and a state with a higher number than the older program knows
- WHEN the user installs the older program, restarts the host, and runs `agents-army list`, and then installs the newer one, restarts the service, and lists again
- THEN the first list ends with 1 and names both numbers, and the second one shows both soldiers with each value as before

#### Scenario: A restart into an older version

- GIVEN a service of the newer version that runs, and the older program in its place
- WHEN the user runs `agents-army service restart`
- THEN the command ends with 1, names the newer version, and the service runs on

Verify: `cargo nextest run --test acceptance -E 'test(=program::newer_state_is_refused)'`

### `program:no-data-leaves-the-host` — The program sends no data away

The program MUST open no network connection of its own.

The agents and the scripts that it starts use the network as their own programs do. For scripts in Python, it also starts `uv`, which downloads the Python version, the tools of the checks, and the packages.

#### Scenario: A host with no network

- GIVEN a host with no network
- WHEN the user opens the dashboard, answers a question, and starts a script that needs no network
- THEN everything works, and the service tried no connection

Verify: `cargo nextest run --test acceptance -E 'test(=program::no_data_leaves_the_host)'`

### `program:agent-stays-as-configured` — An agent stays as the user configured it

The program MUST set, recommend, and check of an agent, of its settings, and of a tool around it only what one of two lists names because a feature of the program needs it, or what protects its own state, messages, and sockets, and leave everything else as the user configured it.

The contract of `SPEC-setup.md` lists what the user has to have or set. The contract of `SPEC-agents.md` lists what the program itself gives to an agent, in a start, a printed setting, a plugin, or an answer. Each entry names the feature that needs it, and a feature is a rule of these specs, not only the start of an agent. What stands in no list is the choice of the user, such as the model, the permissions, the files, the login, and the network of an agent. To protect files, logins, and the network is the work of the agent, or of a jail that the user chooses. Around an agent, the program protects only its own state, messages, and sockets. A key, an entry in `agents.list`, or a profile of the user can set more, because the user wrote it.

#### Scenario: A profile that chooses a model

- GIVEN a shipped profile whose `start` holds `--model`, which no list names
- WHEN the tests of the program run
- THEN a test fails, and names the profile and the argument

#### Scenario: A user with settings of their own

- GIVEN an agent whose own configuration names a model and a permission mode
- WHEN the user opens a worker with it
- THEN the agent starts with both, and no argument and no variable of the program names another one

Verify: `cargo nextest run --test acceptance -E 'test(=program::agent_stays_as_configured)'`

## Unenforced

No command decides these rules, or a command decides only part of each. A reviewer confirms the rest.

| Rule                                | Reviewer confirms                                                                                                                                                                                                                 |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `program:agent-stays-as-configured` | A new or changed text, check, or profile sets, recommends, or checks only what one of the two lists names, or what protects the state, the messages, and the sockets of the program. A new need has its entry, with what needs it |
