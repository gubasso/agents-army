# The commands of the project. `just` with no argument lists them.

_host := shell("exobrain host-check exobrain git nix prek")

# The program that the black-box tests run.
export AGENTS_ARMY_BIN := env("AGENTS_ARMY_BIN", justfile_directory() / "target/debug/agents-army")

_default:
    @just --list

# Run every check of the commit stage and the push stage.
check:
    prek run --all-files --stage pre-commit
    prek run --all-files --stage pre-push

# Format the Rust, Nix, and Python files.
fmt:
    cargo fmt
    nix fmt flake.nix
    prek run ruff-format --all-files

# Run the unit tests.
test:
    cargo nextest run --all-features --profile pre-commit

# Run the tests of the push stage: the tests of the real binary, with each acceptance test that has no mark.
integration:
    cargo nextest run --all-features --profile pre-push

# Write the schema of the configuration from its types, after a change of a key.
schema:
    WRITE_SCHEMA=1 cargo nextest run --all-features --profile pre-commit schema_is_current

# Run the acceptance tests against AGENTS_ARMY_BIN, also the marked ones. It fails while a mark is left.
acceptance *args:
    cargo build
    cargo nextest run --test acceptance --run-ignored all {{ args }}

# Run the tests with a real desktop. They open windows, use paid agents, and leave a trust entry of a temporary folder in the file of the agent.
host-test *args:
    cargo build
    AGENTS_ARMY_HOST_TESTS=1 cargo nextest run --test host {{ args }}

# Report the mutants of src/domain/ that no unit test notices, in target/mutants.out/.
mutants *args:
    cargo mutants --test-tool nextest --cargo-arg=--bins --cargo-arg=--profile=pre-commit --file 'src/domain/**' --file src/domain.rs --output target {{ args }}
