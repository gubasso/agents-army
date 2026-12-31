# Setup Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`setup:setup-shows-before-it-writes` — Nothing is written before it was shown](#setupsetup-shows-before-it-writes--nothing-is-written-before-it-was-shown)
  - [`setup:existing-file-stays` — An existing file stays](#setupexisting-file-stays--an-existing-file-stays)
  - [`setup:setup-can-only-print` — The setup can only print](#setupsetup-can-only-print--the-setup-can-only-print)
  - [`setup:setup-ends-with-a-running-service` — The setup ends with a check](#setupsetup-ends-with-a-running-service--the-setup-ends-with-a-check)
  - [`setup:update-restarts-the-service` — An update restarts the service](#setupupdate-restarts-the-service--an-update-restarts-the-service)
  - [`setup:second-setup-changes-nothing` — A second setup changes nothing](#setupsecond-setup-changes-nothing--a-second-setup-changes-nothing)
  - [`setup:removal-keeps-the-work` — A removal keeps the files of the user](#setupremoval-keeps-the-work--a-removal-keeps-the-files-of-the-user)
  - [`setup:removal-works-without-the-program` — A script removes everything](#setupremoval-works-without-the-program--a-script-removes-everything)

<!--TOC-->

## Purpose

How the program gets ready on a host, with no other tool that manages the configuration. The checks after it belong to `SPEC-doctor.md`. The steps and the files are in [the interface contract](./SPEC-setup/interface-contract.md).

## Requirements

### `setup:setup-shows-before-it-writes` — Nothing is written before it was shown

When the user runs the setup, the program MUST show each file and each command first, and ask once before it does them.

The completion file shows as its path and the command that prints it, because the output of that command is the whole content.

Each file of a skill shows as its path and `agents-army skill show <skill>`, for the same reason. The interface contract says which agents get the skills. Before the question, the program names the skills, says how a user goes without them, and says that the service later replaces each one that the user did not change.

#### Scenario: The user says no

- GIVEN a new host
- WHEN the user runs `agents-army setup` and answers no
- THEN no file and no unit exists

Verify: `cargo nextest run --test acceptance -E 'test(=setup::setup_shows_before_it_writes)'`

### `setup:existing-file-stays` — An existing file stays

If a file of the setup exists with another content, then the program MUST keep it, show the difference, and go on with the others.

#### Scenario: A configuration from another host

- GIVEN the user copied an own `config.toml` to the new host
- WHEN the user runs the setup
- THEN that file is unchanged, and the service is installed

Verify: `cargo nextest run --test acceptance -E 'test(=setup::existing_file_stays)'`

### `setup:setup-can-only-print` — The setup can only print

When the user runs the setup with `--print`, the program MUST print each file with its path, and write nothing.

#### Scenario: A user with a configuration manager

- GIVEN a user who keeps all such files in a repository of their own
- WHEN the user runs `agents-army setup --print`
- THEN the output holds the unit of the service and the starter configuration, and the host is unchanged

Verify: `cargo nextest run --test acceptance -E 'test(=setup::setup_can_only_print)'`

### `setup:setup-ends-with-a-running-service` — The setup ends with a check

When the setup wrote its files, the program MUST start the service, run every check, and print the first command for the user.

Each unit names the program by the path at which a new login shell of the user finds it, by the interface contract. If that shell does not find the running program at a path that stays, the setup writes nothing, ends with 1, and names the paths and the next step.

#### Scenario: A first day

- GIVEN a host with an agent that is logged in
- WHEN the user runs the setup and answers yes
- THEN the service runs, the checks show, and the last line names `agents-army`

#### Scenario: Only Codex is on the host

- GIVEN a host with Codex, no Claude Code, and no `agents.list`
- WHEN the user runs the setup and answers yes
- THEN no skill is installed, and one line says so and names `agents-army skill land --agent <id>`

#### Scenario: The program is not in the PATH

- GIVEN the program in a folder for downloads, and a new login shell that finds no `agents-army`
- WHEN the user runs it there with `setup --yes`
- THEN it ends with 1, names its own path and the missing folder in `PATH`, and no file and no unit exists

Verify: `cargo nextest run --test acceptance -E 'test(=setup::setup_ends_with_a_running_service)'`

### `setup:update-restarts-the-service` — An update restarts the service

When another file takes the place of the program file of the unit, or its content changes, the units of the setup MUST restart the service with the command `agents-army service restart` of the new file, except when the user stopped the service.

Systemd watches the file, and nothing polls. The restart follows `service:update-waits-for-the-scripts`. If the new file does not start as a program, no restart begins, and the old service runs on. After a failure of the service, a new file starts it again. This holds for a program in each folder, also behind a link that stays the same, such as one into a build folder of a project.

An update that only gives a link on the path a new target is no such change and restarts nothing, such as with a profile of Nix. The old service then runs on until the user runs `agents-army service restart`, or their configuration does it.

#### Scenario: The user installs a new version

- GIVEN a service that runs, and a running script
- WHEN the user installs a new version and does nothing else
- THEN the script ends first, and then the service of the new version runs

#### Scenario: The user stopped the service

- GIVEN a service that the user stopped with `systemctl --user stop agents-army`
- WHEN the user installs a new version
- THEN no service runs until the user starts it

#### Scenario: A build that does not start

- GIVEN a service that runs, and a new program file that does not start
- WHEN that file takes the place of the program
- THEN the old service runs on, and each script runs on

#### Scenario: An update with a profile of Nix

- GIVEN a service that runs, and a program from a profile of Nix
- WHEN the user updates the profile, and then runs `agents-army list`
- THEN the old service still runs, and the output names `agents-army service restart`

Verify: `cargo nextest run --test acceptance -E 'test(=setup::update_restarts_the_service)'`

### `setup:second-setup-changes-nothing` — A second setup changes nothing

When everything is in place, the program MUST say so and change nothing.

A skill that the user removed is no missing part, and the program does not write it again. An older one that nobody edited is none either, because the service renews it.

#### Scenario: Once more

- GIVEN a finished setup
- WHEN the user runs `agents-army setup` again
- THEN the output says that all is in place, with no question

#### Scenario: A user who wants no skills

- GIVEN a finished setup, after which the user deleted the folder of each skill
- WHEN the user runs `agents-army setup` again, and then restarts the service
- THEN the output says that all is in place, and no skill is there

Verify: `cargo nextest run --test acceptance -E 'test(=setup::second_setup_changes_nothing)'`

### `setup:removal-keeps-the-work` — A removal keeps the files of the user

When the user runs `agents-army uninstall`, the program MUST stop and remove its service, and keep the configuration and the state, with a line that names both folders.

It deletes only a file that nobody edited, such as the unit or a file of a skill, and names each one that stays.

The program first names what it stops and deletes, and each soldier and script that runs. It then asks, except with `--yes`. If a unit whose file is there does not stop, the program deletes nothing and ends with 1.

#### Scenario: The user tries another program

- GIVEN a host with ten retired soldiers and no running one
- WHEN the user runs `agents-army uninstall` and answers yes
- THEN the unit is gone, and the two folders are still there

#### Scenario: The user edited a skill

- GIVEN the installed skills, of which the user edited `agents-army-tasks`
- WHEN the user runs `agents-army uninstall` and answers yes
- THEN `agents-army-tasks` is there and named, and each other skill is gone

#### Scenario: The user edited the unit

- GIVEN a service that runs, and a unit that the user edited
- WHEN the user runs `agents-army uninstall` and answers yes
- THEN no service runs, the next login starts none, and the unit is there and named

#### Scenario: The service does not stop

- GIVEN a service that systemd does not stop
- WHEN the user runs `agents-army uninstall` and answers yes
- THEN it ends with 1 and names the unit, and each file is still there

Verify: `cargo nextest run --test acceptance -E 'test(=setup::removal_keeps_the_work)'`

### `setup:removal-works-without-the-program` — A script removes everything

When the user runs the uninstall script, the script MUST stop and remove the service, delete each file that the program wrote and nobody edited, and remove the program where it can tell how it was installed, also when the program is gone.

The setup writes the script. It shows what it will do, says that each running script ends, and asks once. The agents and what runs in their tabs go on. It keeps the configuration, the state, and each edited file, and names them. Where a configuration of Nix or the user put the program there, or no sign tells the way, the program stays, and the script names its path. It uses no `sudo`.

#### Scenario: The program is gone

- GIVEN a finished setup, an edited skill `agents-army-tasks`, and a program that the user deleted
- WHEN the user runs the script and answers yes
- THEN the unit, each other skill, and the script are gone, and the output names `agents-army-tasks` and the folders of the configuration and the state, which are still there

#### Scenario: The program belongs to another tool

- GIVEN a finished setup with the program from the configuration of NixOS
- WHEN the user runs the script and answers yes
- THEN the service is gone, the program is still there, and the output names its path and says to remove it in that configuration

#### Scenario: The user put the program there by hand

- GIVEN a finished setup with a program that the user copied into a folder of `PATH`
- WHEN the user runs the script and answers yes
- THEN the service and the script are gone, the program is still there, and the output names its path

#### Scenario: A unit does not stop in the script

- GIVEN a finished setup, and a service that systemd does not stop
- WHEN the user runs the script and answers yes
- THEN it ends with 1 and names the unit, and the unit, the skills, the program, the record, and the script are still there

Verify: `cargo nextest run --test acceptance -E 'test(=setup::removal_works_without_the_program)'`
