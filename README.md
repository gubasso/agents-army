# agents-army

`agents-army` lets one person lead many sessions of coding agents on one computer. The sessions stand in a chain of ranks, share their work through task files, and bring each decision to one dashboard.

The program is in development, and it has no release yet.

## Goals

- One person leads the work of many projects at the same time, and finds everything that waits for them in one place.
- Each session gets only what its own work needs, with all the context that this work needs.
- Independent work runs in parallel, and dependent work waits for the right result.
- Work survives a full context, a closed terminal, and a restart of the host with no loss.
- The user alone decides, gives access, and runs what no agent can run.
- The program works well with no configuration, and the user can change every part of its guidance.
- Any coding agent, terminal, and desktop fits in through one file, and any tool around an agent through its command.

## Non-goals

- It is no coding agent, and calls no language model itself.
- It is no sandbox. The command of an agent can start the one that the user wants.
- It creates no worktree, commit, branch, or merge in a project. The sessions do this with the tools of the project.
- It is no shared service: it serves one user on one Linux host with systemd.
- It sends no usage data.

## Build and run

```bash
nix develop --command cargo build
```

The program is `target/debug/agents-army`. Its background service answers the commands, so start it first:

```bash
target/debug/agents-army service run
```

In another terminal, open a session in a folder of a git repository. The session runs in this terminal, and `--tab` puts it into a tab of its own:

```bash
target/debug/agents-army open worker      # a worker in this checkout
target/debug/agents-army list             # each session with its rank, its superior, and its state
target/debug/agents-army focus worker-shop # the tab of this session in front
target/debug/agents-army agent list       # each coding agent with its command and its profile
```

An agent reports its state only with the settings of its profile. Each profile in [`assets/agents/`](./assets/agents/) names the file and the text for them. The settings call `agents-army event`, so put the program on the `PATH`. The program prints the text, and changes no file of an agent:

```bash
target/debug/agents-army agent settings claude # the text to add, and its file
target/debug/agents-army doctor agents         # each agent in use: its program, version, settings, and gaps
target/debug/agents-army pending               # each question and each session that waits for you, with the oldest one first
```

A command of the program can also fail in a hook, where nobody sees its error. `pending` then shows this failure, and `log/service.log` in the state folder keeps it.

With no command, `target/debug/agents-army` shows the general, or opens one. All sessions of a project share one window. The first tab of a new window holds the programs in `places.first_tab`, by default the editor that `EDITOR` names in your login shell, and a shell. With `places.desktop = "dwm"`, the other keys of `places` give each session its desktop.

`list` also shows each agent that you started by hand. It has no rank, and it stands under you.

You and each session can write to any session. A session asks you a question with a context and with options, and only you can answer it:

```bash
target/debug/agents-army message worker-shop "Use the new logo." # the agent gets it now or with its next event
target/debug/agents-army message list                            # each message that you sent or got
target/debug/agents-army message show m42                        # one message in full, or the answer to `d12` by its id
target/debug/agents-army ask "Which login method?" --context "The shop has none." --option "password" --option "magic link" # in a session
target/debug/agents-army answer d12 2                            # the number of an option, or a text for an open question
target/debug/agents-army assign d12 aide-captain-shop-login      # an aide takes over the question
```

In a message, each line that starts with `>` is a text of its sender, and each other line is one of the program. While a command runs, each session of this computer can see its arguments. So give a private text with `-` in the place of the argument, and write it to stdin. The help of each command names the arguments that take `-`.

The questions need `git`, which keeps the history of each item in the state folder.

A captain or a lieutenant keeps the work of its scope in a task file, `tasks.yaml` in the state folder. You can edit the file by hand. [The contract of the tasks](./docs/specs/SPEC-tasks/interface-contract.md) states its fields. In a session of its owner, these commands read it, and everybody else names the owner with `--owner`:

```bash
target/debug/agents-army task list --owner captain-shop     # each domain, and the tasks by status
target/debug/agents-army task ready --owner captain-shop    # the tasks that can start, and what the others wait for
target/debug/agents-army task validate --owner captain-shop # each problem with its line
```

These commands change the file. Only its owner and you can run them, and you name the owner with `--owner`. Each command keeps your comments. If you remove an entry, its comments go with it, and the command names each one. It writes nothing if the result has a problem. The help of each command names its options:

```bash
target/debug/agents-army domain add checkout --summary "The cart and the payment."
target/debug/agents-army track add login --summary "The login." --dir ../shop@login
target/debug/agents-army task add add-login --summary "Build the login." --order "Build it." --done-when "A user can log in." --track login
target/debug/agents-army task edit add-login --depends-on draw-page
target/debug/agents-army task close add-login --outcome cut
target/debug/agents-army ask "Which method?" --context "Both work." --open --task add-login
```

