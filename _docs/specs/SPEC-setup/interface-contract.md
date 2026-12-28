# Setup interface contract

The public interface of `SPEC-setup.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command             | Flag or argument | Value | Default   | Rule                                 |
| ------------------- | ---------------- | ----- | --------- | ------------------------------------ |
| `agents-army setup` | `--yes`          | none  | asks once | `setup:setup-shows-before-it-writes` |
| `agents-army setup` | `--print`        | none  | off       | `setup:setup-can-only-print`         |
| `agents-army setup` | `--remove`       | none  | off       | `setup:removal-keeps-the-work`       |

## Files

| Path                                                | Holds                                                              | Rule                                      |
| --------------------------------------------------- | ------------------------------------------------------------------ | ----------------------------------------- |
| `$XDG_CONFIG_HOME/systemd/user/agents-army.service` | the unit of the service, which starts with the session of the user | `setup:setup-ends-with-a-running-service` |
| `$XDG_CONFIG_HOME/agents-army/config.toml`          | each key with its default and its meaning, as comments             | `setup:existing-file-stays`               |
| the completion file of the shell of the user        | the completion                                                     | `setup:setup-shows-before-it-writes`      |

The setup installs no agent, no sandbox, and no settings of an agent. It names the commands that print them.
