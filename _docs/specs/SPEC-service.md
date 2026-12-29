# Service Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`service:changes-at-one-moment-both-land` — Two changes at the same moment both land](#servicechanges-at-one-moment-both-land--two-changes-at-the-same-moment-both-land)
  - [`service:session-is-known-by-its-socket` — A session is known by its own socket](#servicesession-is-known-by-its-socket--a-session-is-known-by-its-own-socket)
  - [`service:file-is-read-as-the-caller` — A file is read with the access of the caller](#servicefile-is-read-as-the-caller--a-file-is-read-with-the-access-of-the-caller)
  - [`service:service-starts-nothing-of-a-session` — The service starts nothing that a session gives](#serviceservice-starts-nothing-of-a-session--the-service-starts-nothing-that-a-session-gives)
  - [`service:session-has-a-fixed-list` — A session has a fixed list of commands](#servicesession-has-a-fixed-list--a-session-has-a-fixed-list-of-commands)
  - [`service:request-runs-to-its-end` — An accepted request runs to its end](#servicerequest-runs-to-its-end--an-accepted-request-runs-to-its-end)
  - [`service:values-stay-values` — A value never becomes an option](#servicevalues-stay-values--a-value-never-becomes-an-option)
  - [`service:failure-loses-nothing` — A failure of the service loses nothing](#servicefailure-loses-nothing--a-failure-of-the-service-loses-nothing)
  - [`service:update-waits-for-the-scripts` — An update waits for the running scripts](#serviceupdate-waits-for-the-scripts--an-update-waits-for-the-running-scripts)
  - [`service:missing-service-is-named` — A missing service is named at once](#servicemissing-service-is-named--a-missing-service-is-named-at-once)
  - [`service:state-is-private` — The state belongs to the user alone](#servicestate-is-private--the-state-belongs-to-the-user-alone)
  - [`service:damaged-file-stops-only-itself` — A damaged file stops only its own part](#servicedamaged-file-stops-only-itself--a-damaged-file-stops-only-its-own-part)

<!--TOC-->

## Purpose

The one background process that holds the state of the program, serves the commands, keeps the scripts running, and sends the notifications. How it is installed belongs to `SPEC-setup.md`. The sockets and the commands of a session are in [the interface contract](./SPEC-service/interface-contract.md).

## Requirements

### `service:changes-at-one-moment-both-land` — Two changes at the same moment both land

When two commands change the state at the same moment, the program MUST keep both changes, or refuse one of them with its cause.

#### Scenario: Two captains at the same moment

- GIVEN two captains that each add a task in the same second
- WHEN both commands end
- THEN both tasks exist, and neither command failed

Verify: `cargo nextest run --test acceptance -E 'test(=service::changes_at_one_moment_both_land)'`

### `service:session-is-known-by-its-socket` — A session is known by its own socket

When a request arrives on the socket of a session, the program MUST treat it as a request of that session, whatever else the request says.

Each session has its own socket, which `AGENTS_ARMY_SOCKET` names, and a sandbox opens only that one. The socket is the only identity of a session.

#### Scenario: A worker claims to be the general

- GIVEN a worker inside a sandbox
- WHEN it sets `AGENTS_ARMY_SOCKET` to the path of the general and runs `agents-army retire captain-shop`
- THEN the command fails, because that socket is not open to the worker

Verify: `cargo nextest run --test acceptance -E 'test(=service::session_is_known_by_its_socket)'`

### `service:file-is-read-as-the-caller` — A file is read with the access of the caller

When a command takes a file, the program MUST read it with the access of the caller, and refuse a file that the caller cannot read.

The command reads the file and sends its content. The service opens no file that a call names, except to compare a script with its checked copy, by `scripts:runs-exactly-as-checked`, and it shows nothing of that file. The command also writes each file that the program makes in a folder of the caller, with the access of the caller. An error about a file that the call did not send names the path and the line, and never shows its text.

The file of a conversation counts only when it is a plain file below the folder that `conversation.files` names before its first `*` or `{conversation}`, with no link on the way from there. An id of a conversation with a `/` or a `*` is refused.

#### Scenario: A brief with a private key

- GIVEN a session in a sandbox that closes `~/.ssh`
- WHEN it adds `~/.ssh/id_ed25519` to a handoff
- THEN the command fails, and no copy exists

#### Scenario: A tool around the agent closes the file

- GIVEN a session whose agent runs inside a tool that closes `~/.ssh`
- WHEN it runs `agents-army handoff add ~/.ssh/id_ed25519 --shows key`
- THEN the command fails, and no copy of the file exists

Verify: `cargo nextest run --test acceptance -E 'test(=service::file_is_read_as_the_caller)'`

### `service:service-starts-nothing-of-a-session` — The service starts nothing that a session gives

The service MUST start no code that a session gives, and no program that a folder of a project or of a session names, except a script that the user started.

The command that a session calls runs such code itself, or reads such a folder, and sends the result. So the limits of the session hold, also when a tool around its agent sets them. The service runs `git` only in its own state folder, for `inbox:history-is-kept`, with no hook, no file monitor, and no configuration of the user. The programs that the configuration folder names are those of the user.

For the root of a project, the default branch, the changes of the watched files, and the changes since a handoff, the program reads the repository only in ways that start no program of that repository. The same holds for the dashboard and for `agents-army run`.

#### Scenario: A repository that names a program

- GIVEN a worker whose repository sets `core.fsmonitor` to a program that writes the id of its parent process
- WHEN the worker runs `agents-army handoff check`, and the user opens the dashboard
- THEN the state of the handoff lists the uncommitted changes, and neither the service nor the dashboard started that program

Verify: `cargo nextest run --test acceptance -E 'test(=service::service_starts_nothing_of_a_session)'`

### `service:session-has-a-fixed-list` — A session has a fixed list of commands

If a session asks for a command outside the list of the contract, then the program MUST refuse it and run nothing.

#### Scenario: A session starts a script

- GIVEN a waiting script
- WHEN a session sends the command `run` on its socket
- THEN the script waits on, and the error says that only the user can do this

Verify: `cargo nextest run --test acceptance -E 'test(=service::session_has_a_fixed_list)'`

### `service:request-runs-to-its-end` — An accepted request runs to its end

When a caller goes away after its request was accepted, the program MUST finish the request.

#### Scenario: A captain restarts itself through its superior

- GIVEN the general restarts a captain, and the terminal of the general closes
- WHEN the restart is half done
- THEN the captain runs again in its new process

Verify: `cargo nextest run --test acceptance -E 'test(=service::request_runs_to_its_end)'`

### `service:values-stay-values` — A value never becomes an option

If a scope, a name, a rank, or a desktop starts with `-`, then the program MUST refuse it, and pass each other value as a value to each program that it starts.

In a command, such a value is a wrong use, and the refusal ends with 2. A desktop that the configuration gives is a mistake in the configuration. It stops each session that needs it, and that opening ends with 78, by `places:unknown-desktop-opens-nothing`. The text of a message can start with `-`.

#### Scenario: A scope that looks like an option

- GIVEN a session that opens an aide with the scope `--dangerous`
- WHEN it runs the command
- THEN the command ends with 2, the error names the scope, and no aide opens

#### Scenario: A message that looks like an option

- GIVEN a message with the text `--dangerous`
- WHEN it reaches its agent
- THEN the agent gets the text, and no option `--dangerous`

Verify: `cargo nextest run --test acceptance -E 'test(=service::values_stay_values)'`

### `service:failure-loses-nothing` — A failure of the service loses nothing

If the service ends without a stop, then the program MUST start again within five seconds with every change that a command reported as done.

No end of the service ends a window or anything in it, and none ends a session. That covers a stop, a restart, an update, a crash, and the removal of the service, also for a window with no session. This holds for each terminal profile, also where its command starts a new terminal, and the profile needs nothing for it. Only when the systemd of the user ends, such as at a logout, do the windows end with it. The commands of the sessions wait up to ten seconds for the service.

#### Scenario: An editor in a window of the program

- GIVEN no terminal that runs yet, and then a window that the program opens, with a session and an editor with unsaved text
- WHEN the service fails, and later an update restarts it
- THEN both run on each time, and the editor still holds its text

#### Scenario: The service is killed

- GIVEN a captain that added a task, and the service is killed a moment later
- WHEN the captain lists its tasks
- THEN the command waits for the new service, and the task is in the list

Verify: `cargo nextest run --test acceptance -E 'test(=service::failure_loses_nothing)'`

### `service:update-waits-for-the-scripts` — An update waits for the running scripts

When the user restarts the service for a new version, the program MUST start no other script, wait until the running scripts end, and then restart.

A script that the user starts during this wait joins the queue, and runs after the restart. A command of another version than the service names `agents-army service restart`, except a `message wait` that started before the update, which goes on.

When the service gets a stop in another way, such as from systemd, it first ends each running script, as `scripts:stop-ends-only-one-script` says for a stop of the user. The session of the script gets the result when the service runs again, and the queue goes on by `queue:restart-empties-the-queue`. Such a stop ends only the scripts. The windows, with everything in them, and the sessions run on, by `service:failure-loses-nothing`.

#### Scenario: A long backup runs

- GIVEN a new version, and a script that copies a disk
- WHEN the user restarts the service
- THEN the output names the script that it waits for, and the copy ends first

#### Scenario: The user stops the unit

- GIVEN a running script, a script in the queue that does not need it, and a window of the program with a session and an editor
- WHEN the user runs `systemctl --user stop agents-army`, and later starts the unit again
- THEN no process of the first script is left after the stop, and the session and the editor run on. After the start, the session of the first script gets the result `interrupted` one time, and the second script runs

Verify: `cargo nextest run --test acceptance -E 'test(=service::update_waits_for_the_scripts)'`

### `service:missing-service-is-named` — A missing service is named at once

If the service does not run and does not start, then the program MUST end each command with the cause and the next step.

`agents-army message wait` is the exception: it tries again until its agent ends.

#### Scenario: The unit is not installed

- GIVEN a host where the user did not run the setup
- WHEN the user runs `agents-army list`
- THEN the command ends within ten seconds, and names `agents-army setup`

Verify: `cargo nextest run --test acceptance -E 'test(=service::missing_service_is_named)'`

### `service:state-is-private` — The state belongs to the user alone

The program MUST create each file and folder of its state and each socket so that no other user of the host can read them.

#### Scenario: A host with two users

- GIVEN a second user on the host
- WHEN that user opens the folder of the state or a socket
- THEN the system refuses the access

Verify: `cargo nextest run --test acceptance -E 'test(=service::state_is_private)'`

### `service:damaged-file-stops-only-itself` — A damaged file stops only its own part

If one file of the state cannot be read, then the program MUST name it, leave it unchanged, and keep the rest usable.

#### Scenario: One broken task file

- GIVEN two captains, and the task file of the first one is cut in the middle
- WHEN the second captain lists its tasks
- THEN the list shows, and `agents-army doctor service` names the broken file

Verify: `cargo nextest run --test acceptance -E 'test(=service::damaged_file_stops_only_itself)'`
