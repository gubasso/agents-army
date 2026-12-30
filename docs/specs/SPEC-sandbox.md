# Sandbox Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`sandbox:commands-work-the-same-inside` — The commands are the same inside and outside](#sandboxcommands-work-the-same-inside--the-commands-are-the-same-inside-and-outside)
  - [`sandbox:needs-are-few-and-printed` — The program states what a sandbox must open](#sandboxneeds-are-few-and-printed--the-program-states-what-a-sandbox-must-open)
  - [`sandbox:folders-exist-before-the-start` — The folders exist before the agent starts](#sandboxfolders-exist-before-the-start--the-folders-exist-before-the-agent-starts)
  - [`sandbox:sandbox-is-checked-from-inside` — A check from the inside names what is closed](#sandboxsandbox-is-checked-from-inside--a-check-from-the-inside-names-what-is-closed)

<!--TOC-->

## Purpose

What a session needs when its agent runs inside a tool that limits what it can reach. The command of an agent can start any such tool, by `SPEC-agents.md`, and the program builds none and prefers none. The service that a session talks to belongs to `SPEC-service.md`. The needs and the commands are in [the interface contract](./SPEC-sandbox/interface-contract.md).

## Requirements

### `sandbox:commands-work-the-same-inside` — The commands are the same inside and outside

While a session runs inside a sandbox, the program MUST give each command of a session the same result as outside one, when the sandbox opens the needs of that command.

A file or a worktree that the sandbox closes stays closed for the command, by `service:file-is-read-as-the-caller` and `handoff:state-is-recorded`.

#### Scenario: A worker reports from the inside

- GIVEN a worker whose agent runs inside a sandbox
- WHEN it runs `agents-army task report --result -`
- THEN its task is in `review`, as for a worker with no sandbox

#### Scenario: A sandbox that hides the agent from the command

- GIVEN an idle captain, whose `agents-army message wait` runs with a list of processes of its own that does not show the agent
- WHEN the service restarts, and a worker then sends the captain a message
- THEN the command waits until the message comes, and prints it

#### Scenario: The agent ends, and its hidden command stays

- GIVEN the same captain with a waiting command, and a stopped service
- WHEN the agent ends and the command stays, the service starts, the user resumes the captain, and a worker sends it a message
- THEN the earlier command ends with 0 and prints nothing, and the new process gets the message

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::commands_work_the_same_inside)'`

### `sandbox:needs-are-few-and-printed` — The program states what a sandbox must open

When a caller asks for the needs, the program MUST print each folder, socket, and variable that a session needs, with its reason and whether it needs writing.

A session needs the folder of its own socket, its own scratch folder, and the program itself. A session that writes scripts in Python also needs the folder of the script environment, for reading only, which the output marks as `for scripts in Python`. A session whose agent gets a plugin of the program also needs the folder of that plugin, for reading only, so that no session can change it. The same holds for the folder with the files of the rules, where the agent takes its rules from a file. The commands of the program need no `uv`, no network, and no other part of the state. A tool around the agent must also close each socket whose program starts other programs, such as the control socket of the terminal, because a command leaves the tool through it. What the agent itself needs, such as the network to its model, belongs to the agent.

#### Scenario: A user puts an agent into a tool

- GIVEN a user with a tool that limits an agent
- WHEN the user runs `agents-army sandbox needs`
- THEN the output lists everything that the tool must open, and the commands of the program need nothing else

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::needs_are_few_and_printed)'`

### `sandbox:folders-exist-before-the-start` — The folders exist before the agent starts

Before the program starts the command of an agent, it MUST create the folder of the socket and the scratch folder of that session, and set the variables that name them.

Both folders stay the same folders until the session ends, also when the service ends and starts again. A tool that opened them at the start then shows the new socket too.

#### Scenario: A tool that refuses a missing folder

- GIVEN a sandbox that stops when a folder to open does not exist
- WHEN a new worker opens
- THEN the sandbox starts, because both folders are there

#### Scenario: The service starts again

- GIVEN a running worker inside a sandbox that opened the folder of its socket at the start
- WHEN the service ends and starts again
- THEN the worker runs `agents-army whoami` with no new start

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::folders_exist_before_the_start)'`

### `sandbox:sandbox-is-checked-from-inside` — A check from the inside names what is closed

When a session runs `agents-army doctor sandbox`, the program MUST try each need, and name each one that does not work.

It also names each part of the state and each socket of the program that is open and that no session needs, as a note and no failure. When the state is open for writing and the socket of the user is open too, the program says in one note that it found no limit for this session, and names these two open parts. It does not say that no sandbox exists, because it cannot know that. The check runs for a session when `AGENTS_ARMY_SOCKET` is set, also when that socket does not answer.

#### Scenario: The socket is closed

- GIVEN a sandbox that does not open the folder of the socket
- WHEN the session inside runs the check
- THEN the output names the folder, and says that no command of a session works without it

#### Scenario: The sandbox opens too much

- GIVEN a sandbox that opens the needs, and the socket of the user
- WHEN the session inside runs the check
- THEN a note names that socket, and the check ends with 0

#### Scenario: Nothing is closed

- GIVEN a session that can write the state and reach the socket of the user
- WHEN it runs the check
- THEN one note says that the check found no limit and names both, and the check ends with 0

Verify: `cargo nextest run --test acceptance -E 'test(=sandbox::sandbox_is_checked_from_inside)'`