The last command asks you a question, and the task waits for your answer.

When something does not work, check the service. A damaged file of the state stops only its own part, and this command names it:

```bash
target/debug/agents-army doctor service # the unit, the sockets, the version, the files, and the notifications
```

With no configuration, the only agent is `claude`. The table `agents.list` in `config.toml` names each agent that a session can use, with the command that starts it. The command can start any tool around the agent, such as a container:

```toml
[[agents.list]]
id = "claude"
command = ["claude"]

[[agents.list]]
id = "codex-safe"
command = ["cage", "--write={socket_dir}", "--write={scratch}", "--write={dir}", "codex"]
profile = "codex"
args = ["--model", "gpt-5"]
```

The optional `args` are your arguments for the agent itself, also behind a tool that starts it. The words of `command` and `args` can hold `{dir}`, `{socket_dir}`, `{scratch}`, and `{program}`: the folder of the session, the folder of its socket, its scratch folder, and the path of `agents-army`. Each other brace stays as it is.

A session then opens with `--agent codex-safe`. The profile holds the arguments of the agent, and the form of its events. A file `agents/<name>.toml` in the configuration folder adds a profile, and `terminals/<name>.toml` or `desktops/<name>.toml` adds a terminal or a desktop. Each one replaces a shipped file with the same name. [The contract of the agents](./docs/specs/SPEC-agents/interface-contract.md) and [the contract of the places](./docs/specs/SPEC-places/interface-contract.md) state the fields.

The configuration is `$XDG_CONFIG_HOME/agents-army/config.toml`, and the program works without it. These commands show it:

```bash
target/debug/agents-army config options   # each key with its type, values, default, and meaning
target/debug/agents-army config list      # each value in use, with its level and its line
target/debug/agents-army doctor config    # each mistake, with its next step
```

A section `[projects."<path>"]` gives one project its own agent, its own options of the ranks, and its own `run.watch`. A key that this section lacks never comes from the section of another path. For the project `shop`, a key that the section `~/Projects/shop` lacks never comes from the section `*`:

```toml
[projects."~/Projects/shop"]
agent = "codex-safe"

[projects."~/Projects/shop".run]
watch = ["justfile", ".envrc"] # this list alone counts for the project
```

Each session gets the rules of its rank as text. The shipped ones are in [`assets/rules/`](./assets/rules/). A file `rules/<name>.toml` in the configuration folder changes a rule, turns it off, or adds one, and [the contract of the rules](./docs/specs/SPEC-rules/interface-contract.md) states its form:

```bash
target/debug/agents-army rules show captain # the rules of a rank, each with its source
target/debug/agents-army whoami             # in a session: its name, rank, superior, scope, and order
```

### With Nix

The flake holds a package, which needs no devshell:

```bash
nix build            # the program is result/bin/agents-army
nix run . -- --help  # build it, and run it with these arguments
```

For a tag of the repository, `github:gubasso/agents-army/<tag>` takes the place of the folder: `nix build github:gubasso/agents-army/<tag>`. The package names x86-64 and ARM64, and the checks build it only for x86-64.

## Development

The devshell of `flake.nix` supplies the tools. [`host-requirements.toml`](./host-requirements.toml) lists each tool of the host that a recipe, a hook, or `.envrc` calls. The host also supplies the coreutils and the standard ELF loader.

1. Run `direnv allow`, or put `nix develop --command` before each command.
2. Run `prek install`, which installs the git hooks.
3. Run `just check`, which runs every check.

`just` lists the other commands.

## Where to look

- [`docs/specs/`](./docs/specs/): what the program does, one spec for each area.
- [`docs/decisions/`](./docs/decisions/): why it is built this way.
- [`AGENTS.md`](./AGENTS.md): the conventions of the code, the tests, and the tools.
- [`SECURITY.md`](./SECURITY.md): how to report a vulnerability.

## Checks outside the hooks

- The job `gate` of CI is the one check that the trunk requires. CI runs the two hook stages and holds no check of its own.
- `lychee-system` checks the links at the push stage and stays out of CI, because an outside site can block a CI runner.
- `just host-test` runs the tests that need systemd, a desktop, and paid agents. Only a person starts it, and without this recipe, each of these tests ends with an error.
- The workflow `mutants` is a weekly report on the tests of `src/domain/`. It blocks nothing.

## License

[MIT](./LICENSE)
