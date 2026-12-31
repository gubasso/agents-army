# agents-army

`agents-army` is a command-line program in Rust that lets one person lead many coding agents on one Linux computer. Each one that it lists is a soldier. The soldiers stand in a chain of ranks, share their work through task files, and bring each decision to one dashboard.

## Commands

- Run each command in the devshell: `nix develop --command <command>`, or with no prefix where direnv loaded it. `git commit` needs the devshell too, because the hooks take their tools from it.
- `just check` runs every check of the commit stage and the push stage. Run it before you hand work over.
- `just test` runs the unit tests, and `just integration` runs the tests of the push stage: the tests of the real binary, with each acceptance test that has no mark.
- `just acceptance` runs every acceptance test, also the marked ones, which wait for unbuilt work. The push stage and CI pass over the marked ones. `AGENTS_ARMY_BIN` names the program that `just acceptance` runs, and `target/debug/agents-army` is the default.
- `just schema` writes `assets/config.schema.json` from the types in `src/config/types.rs`. Run it after a change of a key.
- `just host-test` opens windows and uses paid agents. Only a person starts it.

## Code

- One package holds one binary. A module is `foo.rs` with the folder `foo/`, and never `mod.rs`.
- `src/main.rs` starts the program and sets its exit code. It holds no logic.
- `src/domain/` holds the pure rules, with no I/O, no async code, and no clock. It imports no other folder of the program.
- `src/adapters/` is the only code that touches the file system, a process, systemd, a terminal, or a desktop.
- `src/ui/` holds the output of the commands. No other folder prints.
- An agent stays as the user configured it. Set, recommend, and check only what a feature needs and a list names: `program:agent-stays-as-configured`.
- Write a decision record only for a choice that is hard to reverse, affects many parts, or rejects a plausible alternative. A small detail of the code needs none.
- The crate forbids `unsafe`.
- Add a crate with `cargo add`, and never edit its version by hand.

## Tests

- Before you write or change a test, load `docs/specs/SPEC-tests.md` and `docs/specs/SPEC-spec-to-code.md`, and follow `docs/guides/write-a-test.md`.
- A test covers what the program promises, so a refactoring that keeps the promise breaks no test. No test covers a third-party tool.
- `tests/host/` holds the tests that need a desktop, `tests/support/` holds the shared mechanics, and `tests/fakes/` holds the proof of each stand-in.
- Each test has its own temporary home and a cleared environment. It uses no network, and it depends on no order. It has no sleep, except by `tests:real-time-only-for-a-promised-limit`.

## Tools

- Each tool has one owner: `Cargo.toml` for a crate, `.pre-commit-config.yaml` for a tool that only a hook runs, and `flake.nix` for the rest. `host-requirements.toml` lists the tools of the host.
- Never pass `--no-verify`. CI runs the same two hook stages, so add a missing check to a hook and never to CI.

<!-- BEGIN release-kit -->

## Workflow

- This repository runs the release-kit workflow. `rk method invariants` states what must stay true.
- Every commit that reaches the trunk MUST be a Conventional Commit.
- Run `rk status` before changing any file `.release-kit/manifest.json` names. Before reading a gap in `rk setup check` as a setup defect, run `rk setup status`. A credential this runtime cannot reach leaves a step unknown, which is an observation boundary and not drift.
- After an rk pin move, run the upgrade through the rk-setup skill of the rk in the devshell (`rk skill show rk-setup` before `rk upgrade`), never a host copy.
- The full method is `rk method --list`.

<!-- END release-kit -->

<!-- BEGIN spec-driven-docs docs -->

## Documentation

- Load the affected specs before editing governed content: `docs/specs/SPEC-<domain>.md`. <!-- markdownlint-disable-line MD013 -->
- Treat decision records as immutable rationale and load them only when asked why. <!-- markdownlint-disable-line MD013 -->
- Read the writing style before you author or edit prose: `sdd method writing-style`. <!-- markdownlint-disable-line MD013 -->
- Write and edit step-by-step guides to the adopted guides spec, `docs/specs/SPEC-guides.md`. <!-- markdownlint-disable-line MD013 -->
- Name a document by a slug drawn from its subject, never by a number. Where its directory holds documents with no kind prefix, give that directory a `README.md` saying what it holds and what each document covers. <!-- markdownlint-disable-line MD013 -->
- For a question about this method or about operating `sdd`, run `sdd docs` and read only the topic it names. <!-- markdownlint-disable-line MD013 -->
- Run `sdd verify` before handoff. <!-- markdownlint-disable-line MD013 -->
- After an sdd pin move, run the upgrade through the sdd-setup skill of the sdd in the devshell (`sdd skill show sdd-setup` before `sdd upgrade`), never a host copy. <!-- markdownlint-disable-line MD013 -->
- Keep adopted specs, the tracking registry, and local integration instance-owned. <!-- markdownlint-disable-line MD013 -->

<!-- END spec-driven-docs docs -->
