# Sandbox Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`sandbox:profile-adds-a-sandbox` — A file adds a sandbox](#sandboxprofile-adds-a-sandbox--a-file-adds-a-sandbox)
  - [`sandbox:sandbox-comes-from-the-configuration` — Only the user picks the sandbox](#sandboxsandbox-comes-from-the-configuration--only-the-user-picks-the-sandbox)
  - [`sandbox:no-start-without-the-sandbox` — A session never starts without its sandbox](#sandboxno-start-without-the-sandbox--a-session-never-starts-without-its-sandbox)
  - [`sandbox:commands-work-the-same-inside` — The commands are the same inside and outside](#sandboxcommands-work-the-same-inside--the-commands-are-the-same-inside-and-outside)
  - [`sandbox:needs-are-few-and-printed` — The program states what a sandbox must open](#sandboxneeds-are-few-and-printed--the-program-states-what-a-sandbox-must-open)
  - [`sandbox:folders-exist-before-the-start` — The folders exist before the sandbox starts](#sandboxfolders-exist-before-the-start--the-folders-exist-before-the-sandbox-starts)
  - [`sandbox:sandbox-is-checked-from-inside` — A check from the inside names what is closed](#sandboxsandbox-is-checked-from-inside--a-check-from-the-inside-names-what-is-closed)

<!--TOC-->

## Purpose

How a session runs inside a tool that limits what its agent can reach. The program works beside any such tool and builds none. The service that a session talks to belongs to `SPEC-service.md`, and the agent inside belongs to `SPEC-agents.md`. The profile, the needs, and the commands are in [the interface contract](./SPEC-sandbox/interface-contract.md).

## Requirements

### `sandbox:profile-adds-a-sandbox` — A file adds a sandbox

When the user adds or replaces a sandbox profile in the configuration folder, the program MUST start sessions inside that tool with no other change.

The program ships the profiles `agents-bunker`, `bubblewrap`, and `none`.

#### Scenario: A tool of the company

- GIVEN a tool `cage` that runs a command given after `--`
- WHEN the user writes `sandboxes/cage.toml` and sets it for `shop`
- THEN each new session of `shop` runs inside `cage`

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::profile_adds_a_sandbox)'`

### `sandbox:sandbox-comes-from-the-configuration` — Only the user picks the sandbox

When a session opens, the program MUST take the sandbox from the rank in the project, else from the project, else from the rank, else from `sandbox.default`.

If a session asks for another sandbox, the program refuses. Only the user can pass `--sandbox`.

#### Scenario: A captain opens a worker without its sandbox

- GIVEN `shop` uses `agents-bunker`
- WHEN its captain runs `agents-army open worker --sandbox none`
- THEN no session opens, and the error says that only the user picks the sandbox

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::sandbox_comes_from_the_configuration)'`

### `sandbox:no-start-without-the-sandbox` — A session never starts without its sandbox

If the sandbox of a session is missing or fails to start, then the program MUST open no session, and show the error of the tool.

#### Scenario: The tool was removed

- GIVEN `shop` uses `agents-bunker`, which is no longer on the host
- WHEN a captain starts a worker from a task
- THEN no agent runs, the task is `todo`, and the error names the missing tool

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::no_start_without_the_sandbox)'`

### `sandbox:commands-work-the-same-inside` — The commands are the same inside and outside

While a session runs inside a sandbox, the program MUST give each command of a session the same result as outside one, when the sandbox opens the needs of that command.

#### Scenario: A worker reports from the inside

- GIVEN a worker inside `bubblewrap`
- WHEN it runs `agents-army task report --result -`
- THEN its task is in `review`, as for a worker with no sandbox

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::commands_work_the_same_inside)'`

### `sandbox:needs-are-few-and-printed` — The program states what a sandbox must open

When a caller asks for the needs, the program MUST print each folder, socket, and variable that a session needs, with its reason and whether it needs writing.

A session needs the folder of its own socket, its own scratch folder, and the program itself. A session that writes scripts in Python also needs the folder of the script environment, for reading only, which the output marks as `for scripts in Python`. The commands of the program need no `uv`, no network, and no other part of the state. What the agent itself needs, such as the network to its model, belongs to the agent.

#### Scenario: A user writes a profile for an unknown tool

- GIVEN a user with a tool that the program does not know
- WHEN the user runs `agents-army sandbox needs`
- THEN the output lists every entry that the profile must open, and the commands of the program need nothing else

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::needs_are_few_and_printed)'`

### `sandbox:folders-exist-before-the-start` — The folders exist before the sandbox starts

Before the program starts a sandbox, it MUST create the folder of the socket and the scratch folder of that session, and set the variables that name them.

#### Scenario: A tool that refuses a missing folder

- GIVEN a sandbox that stops when a folder to open does not exist
- WHEN a new worker opens
- THEN the sandbox starts, because both folders are there

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::folders_exist_before_the_start)'`

### `sandbox:sandbox-is-checked-from-inside` — A check from the inside names what is closed

When `agents-army doctor sandbox` runs inside a sandbox, the program MUST try each need, and name each one that does not work.

It also names each part of the state that is open and that no session needs.

#### Scenario: The socket is closed

- GIVEN a profile that forgets the folder of the socket
- WHEN the user runs the check inside that sandbox
- THEN the output names the folder, and says that no command of a session works without it

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::sandbox_is_checked_from_inside)'`
