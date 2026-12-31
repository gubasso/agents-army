# Setup interface contract

The public interface of `SPEC-setup.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                 | Flag or argument | Value | Default   | Rule                                 |
| ----------------------- | ---------------- | ----- | --------- | ------------------------------------ |
| `agents-army setup`     | `--yes`          | none  | asks once | `setup:setup-shows-before-it-writes` |
| `agents-army setup`     | `--print`        | none  | off       | `setup:setup-can-only-print`         |
| `agents-army uninstall` | `--yes`          | none  | asks once | `setup:removal-keeps-the-work`       |

## Files

| Path                                                         | Holds                                                                    | Rule                                       |
| ------------------------------------------------------------ | ------------------------------------------------------------------------ | ------------------------------------------ |
| `$XDG_CONFIG_HOME/systemd/user/agents-army.service`          | the unit of the service, which starts with the login session of the user | `setup:setup-ends-with-a-running-service`  |
| `$XDG_CONFIG_HOME/systemd/user/agents-army-update.path`      | the unit that watches the program file                                   | `setup:update-restarts-the-service`        |
| `$XDG_CONFIG_HOME/systemd/user/agents-army-update.service`   | the unit that restarts the service after a change                        | `setup:update-restarts-the-service`        |
| `$XDG_CONFIG_HOME/agents-army/config.toml`                   | each key with its default and its meaning, as comments                   | `setup:existing-file-stays`                |
| the completion file of the shell of the user                 | the completion                                                           | `setup:setup-shows-before-it-writes`       |
| `$XDG_DATA_HOME/agents-army/uninstall.sh`                    | the script that removes everything                                       | `setup:removal-works-without-the-program`  |
| `<skills>/<skill>/`, with the folder `skills` of the profile | each skill of the contract of `SPEC-skills.md`                           | `skills:skill-lands-where-the-agent-looks` |

The setup installs no agent and no settings of an agent. It names the commands that print them.

## The run of the setup

- The question is `Write these files and start the service? [y/N]`. Only `y` and `yes` go on. A no, and a run with no terminal and no `--yes`, write nothing and end with 1.
- Before the question, the program shows each new file whole, with three exceptions. The completion file shows as its path and `agents-army completion <shell>`, each file of a skill as its path and `agents-army skill show <skill>`, and the uninstall script as its path and `agents-army setup --print`. `--print` prints them whole.
- The skills go to each entry of `agents.list` whose profile has `skills` and whose program is on the host. With no list, the entry is `claude`. A folder that two entries share gets one copy. The program records each file that it writes, as `agents-army skill land` does. A file that is there already with the same content gets no record.
- Before the question, the program names each skill, and says: `The skills are guides for your agents. A later version replaces each one that you did not change. If you do not want them, delete their folders after the setup, and they stay away.`
- If only Claude Code got the skills, one line at the end says: `The skills are installed for Claude Code only. For another agent, add it to agents.list, and run agents-army skill land --agent <id>.` If no agent got them, the line begins with `The skills are installed for no agent.` The last line still names the first command.
- In the starter `config.toml`, each key is one comment line `# <key> = <default>` in the form of TOML, below comment lines with its meaning. A key with no default stands as `# <key> =`. Where a part of the key varies or the default is no fixed value, the line holds the texts of `agents-army config options`, such as `# ranks.<rank>.agent = agents.default`.
- It names `agents-army agent settings <agent>` for the settings of an agent, and `agents-army sandbox needs` for a sandbox.
- If a check fails at the end, the files stay, and the exit code is the one of `agents-army doctor`.
- The setup records each file that it writes, except `config.toml`, in the file `created-files` of the contract of `SPEC-service.md`. The record does not name the program. At its start, the service also renews the uninstall script when nobody edited it, by the table of the contract of `SPEC-skills.md`.

## The path of the program in the unit

Rule: `setup:setup-ends-with-a-running-service`

The unit names the absolute path at which a new login shell of the user finds `agents-army`. The program does not follow the links in it, so the path stays right when an update changes a link. This holds for a profile of Nix too. Without the program, each start fails, and systemd gives up after some of them.

The two units of the update name the same path:

