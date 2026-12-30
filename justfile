# The commands of the project. `just` with no argument lists them.

_host := shell("exobrain host-check exobrain git prek")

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
    cargo nextest run --all-features --profile pre-commit --no-tests=pass

# Run the tests of the real binary, without the acceptance tests.
integration:
    cargo nextest run --all-features --profile pre-push --no-tests=pass

# Write the schema of the configuration from its types, after a change of a key.
schema:
    WRITE_SCHEMA=1 cargo nextest run --all-features --profile pre-commit schema_is_current

# Run the acceptance tests against AGENTS_ARMY_BIN.
acceptance *args:
    cargo build
    cargo nextest run --test acceptance {{ args }}

# Run the tests with a real desktop. They open windows, use paid agents, and leave a trust entry of a temporary folder in the file of the agent.
host-test *args:
    cargo build
    AGENTS_ARMY_HOST_TESTS=1 cargo nextest run --test host {{ args }}

# Report the mutants of src/domain/ that no test notices, in target/mutants.out/.
mutants:
    cargo mutants --test-tool nextest --file 'src/domain/**' --file src/domain.rs --output target
