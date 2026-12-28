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

## The run of the setup

- The question is `Write these files and start the service? [y/N]`. Only `y` and `yes` go on. A no, and a run with no terminal and no `--yes`, write nothing and end with 1.
- Before the question, the program shows each new file whole. Of the completion file, it shows the path and `agents-army completion <shell>`, and `--print` prints it whole.
- In the starter `config.toml`, each key is one comment line `# <key> = <default>` in the form of TOML, below comment lines with its meaning. A key with no default stands as `# <key> =`. Where a part of the key varies or the default is no fixed value, the line holds the texts of `agents-army config options`, such as `# ranks.<rank>.agent = agents.default`.
- It names `agents-army agent settings <agent>` for the settings of an agent, and `agents-army sandbox needs` for a sandbox.
- If a check fails at the end, the files stay, and the exit code is the one of `agents-army doctor`.

`--remove` deletes the unit, and the completion file when nobody changed it. After a yes to its question, each running script ends as `interrupted`. Each agent runs on in its tab, and its commands work again after a new setup. The question is `Remove the service now? [y/N]`. With no terminal and no `--yes`, a removal that has to ask ends with 1 and removes nothing. A no removes nothing and ends with 1.