```ini
# agents-army-update.path
[Unit]
PartOf=agents-army.service
StartLimitIntervalSec=0

[Path]
PathChanged=<path>

[Install]
WantedBy=agents-army.service
```

```ini
# agents-army-update.service
[Service]
Type=oneshot
ExecStart=<path> service restart
```

The setup enables the first one. It starts and stops with the service, so nothing watches after the user stopped the service. After a failure of the service, it watches on: `StartLimitIntervalSec=0` keeps systemd from giving up on it together with the service. The second one has no `PartOf=` and no `Requisite=`, because a restart of the service then ends its own command. After the program file is deleted, the second unit counts as failed until the next change.

| What a new login shell finds                                                   | What the setup does                                                                                                                                                                            |
| ------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| the running program, after each link, at a path outside the Nix store          | it writes this path into the unit                                                                                                                                                              |
| the running program, at a path in the Nix store itself, such as with `nix run` | it writes nothing, because the path can go away. The next step is to install the program                                                                                                       |
| no `agents-army`                                                               | it writes nothing, and names the path of the running program. The next step is to put the program into a folder of `PATH`, or its folder into `PATH` in the files of the shell                 |
| another file than the running program, after each link                         | it writes nothing, and names both paths. The next step is to run the setup of the other one, to remove one of them, or to put the folder of the running program before the other one in `PATH` |

In the last three cases, the setup asks nothing and ends with 1. It does not matter how the user started it: with the full path of the program, the same table holds. `--print` works in each case. In the last three, its unit holds the path of the running program, and a warning on stderr says so.

The error for a shell that finds none:

```text
The setup wrote nothing, because a new login shell finds no agents-army. This program is <path>.
Put it into a folder of PATH, or add its folder to PATH in the files of your shell. Then open a new terminal, and run: agents-army setup
To see the files without this check, run: <path> setup --print
```

The error for a shell that finds another file:

```text
The setup wrote nothing, because a new login shell finds <other path>, and this program is <path>.
Remove the one that you do not want, or put the folder of the other first in PATH. Then open a new terminal, and run: agents-army setup
To see the files without this check, run: <path> setup --print
```

For a path in the Nix store, the first two lines say that the path can go away, and that the user has to install the program.

Each existing unit of the three stays, by `setup:existing-file-stays`, also when its path is gone or leads to another file. This holds with and without a change by the user. With the difference, the setup then says in one line: `The unit <file> starts <path>, which is gone. Correct it to <right path>, or delete the file and run agents-army setup again.` For another file, the line says `which is another program`. The setup does not say then that all is in place, and the check at its end fails.

`agents-army uninstall` stops the units of the update first and then the service, and switches them off. It deletes the three units and the completion file, each only when nobody changed it. It deletes each recorded file of a skill that has the checksum of the record, and the folder of a skill that is then empty. It names each other file of a skill that it keeps, also a link in place of the file or of the folder of the skill. The record then holds only the files that stay, so a new setup installs the skills again. If the record is damaged, the removal stops the service, deletes no file, says so, and ends with 1. If the record is gone, it stops the service and deletes no file too. It then ends with 0 when no unit and no completion file is there, and no skill of the program in a folder where the setup puts them. Otherwise it names what is there and ends with 1. It leaves the program, the uninstall script, and the record, and its last lines name the program and the command that runs the script. It also says that the settings of an agent that the user pasted still call `agents-army`, and that the user takes them out. The units come before each delete. The removal tries each unit. If `systemctl` is on the host and a unit whose file is there does not stop, the removal deletes no file, leaves the record as it is, and ends with 1. It names each such unit with its file, the error of `systemctl`, and two ways out: `Stop the unit, and run this again. Where systemd does not run, delete the file of the unit, and run this again.` A later run begins again from the start. A file, a unit, or a service that is gone already counts as removed. If the file of a unit is gone, the removal still tries to stop it, and goes on also when this fails. With `--yes`, it asks nothing. A mistake in `config.toml` does not stop it. In a running script, the removal ends at once with 1, before its question, and changes nothing, because the stop of the service ends the script and this command with it. The error names the script, and says to run the command in a terminal. After a yes to its question, each running script ends as `interrupted`. Each agent runs on in its tab, and its commands work again after a new setup. The question is `Remove the service now? [y/N]`. With no terminal and no `--yes`, the removal ends with 1 and removes nothing. It ends with 0 also when an edited file stays, and when nothing is left to remove. A no removes nothing and ends with 1.

