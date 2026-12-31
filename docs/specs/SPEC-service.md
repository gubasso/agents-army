# Service Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`service:changes-at-one-moment-both-land` — Two changes at the same moment both land](#servicechanges-at-one-moment-both-land--two-changes-at-the-same-moment-both-land)
  - [`service:soldier-is-known-by-its-socket` — A soldier is known by its own socket](#servicesoldier-is-known-by-its-socket--a-soldier-is-known-by-its-own-socket)
  - [`service:file-is-read-as-the-caller` — A file is read with the access of the caller](#servicefile-is-read-as-the-caller--a-file-is-read-with-the-access-of-the-caller)
  - [`service:service-starts-nothing-of-a-soldier` — The service starts nothing that a soldier gives](#serviceservice-starts-nothing-of-a-soldier--the-service-starts-nothing-that-a-soldier-gives)
  - [`service:soldier-has-a-fixed-list` — A soldier has a fixed list of commands](#servicesoldier-has-a-fixed-list--a-soldier-has-a-fixed-list-of-commands)
  - [`service:request-runs-to-its-end` — An accepted request runs to its end](#servicerequest-runs-to-its-end--an-accepted-request-runs-to-its-end)
  - [`service:values-stay-values` — A value never becomes an option](#servicevalues-stay-values--a-value-never-becomes-an-option)
  - [`service:failure-loses-nothing` — A failure of the service loses nothing](#servicefailure-loses-nothing--a-failure-of-the-service-loses-nothing)
  - [`service:update-waits-for-the-scripts` — An update waits for the running scripts](#serviceupdate-waits-for-the-scripts--an-update-waits-for-the-running-scripts)
  - [`service:missing-service-is-named` — A missing service is named at once](#servicemissing-service-is-named--a-missing-service-is-named-at-once)
  - [`service:state-is-private` — The state belongs to the user alone](#servicestate-is-private--the-state-belongs-to-the-user-alone)
  - [`service:damaged-file-stops-only-itself` — A damaged file stops only its own part](#servicedamaged-file-stops-only-itself--a-damaged-file-stops-only-its-own-part)

<!--TOC-->

## Purpose

The one background process that holds the state of the program, serves the commands, keeps the scripts running, and sends the notifications. How it is installed belongs to `SPEC-setup.md`. The sockets and the commands of a soldier are in [the interface contract](./SPEC-service/interface-contract.md).

## Requirements

### `service:changes-at-one-moment-both-land` — Two changes at the same moment both land

When two commands change the state at the same moment, the program MUST keep both changes, or refuse one of them with its cause.

#### Scenario: Two captains at the same moment

- GIVEN two captains that each add a task in the same second
- WHEN both commands end
- THEN both tasks exist, and neither command failed

Verify: `cargo nextest run --test acceptance -E 'test(=service::changes_at_one_moment_both_land)'`

### `service:soldier-is-known-by-its-socket` — A soldier is known by its own socket

When a request arrives on the socket of a soldier, the program MUST treat it as a request of that soldier, whatever else the request says.

Each soldier has its own socket, which `AGENTS_ARMY_SOCKET` names. A sandbox must open only that one. The socket is the only identity of a soldier. An agent that can open each socket of the user can act as each soldier, because a soldier that names the socket of another one is that soldier. This holds with no sandbox, and also in a sandbox that closes files and leaves the sockets open. `agents-army doctor sandbox` names each open socket. An agent can also set `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `PATH`, and the variables of git and of the loader for a command that it runs. The command then still has only the access of that agent. So where the sockets are open, the ranks guide agents that work together, and they are no wall between them.

#### Scenario: A worker claims to be the general

- GIVEN a worker inside a sandbox that opens only its own socket
- WHEN it sets `AGENTS_ARMY_SOCKET` to the path of the general and runs `agents-army retire captain-shop`
- THEN the command fails, because that socket is not open to the worker

Verify: `cargo nextest run --test acceptance -E 'test(=service::soldier_is_known_by_its_socket)'`

### `service:file-is-read-as-the-caller` — A file is read with the access of the caller

When a command takes a file, the program MUST read it with the access of the caller, and refuse a file that the caller cannot read.

The command reads the file and sends its content. The service opens no file that a call names, except to compare a script with its checked copy, by `scripts:runs-exactly-as-checked`, and it shows nothing of that file. The files of a handoff are the second exception. The command also writes each file that the program makes in a folder of the caller, with the access of the caller. An error about a file that the call did not send names the path and the line, and never shows its text.

An event changes the conversation of its soldier only when the new one is its own. The interface contract says when that is, and what still counts from another one.

Where a request names a file of the state, in each command, the service compares the text with the names that it holds for that item, such as the files of a handoff. It makes no path from such a name. It refuses each value that is no such name, such as one with `..`, an absolute path, or a link. A name for a new file, such as with `agents-army handoff add`, is the last part of its path. The service refuses a name that holds `/` or is `.` or `..`. It opens only a plain file, and follows no link.

In the scratch folder and in the folder of the socket of a soldier, the service follows no link, also not for a folder on the way below them. It writes each file there as a new one and puts it in the place of the old one in one step, so a link there is replaced and its target stays. When it deletes a scratch folder, it deletes a link and never its target. This limit covers these two folders only, also where a soldier can write in more folders. So a configuration that the user keeps as links counts, and so does a worktree with a git file that is a link.

#### Scenario: A brief with a private key

- GIVEN a soldier in a sandbox that closes `~/.ssh`
- WHEN it adds `~/.ssh/id_ed25519` to a handoff
- THEN the command fails, and no copy exists

#### Scenario: A name that leaves the handoff

- GIVEN a soldier in a sandbox that closes `~/.ssh`
- WHEN it runs `agents-army handoff show --file ../../../../../.ssh/id_ed25519`
- THEN the command fails and shows nothing of the file

#### Scenario: A tool around the agent closes the file

- GIVEN a soldier whose agent runs inside a tool that closes `~/.ssh`
- WHEN it runs `agents-army handoff add ~/.ssh/id_ed25519 --shows key`
- THEN the command fails, and no copy of the file exists

#### Scenario: A link in place of a file of the program

- GIVEN a worker whose `failures.log` in its scratch folder is a link to a file of the user
- WHEN the service starts
- THEN the file of the user has its old text, and no line of it stands in the log of the service

#### Scenario: The conversation of the general

- GIVEN a worker in a sandbox that closes the conversations of other soldiers
- WHEN it runs `agents-army event started` with the id of the conversation of the general, and refreshes
- THEN its handoff holds its own conversation, and nothing of the one of the general

#### Scenario: An earlier generation of the general

- GIVEN a worker, and the conversation of the general before its last refresh
- WHEN the worker runs `agents-army event started` with the id of that conversation, and refreshes
- THEN its handoff holds nothing of that conversation

#### Scenario: Two conversations that the user had by hand

- GIVEN a worker, a conversation that the user began last week by hand and whose file changed after the start of the worker, and one that the user began and ended by hand after that start
- WHEN the worker runs `agents-army event started` with the id of each one
- THEN the worker keeps its own conversation, and stderr names `agents-army adopt --conversation` each time

#### Scenario: An old conversation in an agent of the user

- GIVEN an agent that the user started by hand to continue a conversation from last week
- WHEN its agent sends the event `started`, a turn ends, and the user adopts it as a worker
- THEN the worker goes on with that conversation

#### Scenario: An agent of the user in the conversation of a running soldier

- GIVEN `captain-shop` runs, and the user continued its conversation by hand in a second terminal
- WHEN the user adopts that agent
- THEN the adoption is refused and names `captain-shop`, and both agents run on

#### Scenario: An agent of the user in an earlier conversation

- GIVEN a retired captain that refreshed once, and an agent in which the user continued its first conversation by hand
- WHEN the user adopts that agent, and then resumes the retired captain
- THEN the adopted soldier has the first conversation, and the captain comes back with its second one

#### Scenario: An earlier conversation that went to another soldier

- GIVEN `captain-shop` in its second generation, and a worker that the user adopted with its first conversation
- WHEN the user opens the first conversation inside the agent of `captain-shop`, and does it again after the worker refreshed
- THEN the program keeps the second conversation for `captain-shop` each time, and the worker keeps its own

#### Scenario: A resume while the conversation runs in another agent

- GIVEN an ended `captain-shop`, and an agent that the user started by hand with its conversation
- WHEN the user runs `agents-army resume captain-shop`
- THEN no process starts, the error names that agent, and the agent runs on

#### Scenario: A resume after a week

- GIVEN an ended captain whose conversation has its last text from last week
- WHEN the user resumes it, and its agent sends the event `started`
- THEN the captain has the same conversation as before

#### Scenario: A turn in the conversation of another soldier

- GIVEN `captain-shop`, in whose agent the user continued the conversation of the ended `captain-blog`
- WHEN the turn there ends, and the user runs `agents-army resume captain-blog`
- THEN `captain-shop` is `idle`, still has its own conversation, and runs on. No process starts, and the error names `captain-shop`

Verify: `cargo nextest run --test acceptance -E 'test(=service::file_is_read_as_the_caller)'`

### `service:service-starts-nothing-of-a-soldier` — The service starts nothing that a soldier gives

The service MUST start no code that a soldier gives, and no program that a folder of a project or of a soldier names, except a script that the user started.

The program file itself, which the user put on the path, is no such program. The command that a soldier calls runs such code itself, or reads the changes of its worktrees, and sends the result. So the limits of the soldier hold, also when a tool around its agent sets them. The service runs `git` only in its own state folder, for `inbox:history-is-kept`, with no hook, no file monitor, and no configuration of the user. The programs that the configuration folder names are those of the user. For the root of a project, the default branch, the changes of the watched files, and the changes since a handoff, the program reads the repository only in ways that start no program of that repository. The same holds for the dashboard and for `agents-army run`.

The service looks at such a folder with the access of the user, and it follows the git files there to the folders that they name. So a soldier can open an agent in a folder that its own sandbox closes, with each entry of `agents:command-comes-only-from-the-list`. It can also learn if such a folder exists, if it is a repository, and where its root is, and it can read the values and the rules that the user wrote for that project. For a repository that it puts into its task file, it learns the commits and the paths of the changes too. No command shows the content of a file there. This is a known risk, because the program is no jail.

#### Scenario: A repository that names a program

- GIVEN a worker whose repository sets `core.fsmonitor` to a program that writes the id of its parent process
- WHEN the worker runs `agents-army handoff check`, and the user opens the dashboard
- THEN the state of the handoff lists the uncommitted changes, and neither the service nor the dashboard started that program

Verify: `cargo nextest run --test acceptance -E 'test(=service::service_starts_nothing_of_a_soldier)'`

### `service:soldier-has-a-fixed-list` — A soldier has a fixed list of commands

If a soldier asks for a command outside the list of the contract, then the program MUST refuse it and run nothing.

#### Scenario: A soldier starts a script

- GIVEN a waiting script
- WHEN a soldier sends the command `run` on its socket
- THEN the script waits on, and the error says that only the user can do this

Verify: `cargo nextest run --test acceptance -E 'test(=service::soldier_has_a_fixed_list)'`

### `service:request-runs-to-its-end` — An accepted request runs to its end

When a caller goes away after its request was accepted, the program MUST finish the request. A request counts as accepted when the service confirmed it while its command still waited. A request that was not accepted changes nothing, also when the service goes on after its command ended, such as at the limit of ten seconds or by Ctrl-C.

#### Scenario: A captain restarts itself through its superior

- GIVEN the general restarts a captain, and the terminal of the general closes
- WHEN the restart is half done
- THEN the captain runs again in its new process

#### Scenario: A service hangs and then goes on

- GIVEN a service that hangs, and a message of a captain to its worker, whose command ended with the error
- WHEN the service goes on, and the captain sends the message again
- THEN the worker gets the message once

Verify: `cargo nextest run --test acceptance -E 'test(=service::request_runs_to_its_end)'`

### `service:values-stay-values` — A value never becomes an option

If a scope, a name, a rank, or a desktop starts with `-`, then the program MUST refuse it, and pass each other value as a value to each program that it starts.

In a command, such a value is a wrong use, and the refusal ends with 2. A desktop that the configuration gives is a mistake in the configuration. It stops each soldier that needs it, and that opening ends with 78, by `places:unknown-desktop-opens-nothing`. The text of a message can start with `-`.

#### Scenario: A scope that looks like an option

- GIVEN a soldier that opens an aide with the scope `--dangerous`
- WHEN it runs the command
- THEN the command ends with 2, the error names the scope, and no aide opens

#### Scenario: A message that looks like an option

- GIVEN a message with the text `--dangerous`
- WHEN it reaches its agent
- THEN the agent gets the text, and no option `--dangerous`

Verify: `cargo nextest run --test acceptance -E 'test(=service::values_stay_values)'`

### `service:failure-loses-nothing` — A failure of the service loses nothing

If the service ends without a stop, then the program MUST start again within five seconds with every change that a command reported as done.

While the program file of the unit is gone, the service does not run. Systemd gives up after some tries, and the unit counts as failed. When the file is back, the unit of the update, `agents-army service restart`, or the next login starts the service. No end of the service ends a session (the group of tabs of a project) or anything in it, and none ends a soldier. That covers a stop, a restart, an update, a crash, and the removal of the service, also for a session with no soldier. This holds for each terminal profile, also where its command starts a new terminal, and the profile needs nothing for it. Only when the systemd of the user ends, such as at a logout, do the sessions end with it. If that systemd does not answer, an opening in a tab opens nothing, ends with 1, and names it as the cause, also when the user started the service by hand.

#### Scenario: An editor in a session of the program

- GIVEN no terminal that runs yet, and then a session that the program opens, with a soldier and an editor with unsaved text
- WHEN the service fails, and later an update restarts it
- THEN both run on each time, and the editor still holds its text

#### Scenario: The service is killed

- GIVEN a captain that added a task, and the service is killed a moment later
- WHEN the captain lists its tasks
- THEN the command waits for the new service, and the task is in the list

Verify: `cargo nextest run --test acceptance -E 'test(=service::failure_loses_nothing)'`

### `service:update-waits-for-the-scripts` — An update waits for the running scripts

When the user or a change of the program file restarts the service for a new version, the program MUST start no other script, wait until the running scripts end, and then restart.

A script that the user starts during this wait joins the queue, and runs after the restart. During the wait, the dashboard and `agents-army run` say that a new version waits, and name the script. After the last script, the service also finishes each change that already started or ended the process of an agent, until the new process runs, such as an opening or a refresh whose earlier process ended, and begins no new one before its restart. A change that still waits for a person or an agent, such as a refresh before the end of its turn, does not hold the restart, and goes on after it. Only `--now` does not wait. In a running script, `agents-army service restart` ends at once with 1 and changes nothing, also with `--now`, because the restart waits for this script or ends it. The error names the script. If the user stops the service during the wait, the command ends with 1 and does not start it. `agents-army service restart` works with a service of each other version. Before it restarts the service, it runs `systemctl --user reset-failed agents-army.service agents-army-update.path agents-army-update.service`. So it also works right after systemd gave up on failed starts, and the start of the service then starts the watch again. If this call fails, the restart goes on. `agents-army setup` does the same before it starts the service. A command of another version than the service names `agents-army service restart`, or the newer version where `program:newer-state-is-refused` holds, except a `message wait` that started before the update, which goes on.

When the service gets a stop in another way, such as from systemd, it first ends each running script, as `scripts:stop-ends-only-one-script` says for a stop of the user. The soldier of the script gets the result when the service runs again, and the queue goes on by `queue:restart-empties-the-queue`. Such a stop ends only the scripts. The sessions, with everything in them, and the soldiers run on, by `service:failure-loses-nothing`.

#### Scenario: A long backup runs

- GIVEN a new version, and a script that copies a disk
- WHEN the user restarts the service
- THEN the output names the script that it waits for, and the copy ends first

#### Scenario: The user stops the unit

- GIVEN a running script, a script in the queue that does not need it, and a session of the program with a soldier and an editor
- WHEN the user runs `systemctl --user stop agents-army`, and later starts the unit again
- THEN no process of the first script is left after the stop, and the soldier and the editor run on. After the start, the soldier of the first script gets the result `interrupted` one time, and the second script runs

Verify: `cargo nextest run --test acceptance -E 'test(=service::update_waits_for_the_scripts)'`

### `service:missing-service-is-named` — A missing service is named at once

If the service does not run and does not start, then the program MUST end each command with the cause and the next step.

The service starts only through its unit in the systemd of the user, or with `agents-army service run`. Of the commands, only `agents-army setup` and `agents-army service restart` start the unit. Each other command that needs the service waits up to ten seconds for it, and never starts it. The error then names `agents-army service run` where no systemd of the user answers, else `agents-army setup` where the unit is missing, and else `agents-army service restart`. A service that runs and does not confirm in this time that it took the request counts as missing, and the error names `agents-army service restart --now`. Where no systemd of the user answers, it names these steps instead: `kill` for the process of the service, with its id where the program can tell it, `kill -KILL` if that process runs on, and then `agents-army service run`. There, `agents-army service restart` changes nothing, ends with 1, and names the same steps, or only the last one when no service runs. An error that names `kill` also says that each running script ends as `interrupted`. The answer itself can take longer. A soldier can use none of these three commands, also while no service runs, so its error says that the user has to run `agents-army doctor service`, which names the right one. A start of the unit with `systemctl --user` stays free, also for a soldier, because the service then has no limit of that soldier.

`agents-army message wait` is the exception: it tries again until its agent ends. Where a sandbox hides that agent, and no service takes its call for 24 hours, it ends with 1 and names both causes. `agents-army event` waits only where `AGENTS_ARMY_SOCKET` is set, as it is for each soldier, also behind a sandbox that hides the agent. With no service, it ends at once with 0 in every other agent. Where a service runs and does not confirm within one second that it took the event, it also ends with 0 there. In both cases, it prints the cause on stderr, and counts as no failure, because that agent works without the program. Its next event that the service takes counts again. By the same sign, `agents-army message wait` of an agent that is no soldier ends with 0 at once, also with no service.

#### Scenario: The unit is not installed

- GIVEN a host where the user did not run the setup
- WHEN the user runs `agents-army list`
- THEN the command ends within ten seconds, and names `agents-army setup`

#### Scenario: A soldier meets a stopped service

- GIVEN a worker, and a service that the user stopped
- WHEN the worker runs `agents-army list`, and then `agents-army service run`
- THEN both commands end with 1, the first error names `agents-army doctor service` for the user, and no service runs

#### Scenario: A computer with no systemd of the user

- GIVEN a container where no systemd of the user answers, and no service runs
- WHEN the user runs `agents-army list`
- THEN the command ends with 1, and names `agents-army service run`

Verify: `cargo nextest run --test acceptance -E 'test(=service::missing_service_is_named)' && cargo nextest run --bin agents-army -E 'test(=limits::missing_service_is_named)'`

### `service:state-is-private` — The state belongs to the user alone

The program MUST create each file and folder of its state and each socket so that no other user of the host can read them.

#### Scenario: A host with two users

- GIVEN a second user on the host
- WHEN that user opens the folder of the state or a socket
- THEN the system refuses the access

Verify: `cargo nextest run --test acceptance -E 'test(=service::state_is_private)'`

### `service:damaged-file-stops-only-itself` — A damaged file stops only its own part

If one file of the state cannot be read, then the program MUST name it, leave its content unchanged, and keep the rest usable.

The file also keeps its name, so its own part stays closed until a person repairs or moves it. The program gives a damaged file another name, and writes a new one in its place, only where a contract says how it finds the right content. Today that is only the record of the last number of a letter, by the contract of `SPEC-inbox.md`. The program never does so with a file that a person also writes, such as a task file. A file that the program makes from other content before each use, such as the file of the rules or the folder of a plugin, is no such case: the program writes it again as always.

#### Scenario: One broken task file

- GIVEN two captains, and the task file of the first one is cut in the middle
- WHEN the second captain lists its tasks
- THEN the list shows, and `agents-army doctor service` names the broken file

#### Scenario: The same record is damaged twice

- GIVEN a stopped service, the messages `m1` to `m7`, and a damaged record of the letter `m`
- WHEN the service starts and a soldier sends a message, the new record is damaged during a second stop, and a soldier sends one more message after the next start
- THEN the two messages are `m8` and `m9`, and both damaged files stand beside the record with their content, under two names

Verify: `cargo nextest run --test acceptance -E 'test(=service::damaged_file_stops_only_itself)'`
