# Scripts interface contract

The public interface of `SPEC-scripts.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                              | Flag or argument | Value                                                                              | Default                          | Rule                                       |
| ------------------------------------ | ---------------- | ---------------------------------------------------------------------------------- | -------------------------------- | ------------------------------------------ |
| `agents-army script new <slug>`      | `<file>`         | a script file, or `-` for steps on stdin                                           | required                         | `scripts:script-is-shown-before-the-start` |
| `agents-army script new <slug>`      | `--reason`       | one line                                                                           | the reason in the file           | `scripts:script-is-shown-before-the-start` |
| `agents-army script new <slug>`      | `--needs`        | a slug, or `<soldier>/<slug>`, repeatable                                          | none                             | `queue:needs-run-first`                    |
| `agents-army script new <slug>`      | `--timeout`      | a duration, such as `90s`, `30m`, or `2h`. A number with no unit counts as seconds | the limit in the file, else none | `scripts:time-limit-ends-a-script`         |
| `agents-army script done <slug>`     | none             | none                                                                               | none                             | `scripts:done-keeps-a-needed-script`       |
| `agents-army script withdraw <slug>` | none             | none                                                                               | none                             | `scripts:withdrawn-script-is-skipped`      |
| `agents-army script show <slug>`     | `--json`         | none                                                                               | off                              | `scripts:result-reaches-its-soldier-once`  |
| `agents-army script show <slug>`     | `--output`       | the number of a step                                                               | none                             | `scripts:result-reaches-its-soldier-once`  |

When it queues a script, `agents-army script new` prints only the line `id=s<number>` on stdout. A new version keeps the id, also after `withdrawn`. Only a soldier with a rank can send a script. The program refuses the user, and it refuses an agent with no rank and names `agents-army adopt`.

A slug has 1 to 64 characters of `a-z`, `0-9`, and `-`. Two soldiers can use the same one. Each `<slug>` can also be `<soldier>/<slug>`, and a call of the user with a slug that two soldiers use is refused with both names. A duration is above 0.

When several soldiers had one name, `<soldier>/<slug>` and a plain `<slug>` name only a script of the last soldier that got it. A script of an earlier one starts in the dashboard, or with `agents-army run` and no slug. A need keeps the script that it named when it was sent.

## Files

| Path                                        | Holds                                                                                                                                       | Rule                              |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| `$XDG_STATE_HOME/agents-army/scripts/<id>/` | the copy of a queued script, with the same bytes as the sent text, in `steps.yaml` or `script.py`. Only a check of this rule needs the path | `scripts:runs-exactly-as-checked` |

## Configuration keys

| Key                   | Type            | Default                                                                                 | Allowed values                      | Rule                                           |
| --------------------- | --------------- | --------------------------------------------------------------------------------------- | ----------------------------------- | ---------------------------------------------- |
| `run.command_timeout` | duration        | `10m`                                                                                   | a duration                          | `script-files:failed-command-stops-the-script` |
| `run.watch`           | list of strings | an empty list                                                                           | patterns in the syntax of gitignore | `scripts:changed-tools-show-first`             |
| `run.variables`       | list of strings | `SSH_AUTH_SOCK`, `DISPLAY`, `WAYLAND_DISPLAY`, `XAUTHORITY`, `DBUS_SESSION_BUS_ADDRESS` | names of variables                  | `scripts:script-environment-is-stated`         |

The section of a project can hold `run.watch` too, as in the example. This list then counts alone for that project, by `config:highest-level-wins`. No file of a repository gives a value, by `config:project-changes-nothing`. No command writes a list by itself, also not `agents-army setup`. The skill `agents-army-setup` helps the user to build one. The topic `scripts` of `agents-army docs` says in one sentence that, with an empty list, a change of a git hook or of a `justfile` shows nowhere before a script starts. It also says that a script does not restart the service, does not remove the program, and starts no other script. An update with a new file in the same place restarts the service by itself after the script. After each other update by a script, the user runs `agents-army service restart` in a terminal when the script ended. A configuration that runs this command gets the refusal inside the script, or waits for the script. The program does not see such a call when it comes through another service, such as with `systemd-run --user`, with `ssh` to the same host, or from a container. Such a restart waits until the script ends. If the script waits for that call, only a stop by the user or its time limit ends it.

```toml
[projects."~/Projects/shop".run]
watch = ["justfile", ".envrc", ".git/hooks/"]
```

Each program that the service starts gets the default action of each signal, by `scripts:script-environment-is-stated` and `soldiers:environment-is-clean`.

## Machine output

### `agents-army script show <slug> --json`

- Stream: stdout
- Format: one JSON object
- Rule: `scripts:result-reaches-its-soldier-once`

```json
{
  "schema_version": 1,
  "id": "s7",
  "slug": "push-login",
  "soldier": "worker-login",
  "state": "failed",
  "exit_code": 1,
  "reason": null,
  "steps": []
}
```

| Field       | Type            | Always present | Meaning                                                               |
| ----------- | --------------- | -------------- | --------------------------------------------------------------------- |
| `id`        | string          | yes            | the id of the script                                                  |
| `slug`      | string          | yes            | the name of the script                                                |
| `soldier`   | string          | yes            | the soldier that sent it                                              |
| `state`     | string          | yes            | one of the states below                                               |
| `exit_code` | integer or null | yes            | the exit code of the script, or null when it has none                 |
| `reason`    | string or null  | yes            | why the program ended, held, or blocked it                            |
| `steps`     | list of objects | yes            | the record of each step, as the contract of the script files gives it |

| State         | Meaning                                                          |
| ------------- | ---------------------------------------------------------------- |
| `waiting`     | it waits for its start by the user                               |
| `queued`      | the user started it, and it waits for a need or for a free place |
| `held`        | a check or a change stops it until its soldier acts              |
| `blocked`     | a script that it needs did not end as `ok`                       |
| `running`     | it runs                                                          |
| `ok`          | it ended with the exit code 0                                    |
| `failed`      | it ended with another exit code, or passed its time limit        |
| `interrupted` | the user stopped it, a signal ended it, or its run ended early   |
| `withdrawn`   | its soldier took it back before it ran                           |

## The default branch

The default branch of a repository is the remote-tracking branch that `origin/HEAD` names, such as `origin/main`. If `origin/HEAD` is missing or its branch does not exist, it is the local branch that `init.defaultBranch` names, else the local `main`, else the local `master`. If none of them exists, the repository has no default branch, by `scripts:changed-tools-show-first`.