## The uninstall script

Rule: `setup:removal-works-without-the-program`

The user runs `bash "${XDG_DATA_HOME:-$HOME/.local/share}/agents-army/uninstall.sh"`. The script is a Bash script with a fixed text, and only its line `name=` holds the name of the program. It needs no part of the program, and works in this order:

1. It reads the record. If the record is missing, empty, damaged, or not readable, it deletes nothing, names the record, the script, and the program, and ends with 1.
2. It shows each unit that it stops, each file that it will delete, each other file with the reason, and how it removes the program. While the program is there, the plan calls such an other file `open`, because step 3 comes first and decides. Else it calls the file `keep`. It says that what the program runs in the background ends too. While the program is there, it also says that the command of the program can remove what no list names, such as stored login tokens. `agents-army uninstall` removes no such thing. It then asks `Uninstall agents-army? [y/N]`. Only `y` and `yes` go on. A no and an end of the input change nothing and end with 1.
3. It runs `agents-army uninstall --yes` with the first `agents-army` on `PATH`. If there is none, or if it fails, the script goes on, also when a unit did not stop there.
4. It stops each unit of the record that is still there and switches it off, also where it cannot delete the file: one that the user edited, one that really stands outside the home folder, and a link in place of the file. `systemctl` then removes such a link itself, and its target stays. The services come last. The script tries each unit. If `systemctl` is on the host and one or more of them do not stop, the script deletes nothing more, names each of these with its file, and ends with 1. The record and the script stay. It names two ways out: stop these units and run the script again, or, where systemd does not run, delete their files and run the script again. On a host with no `systemctl`, the script names each unit in one line and goes on. In a running script of the program, the stop of the service also ends the uninstall script, before it deletes a file. The user then runs it again in a terminal. The topic `setup` says to run the removal and this script in a terminal, and not in a script of the program.
5. It deletes each recorded file that has the checksum of the record, and each folder with the name of the program that is then empty. If a unit file is gone, systemd then reads its units again.
6. It removes the program by the table below. If the command of another tool fails, the record and the script stay, the script names the command and ends with 1, and the user can run it again.
7. It deletes the record and itself.
8. It names each file that is still there, the program when it stays, and the folders of the configuration, the state, and the data.

The script resolves the folder of each recorded file once, shows the real path, and looks again directly before the delete. The real path must then be the one that it showed. It deletes a file only when all of these hold. Otherwise, the script leaves it there:

- The real folder is below the real home folder.
- No link stands in place of the file, or of a folder with the name of the program, such as `agents-army` or `agents-army-tasks`. A link above these folders is no reason to stop.
- It is a plain file, and nobody edited it.

| How the program was installed            | What the script does                                                         |
| ---------------------------------------- | ---------------------------------------------------------------------------- |
| a profile of Nix, by `nix profile`       | it runs `nix profile remove` for this entry                                  |
| `cargo install`                          | it runs `cargo uninstall` with the folder of this installation               |
| the shell installer, by its receipt      | it deletes the program and the receipt                                       |
| a profile of `nix-env`                   | the program stays. The script names the command `nix-env --uninstall` for it |
| a configuration of NixOS or home-manager | the program stays. The script names the entry to delete there                |
| each other way, such as by hand          | the program stays, and the script names its path                             |

The shell installer leaves its receipt at `$XDG_CONFIG_HOME/agents-army/agents-army-receipt.json`. It belongs to the installer. The program never reads or changes it, also with `agents-army uninstall`. The script deletes it only together with the program that it names, and only when `agents-army` is the one program in it. Otherwise, both stay. The receipt has no checksum, so the script deletes this program without one. The files of the installer that set `PATH` stay. The script looks for `env.sh` and `env.fish` in the folder of the receipt, also when the receipt is missing. If the receipt has `cargo-home` as its `install_layout`, the script also looks for `env` and `env.fish` in the folder `install_prefix`, and says that other programs can use these two. It looks in no other folder. It names each of these files that is there, and says that it stays and that a file of the shell can read it.

