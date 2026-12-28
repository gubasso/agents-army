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
- Any coding agent, sandbox, terminal, and desktop fits in through one file.

## Non-goals

- It is no coding agent, and calls no language model itself.
- It is no sandbox. It starts sessions inside the one that the user picks.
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

The configuration is `$XDG_CONFIG_HOME/agents-army/config.toml`, and the program works without it. In another terminal, these commands show it:

```bash
target/debug/agents-army config options   # each key with its type, values, default, and meaning
target/debug/agents-army config list      # each value in use, with its level and its line
target/debug/agents-army doctor config    # each mistake, with its next step
```

## Development

The devshell of `flake.nix` supplies the tools. [`host-requirements.toml`](./host-requirements.toml) lists each tool of the host that a recipe, a hook, or `.envrc` calls. The host also supplies the coreutils and the standard ELF loader.

1. Run `direnv allow`, or put `nix develop --command` before each command.
2. Run `prek install`, which installs the git hooks.
3. Run `just check`, which runs every check.

`just` lists the other commands.

## Where to look

- [`_docs/specs/`](./_docs/specs/): what the program does, one spec for each area.
- [`_docs/decisions/`](./_docs/decisions/): why it is built this way.
- [`AGENTS.md`](./AGENTS.md): the conventions of the code, the tests, and the tools.
- [`SECURITY.md`](./SECURITY.md): how to report a vulnerability.

## Checks outside the hooks

- The job `gate` of CI is the one check that the trunk requires. CI runs the two hook stages and holds no check of its own.
- `lychee-system` checks the links at the push stage and stays out of CI, because an outside site can block a CI runner.
- `host-tests` needs a desktop and paid agents, so it runs only by hand.
- The workflow `mutants` is a weekly report on the tests of `src/domain/`. It blocks nothing.

## License

[MIT](./LICENSE)
