# Doctor interface contract

The public interface of `SPEC-doctor.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command              | Flag or argument | Value                 | Default                                   | Rule                                  |
| -------------------- | ---------------- | --------------------- | ----------------------------------------- | ------------------------------------- |
| `agents-army doctor` | `<category>`     | one of the categories | every category, in the order of the table | `doctor:category-runs-alone`          |
| `agents-army doctor` | `--json`         | none                  | off                                       | `doctor:each-problem-has-a-next-step` |

## Categories

| Category  | Checks                                                                                                                                          | Rule                         |
| --------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| `service` | the unit, the sockets, the version, the files of the state, the `agents-army` of a new login shell, and the service of the desktop notification | `doctor:category-runs-alone` |
| `config`  | each file, key, value, and rule                                                                                                                 | `doctor:category-runs-alone` |
| `agents`  | each agent in use: the program, its version, its settings, and its gaps                                                                         | `doctor:category-runs-alone` |
| `sandbox` | inside a sandbox, each need, and what is open without a need                                                                                    | `doctor:category-runs-alone` |
| `places`  | the terminal, the desktop, and the names of the desktops in the configuration                                                                   | `doctor:category-runs-alone` |
| `scripts` | `uv`, the script environment, and the tools of the checks                                                                                       | `doctor:category-runs-alone` |

These results are fixed:

| What the check finds                                                                                                                                                                                                                                                                                | Result                                    |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `uv` is missing, and a script in Python waits                                                                                                                                                                                                                                                       | `failed`                                  |
| `uv` is missing, and no script in Python waits                                                                                                                                                                                                                                                      | `note`                                    |
| the script environment is not built yet. The first check of a script in Python builds it                                                                                                                                                                                                            | `note`                                    |
| a new login shell of the user finds no `agents-army`, or, after each link, another file than the program of the service. The next step names both paths                                                                                                                                             | `failed`                                  |
| no service shows a notification, `inbox.notify` is `true`, and the systemd of the user holds `DISPLAY` or `WAYLAND_DISPLAY`                                                                                                                                                                         | `failed`                                  |
| no service shows a notification, `inbox.notify` is `true`, and the systemd of the user holds neither, as on a host with no desktop                                                                                                                                                                  | `note`                                    |
| no service shows a notification, and `inbox.notify` is `false`                                                                                                                                                                                                                                      | `note`                                    |
| the service of the program runs, and gives no answer within 10 seconds to a question that needs no look at the host. The next step names `agents-army service restart --now`, which also works then, and says that this command ends each running script as `interrupted`                           | `failed`, for the check of the service    |
| an event gave the id of a conversation that is not an own one of its session, by `service:file-is-read-as-the-caller`. The check names the session, and the other one that has it or had it. The next step names `agents-army resume`, or `agents-army adopt --conversation` when no session had it | `note`                                    |
| an agent in use is older than `version.lowest`. The next step names the lowest version that works                                                                                                                                                                                                   | `failed`                                  |
| the `version.args` of an agent in use fails, or prints no number. The check shows its output                                                                                                                                                                                                        | `failed`                                  |
| the file that `agents-army agent settings` names for an agent in use is missing, or holds no call of `agents-army event` that the profile needs. The next step names `agents-army agent settings`                                                                                                   | `failed`                                  |
| the profile of an agent in use has `message.after_stop`, such as the one of Codex, so its messages wait after Esc for a text of the user                                                                                                                                                            | `note`                                    |
| a notice after Esc did not arrive in an agent, by the contract of `SPEC-agents.md`. The next step names the setting for messages between sessions and the inbox                                                                                                                                     | `note`                                    |
| Claude Code is newer than the last version in which the notice after Esc was tried. The check names that version                                                                                                                                                                                    | `note`                                    |
| `places.terminal` or `places.desktop` names a profile whose action fails                                                                                                                                                                                                                            | `failed`                                  |
| no terminal profile fits, and `places.terminal` is not set                                                                                                                                                                                                                                          | `note`                                    |
| a terminal profile is in use, and a session runs in a terminal of the user that a complete `list` does not show. The next step says how `list` finds it, for `kitty` with its remote control and a socket in `$XDG_RUNTIME_DIR/kitty/`                                                              | `note`                                    |
| a key of `places` names a desktop that does not exist                                                                                                                                                                                                                                               | `failed`                                  |
| the desktop profile gives no names, so the check cannot compare the keys of `places`                                                                                                                                                                                                                | `note`                                    |
| the program cannot write a folder of its state                                                                                                                                                                                                                                                      | `failed`                                  |
| inside a sandbox, a need of every session is closed                                                                                                                                                                                                                                                 | `failed`                                  |
| inside a sandbox, a need only for scripts in Python is closed                                                                                                                                                                                                                                       | `note`                                    |
| inside a sandbox, a need only for the plugin or the rules file of an agent is closed, and the agent of this session uses it                                                                                                                                                                         | `failed`                                  |
| inside a sandbox, a need only for the plugin or the rules file of an agent is closed, and the agent of this session does not use it                                                                                                                                                                 | `note`                                    |
| inside a sandbox, a part of the state or another socket of the program is open that no session needs                                                                                                                                                                                                | `note`                                    |
| `agents-army doctor sandbox` runs outside a session                                                                                                                                                                                                                                                 | `skipped`, for each check from the inside |

Here, an agent is in use when a session that is not archived has it, or when a key in a configuration file of the user names it: `agents.default`, `ranks.<rank>.agent`, or one of `agent` and `ranks.<rank>.agent` of a project. For an agent that only a default value names, the same finding is a `note` with the same next step.

No check gives `ok` or `failed` for something that nobody saw. Each look at the host has its own limit of 10 seconds, and a look that passes it counts as one that cannot tell. The files of the program itself are no part of the host. `doctor` searches no history of the items: for the highest number of a letter, it shows what the service found when it last looked, or says that no such look ended yet. When a look found one part and cannot tell another one, the result is a `note`, and its text names both. For example, no service shows a notification, and the program cannot tell whether a desktop runs, because `systemctl` is missing, fails, or passes the limit. When nobody could look at all, the result is `skipped` where another check names the cause as `failed`, such as a service that does not run or gives no answer. Where no other check does, it is a `note`, such as for a session bus that a running service cannot reach. In both cases, the text says what nobody saw, and the cause.

The service of the program looks for the notification service, because it sends the notifications. It also makes each other look at the host, such as for the settings file and the version of an agent, for `agents-army` in a new login shell, for `uv`, and for the terminal and the desktop. Only the checks of the category `sandbox` look from the inside. So each other result is the same in a sandbox and over SSH. The command looks itself only while the service does not run or gives no answer. For a command of a session, a look of its own can meet its sandbox. So what it does not find, cannot read, cannot write, or cannot run there counts as something that nobody saw, and gives `skipped`. `DISPLAY` or `WAYLAND_DISPLAY` with an empty value counts as not held.

The check of a version starts no session of an agent, by the field `version.args` of a profile.

## Machine output

### `agents-army doctor --json`

- Stream: stdout
- Format: one JSON object with `schema_version` and `checks`
- Rule: `doctor:each-problem-has-a-next-step`

| Field      | Type           | Always present | Meaning                              |
| ---------- | -------------- | -------------- | ------------------------------------ |
| `category` | string         | yes            | the category                         |
| `check`    | string         | yes            | a fixed name of the check            |
| `result`   | string         | yes            | `ok`, `note`, `skipped`, or `failed` |
| `text`     | string         | yes            | what the check found                 |
| `next`     | string or null | yes            | the next step                        |