The topic `setup` of `agents-army docs` states the update and the removal for each way: a release binary, `cargo install`, and a package of another tool, with a profile of Nix as its example. For a package of another tool, it says that the package belongs to the user.

It says of the updates: `After an update with cargo install, with the shell installer, or by a new file in the same place, the service restarts by itself. With a profile of Nix, NixOS, home-manager, or another tool that gives a link a new target, run agents-army service restart after each update, or let your configuration run it. If agents-army says that the versions differ, run the same command.` It also names the case of a link into the build folder of a project: each build of that project restarts the service. An agent that can write this file then chooses at once what the service runs outside its sandbox.

## What the program needs

Rule: `program:manual-is-inside`

`agents-army docs setup` prints this list before the steps of the setup, and the skill `agents-army-setup` goes through it. The topic `first-day` also says to install a copy that no agent can write, before it names `agents-army setup`. Each row names the place of its fact. Where a row says `none`, `agents-army doctor` does not show the need. What stands neither here nor in the list of the contract of `SPEC-agents.md` is the choice of the user, by `program:agent-stays-as-configured`.

Every user needs these:

| Need                                                                       | Why, and how to set it                                                                                                                                                                                                                     | Place of the fact                                                       | Check                                                                    |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Linux with a systemd of the user                                           | its unit starts the service, and it opens each tab. Without it, `agents-army service run` starts the service, and a soldier opens only with `--here`                                                                                       | `service:missing-service-is-named`, `places:any-terminal-works`         | `agents-army doctor service`                                             |
| `XDG_RUNTIME_DIR`                                                          | the sockets stand there. The login of the user on the host sets it                                                                                                                                                                         | `program:files-follow-the-xdg-folders`                                  | `agents-army doctor service`                                             |
| `git`                                                                      | soldiers of a project and the history of the items use it. The user installs it                                                                                                                                                            | the outside programs in the contract of `SPEC-program.md`               | `agents-army doctor service`                                             |
| `systemctl`                                                                | the setup and a restart of the service use it. It comes with systemd                                                                                                                                                                       | the outside programs in the contract of `SPEC-program.md`               | none. A command that needs it names it before it changes anything        |
| `agents-army` in a new login shell, as the same file that the service runs | soldiers and scripts start with the environment of that shell. The user sets `PATH` in the files of the shell. Install a copy that no agent can write: an agent that can write this file chooses what the service runs outside its sandbox | `soldiers:environment-is-clean`, `scripts:script-environment-is-stated` | `agents-army doctor service`                                             |
| the unit, and a service that runs                                          | each command of a soldier goes to the service. `agents-army setup` writes and starts it                                                                                                                                                    | `setup:setup-ends-with-a-running-service`                               | `agents-army doctor service`                                             |
| a state folder that the program can write                                  | the state stands there. The user corrects the rights of the folder                                                                                                                                                                         | the files in the contract of `SPEC-service.md`                          | `agents-army doctor service`                                             |
| a configuration with no mistake                                            | a mistake stops what uses the value. The user corrects the line that the check names                                                                                                                                                       | `config:mistake-is-found-before-the-start`                              | `agents-army doctor config`                                              |
| an agent that is installed and has an entry in `agents.list`               | each soldier runs in one. With no list, the entry is `claude`                                                                                                                                                                              | `agents:command-comes-only-from-the-list`                               | `agents-army doctor agents`                                              |
| a login in that agent                                                      | without it, the agent does no work. The user logs in inside the agent                                                                                                                                                                      | `soldiers:start-is-confirmed`                                           | none. An opening and `agents-army agent test` show the text of the agent |

These depend on the agent:

