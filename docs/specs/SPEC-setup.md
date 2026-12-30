# Setup Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`setup:setup-shows-before-it-writes` — Nothing is written before it was shown](#setupsetup-shows-before-it-writes--nothing-is-written-before-it-was-shown)
  - [`setup:existing-file-stays` — An existing file stays](#setupexisting-file-stays--an-existing-file-stays)
  - [`setup:setup-can-only-print` — The setup can only print](#setupsetup-can-only-print--the-setup-can-only-print)
  - [`setup:setup-ends-with-a-running-service` — The setup ends with a check](#setupsetup-ends-with-a-running-service--the-setup-ends-with-a-check)
  - [`setup:second-setup-changes-nothing` — A second setup changes nothing](#setupsecond-setup-changes-nothing--a-second-setup-changes-nothing)
  - [`setup:removal-keeps-the-work` — A removal keeps the files of the user](#setupremoval-keeps-the-work--a-removal-keeps-the-files-of-the-user)

<!--TOC-->

## Purpose

How the program gets ready on a host, with no other tool that manages the configuration. The checks after it belong to `SPEC-doctor.md`. The steps and the files are in [the interface contract](./SPEC-setup/interface-contract.md).

## Requirements

### `setup:setup-shows-before-it-writes` — Nothing is written before it was shown

When the user runs the setup, the program MUST show each file and each command first, and ask once before it does them.

The completion file shows as its path and the command that prints it, because the output of that command is the whole content.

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

#### Scenario: A first day

- GIVEN a host with an agent that is logged in
- WHEN the user runs the setup and answers yes
- THEN the service runs, the checks show, and the last line names `agents-army`

Verify: `cargo nextest run --test acceptance -E 'test(=setup::setup_ends_with_a_running_service)'`

### `setup:second-setup-changes-nothing` — A second setup changes nothing

When everything is in place, the program MUST say so and change nothing.

#### Scenario: Once more

- GIVEN a finished setup
- WHEN the user runs `agents-army setup` again
- THEN the output says that all is in place, with no question

Verify: `cargo nextest run --test acceptance -E 'test(=setup::second_setup_changes_nothing)'`

### `setup:removal-keeps-the-work` — A removal keeps the files of the user

When the user runs the setup with `--remove`, the program MUST stop and remove its service, and keep the configuration and the state, with a line that names both folders.

If a session or a script runs, the program names it and asks first.

#### Scenario: The user tries another program

- GIVEN a host with ten retired sessions and no running one
- WHEN the user runs `agents-army setup --remove`
- THEN the unit is gone, and the two folders are still there

Verify: `cargo nextest run --test acceptance -E 'test(=setup::removal_keeps_the_work)'`
