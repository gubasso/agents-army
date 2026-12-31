# Config Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`config:highest-level-wins` — The highest level gives the value](#confighighest-level-wins--the-highest-level-gives-the-value)
  - [`config:user-file-replaces-a-shipped-one` — A file of the user replaces the shipped one](#configuser-file-replaces-a-shipped-one--a-file-of-the-user-replaces-the-shipped-one)
  - [`config:project-changes-nothing` — A file in a project changes nothing](#configproject-changes-nothing--a-file-in-a-project-changes-nothing)
  - [`config:mistake-is-found-before-the-start` — A mistake stops what depends on it](#configmistake-is-found-before-the-start--a-mistake-stops-what-depends-on-it)
  - [`config:change-needs-no-restart` — A change counts at once](#configchange-needs-no-restart--a-change-counts-at-once)
  - [`config:list-shows-the-values-in-use` — The values in use show with their source](#configlist-shows-the-values-in-use--the-values-in-use-show-with-their-source)
  - [`config:one-key-shows-every-level` — One key shows every level](#configone-key-shows-every-level--one-key-shows-every-level)
  - [`config:options-show-what-exists` — The options show what exists](#configoptions-show-what-exists--the-options-show-what-exists)
  - [`config:shown-value-is-the-used-value` — The shown value is the used value](#configshown-value-is-the-used-value--the-shown-value-is-the-used-value)
  - [`config:secret-is-no-value` — A secret is no value](#configsecret-is-no-value--a-secret-is-no-value)
  - [`config:show-commands-change-nothing` — The program never edits the configuration](#configshow-commands-change-nothing--the-program-never-edits-the-configuration)

<!--TOC-->

## Purpose

The configuration of the program: its levels, its files, and the commands that show what is in use. Each key belongs to the spec of its domain, and the rules of the ranks belong to `SPEC-rules.md`. The files and the commands are in [the interface contract](./SPEC-config/interface-contract.md).

## Requirements

### `config:highest-level-wins` — The highest level gives the value

When a value is set on several levels, the program MUST use the one of the highest level: an option, then the section of the project, then the general part of the user file, then the default.

Every key has a default, so the program works with no file. When the paths of several sections match a project, only the section of the winning path counts, by the interface contract.

#### Scenario: One project with its own agent

- GIVEN a list with `claude` and `codex`, `agents.default` is `claude`, and the section of `shop` names `codex`
- WHEN a worker opens in the worktree `shop@login`
- THEN it runs in `codex`

Verify: `cargo nextest run --test acceptance -E 'test(=config::highest_level_wins)'`

### `config:user-file-replaces-a-shipped-one` — A file of the user replaces the shipped one

When the configuration folder holds a profile or a template with the name of a shipped one, the program MUST use the file of the user, and never write to it.

#### Scenario: An update of the program

- GIVEN the user has an own `agents/codex.toml`
- WHEN a new version of the program ships another `codex` profile
- THEN the file of the user is unchanged and in use

Verify: `cargo nextest run --test acceptance -E 'test(=config::user_file_replaces_a_shipped_one)'`

### `config:project-changes-nothing` — A file in a project changes nothing

The program MUST read no configuration from a folder of a project.

An agent can edit the files of its project, so they are no place for the limits of that agent.

#### Scenario: A repository with a surprise

- GIVEN a repository that holds a folder `.agents-army` with a configuration
- WHEN a worker opens there
- THEN none of its values is in use

Verify: `cargo nextest run --test acceptance -E 'test(=config::project_changes_nothing)'`

### `config:mistake-is-found-before-the-start` — A mistake stops what depends on it

If `config.toml` or a rule file holds an unknown key, a wrong value, or text that cannot be read, then the program MUST open no soldier and start no script, and name the file, the line, and the accepted values, with the exit code 78.

A mistake in the profile of an agent, a terminal, or a desktop stops only what uses that profile. A key that names an agent outside `agents.list`, or an entry with no profile, stops only an opening that takes this agent. A key that names a missing terminal profile or desktop profile stops each opening in a tab. An opening with `--here` uses neither, so it goes on. An unknown desktop stops only the soldier that needs it, by `places:unknown-desktop-opens-nothing`. What runs already goes on. `agents-army config list` and `agents-army config get` refuse with a mistake in `config.toml` or a rule file, and with a key that names a missing agent or profile. They name `agents-army doctor config`. With a mistake in `config.toml` or a rule file that stops the opening, `agents-army open` refuses also when a soldier fits, and `agents-army` alone still shows a general that runs. Each other command that opens no soldier and starts no script works, except that `agents-army focus` ends with 78 when a key names a terminal profile or a desktop profile that does not exist. `agents-army doctor config` prints the values that it can read, and says that nothing new uses them.

#### Scenario: A key with a typing error

- GIVEN the line `run.job = 8`
- WHEN the user starts a script
- THEN nothing starts, and the error names the line and `run.jobs`

Verify: `cargo nextest run --test acceptance -E 'test(=config::mistake_is_found_before_the_start)'`

### `config:change-needs-no-restart` — A change counts at once

When the user changes a file of the configuration, the program MUST use the new values for the next action, with no restart of the service.

#### Scenario: More places for scripts

- GIVEN six started scripts, of which four run
- WHEN the user sets `run.jobs` to 6
- THEN the other two start within two seconds

Verify: `cargo nextest run --test acceptance -E 'test(=config::change_needs_no_restart)'`

### `config:list-shows-the-values-in-use` — The values in use show with their source

When a caller lists the configuration, the program MUST print each value in use in that context, with its level, and the file and line that set it.

The context is the project of the current folder. An option picks the general context or another project.

#### Scenario: Why does this worker run in codex

- GIVEN a list with `claude` and `codex`, and the section of `shop` sets the agent in line 12
- WHEN the user runs `agents-army config list` in `shop`
- THEN the line of `agents.default` shows `project`, the file with `:12`, and `codex`

Verify: `cargo nextest run --test acceptance -E 'test(=config::list_shows_the_values_in_use)'`

### `config:one-key-shows-every-level` — One key shows every level

When a caller asks for one key with `--all-levels`, the program MUST print the value of each level that sets it, with the one in use first.

#### Scenario: A value that does not count

- GIVEN `run.jobs` is 8 in the general part, and the default is 4
- WHEN the user runs `agents-army config get run.jobs --all-levels`
- THEN two lines show, the one with 8 first

Verify: `cargo nextest run --test acceptance -E 'test(=config::one_key_shows_every_level)'`

### `config:options-show-what-exists` — The options show what exists

When a caller asks for the options, the program MUST print each key with its type, its accepted values, its default, and its meaning.

The list holds each key that a file can hold, and no other one.

#### Scenario: An agent looks for a key

- GIVEN a soldier that wants to know how many scripts can run
- WHEN it runs `agents-army config options run`
- THEN it reads the keys that start with `run`, with their accepted values

Verify: `cargo nextest run --test acceptance -E 'test(=config::options_show_what_exists)'`

### `config:shown-value-is-the-used-value` — The shown value is the used value

When a command shows a value of the configuration, the program MUST use that same value for its work in that context.

#### Scenario: A new worker proves it

- GIVEN any valid configuration
- WHEN `agents-army config get` names an agent for a rank and a worker of that rank opens
- THEN the worker runs in that agent

Verify: `cargo nextest run --test acceptance -E 'test(=config::shown_value_is_the_used_value)'`

### `config:secret-is-no-value` — A secret is no value

If a value holds a token, a key, or a password, then the program MUST treat it as a mistake, and print the key and the line without the value, in every form of its output.

#### Scenario: A token in the arguments of an agent

- GIVEN the `args` of an entry in `agents.list` hold an access token
- WHEN the user runs `agents-army doctor config`
- THEN the line shows `<set>`, and the mistake names the file and the line

Verify: `cargo nextest run --test acceptance -E 'test(=config::secret_is_no_value)'`

### `config:show-commands-change-nothing` — The program never edits the configuration

The program MUST change no file of the configuration, except when `agents-army setup` creates one that is missing.

#### Scenario: A folder that is read-only

- GIVEN a configuration folder that another tool manages and that nobody can write
- WHEN the user works with the program for a day
- THEN no command fails for this reason

Verify: `cargo nextest run --test acceptance -E 'test(=config::show_commands_change_nothing)'`
