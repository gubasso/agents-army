# Contributing

This guide tells you how to set up the repository, check a change, and bring it to the trunk. [`AGENTS.md`](./AGENTS.md) holds the conventions of the code, the tests, and the tools. They bind each contributor, a person or a coding agent. To add a test, follow [Write a test](./docs/guides/write-a-test.md). Its rules are in [`SPEC-tests.md`](./docs/specs/SPEC-tests.md) and [`SPEC-spec-to-code.md`](./docs/specs/SPEC-spec-to-code.md).

## Setup

The devshell of `flake.nix` supplies the tools. It exists for x86-64 only, because `rk` and `sdd` have no package for ARM64. [`host-requirements.toml`](./host-requirements.toml) lists each tool of the host that a recipe, a hook, or `.envrc` calls. The host also supplies the coreutils and the standard ELF loader.

1. Install the tools of `host-requirements.toml` on your host.
2. Run `direnv allow`, or put `nix develop --command` before each command.
3. Run `prek install`, which installs the git hooks.
4. Run `just check`, which runs every check.

`just` lists the other commands.

## Checks

The git hooks run every check, in two stages:

- The commit stage runs the cheap checks, such as the formatters, the linters, and the unit tests.
- The push stage runs the costly checks, such as the tests of the real binary, the acceptance tests with no mark, and the package for Nix.

`just check` runs both stages on all files. Run it before you hand a change over.

CI runs the two hook stages and holds no check of its own. Its job `gate` gives the one result of all jobs. It blocks no push, so read it after each push. If it is red, fix the cause before the next change lands. If CI finds a fault that the hooks missed, add the missing check to a hook.

### Exceptions

- `lychee-system` checks the links at the push stage and stays out of CI, because an outside site can block a CI runner.
- `just host-test` runs the tests that need systemd, a desktop, and paid agents. Only a person starts it, and without this recipe, each of these tests ends with an error.
- The workflow `mutants` is a weekly report on the unit tests of `src/domain/`. It runs no other test, so a fault that only an acceptance test finds stands there as not noticed. It blocks nothing, because a mutant that no test notices is a finding to read and no fault of a change. No push starts it. Before a release, read the latest report, and add a test for each finding that matters.

### Marked tests

An acceptance test of unbuilt work carries a mark, `#[ignore]` with its promise and the missing work. The push stage and CI run each acceptance test with no mark, and they pass over the marked ones. The change that builds the work removes the mark. The rule is `spec-to-code:a-test-of-unbuilt-work-carries-a-mark`.

`just acceptance` runs every acceptance test, also the marked ones, so it fails while a mark is left. For one area, add its name. For example, `just acceptance chain::` runs the tests of the chain.

## The way of a change

Each change has a branch of its own, in a linked worktree of its own. The main checkout takes no commit.

1. Run `rk worktree add <branch> --apply`. The command creates the branch and its worktree beside the main checkout.
2. Commit your work in the worktree. Each message is a [Conventional Commit](https://www.conventionalcommits.org/en/v1.0.0/), and the hook `committed` refuses any other form.
3. Run `just check`.
4. Run `rk integrate <branch> -m "<message>"`. The command shows what it will do, and writes nothing.
5. Run the same command with `--apply`. The trunk then gets the branch as one commit with this message.

The command pushes nothing. Never pass `--no-verify` to git.

## Files that a tool writes

Change such a file only through its owner. The hooks that change or judge a text skip each file that `cargo`, `nix`, `rk`, or `sdd` writes whole.

| File                                                                                       | Owner                                                  |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------ |
| `Cargo.lock`                                                                               | `cargo`                                                |
| `flake.lock`                                                                               | `nix`                                                  |
| `assets/config.schema.json`                                                                | `just schema`, from the types in `src/config/types.rs` |
| `.release-kit/manifest.json`, `SECURITY.md`, and the skills `rk-*`                         | `rk`                                                   |
| `.spec-driven-docs/manifest.json`, `docs/.markdownlint-cli2.jsonc`, and the skills `sdd-*` | `sdd`                                                  |
| The marked blocks in `AGENTS.md` and `.pre-commit-config.yaml`                             | `rk` or `sdd`, as the marks say                        |
| The table of contents between two `TOC` marks in a spec                                    | the hook `md-toc`                                      |

## What the program asks of an agent

Ask of an agent only what a feature of `agents-army` needs, and leave everything else as the user configured it. A new need comes first into its list, with the feature that needs it. The rule is `program:agent-stays-as-configured`, and the decision record `ADR-least-asked-of-an-agent` gives the reason.