| Need                                                            | For                                                                                                                              | Why, and how to set it                                                                                                                                                                                                      | Place of the fact                   | Check                                                                                                                                                   |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a version that works, and the versions of the trials            | an agent with `version.lowest`, such as Claude Code and claude-session, and Claude Code, Codex, and codex-session for the trials | an agent below `version.lowest` lacks something that the profile uses. The user updates it. For Claude Code and Codex, the contract names the version of the trials, and nobody tried a newer Claude Code or an older Codex | the contract of `SPEC-agents.md`    | `agents-army doctor agents`. For codex-session, it looks at the version of its Codex only, and for claude-session at the version of claude-session only |
| the settings of the agent                                       | an agent with `settings`                                                                                                         | they send the events. `agents-army agent settings <agent>` prints them with their file. For claude-session and codex-session, the used profile or recipe also names the layer `agents-army`                                 | `agents:settings-are-only-printed`  | `agents-army doctor agents` for the file, and none for the layer                                                                                        |
| no `disableSideloadFlags`                                       | Claude Code, claude-session                                                                                                      | with it, Claude Code does not start with the plugin of the program. An administrator sets it and can take it away                                                                                                           | the contract of `SPEC-agents.md`    | `agents-army doctor agents`                                                                                                                             |
| a yes to the question of trust in the folder of the work        | Claude Code, Codex, pi, and the two programs that start one of them                                                              | before it, the soldier does no work. The user answers in the tab                                                                                                                                                            | the contract of `SPEC-agents.md`    | none. The opening or a stuck item names the tab                                                                                                         |
| trust in each hook of the program, also the one for `Interrupt` | Codex, codex-session                                                                                                             | Codex skips a hook with no trust. The user answers the question of Codex                                                                                                                                                    | the contract of `SPEC-agents.md`    | none. An opening names a missing report, and nothing shows a missing trust in `Interrupt` alone                                                         |
| a sandbox of the agent that lets its commands reach the service | an agent with `sandbox.args`, such as Codex                                                                                      | the default sandbox of Codex closes the way to the service. A user whose agent passes the test sets nothing. For each other user, the contract names the setting                                                            | `agents:own-sandbox-is-tested`      | `agents-army doctor agents`                                                                                                                             |
| the needs of a tool around the agent                            | a user with a sandbox or a container around an agent                                                                             | the tool has to open them. `agents-army sandbox needs` prints them                                                                                                                                                          | `sandbox:needs-are-few-and-printed` | `agents-army doctor sandbox`, in a soldier inside the tool                                                                                              |

The program works without these, and one part of it does not:

| Need                                                                                       | For                                                                                                                       | Place of the fact                                         | Check                                                            |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- | ---------------------------------------------------------------- |
| messages between sessions that come in: `crossSessionInbound` does not refuse or hold them | the notice after Esc, in Claude Code and claude-session. Without it, a message waits until the user types                 | the contract of `SPEC-agents.md`                          | `agents-army doctor agents`, after such a notice did not arrive  |
| an entry with `--profile`, whose profile turns the notifications off                       | no desktop notification of a captain, a lieutenant, or a worker, in claude-session. Without it, each of them can show one | the contract of `SPEC-agents.md`                          | `agents-army doctor agents` states the gap, also after this step |
| `uv`                                                                                       | scripts in Python                                                                                                         | the outside programs in the contract of `SPEC-program.md` | `agents-army doctor scripts`                                     |
| the network, for what `uv` gets: Python, the tools of the checks, and the packages         | the first script in Python, and each new package                                                                          | `program:no-data-leaves-the-host`                         | none                                                             |
| a terminal with a profile, such as `kitty`                                                 | tabs. Without one, a soldier opens in the terminal of the user                                                            | `places:any-terminal-works`                               | `agents-army doctor places`                                      |
| for `kitty`, its remote control and a socket in `$XDG_RUNTIME_DIR/kitty/`                  | only a window that the user opened, so that the program finds it. A window of the program has both                        | the contract of `SPEC-places.md`                          | `agents-army doctor places`                                      |
| a desktop with a profile, and the names of its desktops                                    | windows on a chosen desktop                                                                                               | `places:unknown-desktop-opens-nothing`                    | `agents-army doctor places`                                      |
| a notification service                                                                     | the desktop notification                                                                                                  | `inbox:one-notification-for-all`                          | `agents-army doctor service`                                     |
