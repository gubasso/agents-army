# Doctor interface contract

The public interface of `SPEC-doctor.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command              | Flag or argument | Value                 | Default                                   | Rule                                  |
| -------------------- | ---------------- | --------------------- | ----------------------------------------- | ------------------------------------- |
| `agents-army doctor` | `<category>`     | one of the categories | every category, in the order of the table | `doctor:category-runs-alone`          |
| `agents-army doctor` | `--json`         | none                  | off                                       | `doctor:each-problem-has-a-next-step` |

## Categories

| Category  | Checks                                                                                                  | Rule                         |
| --------- | ------------------------------------------------------------------------------------------------------- | ---------------------------- |
| `service` | the unit, the sockets, the version, the files of the state, and the service of the desktop notification | `doctor:category-runs-alone` |
| `config`  | each file, key, value, and rule                                                                         | `doctor:category-runs-alone` |
| `agents`  | each agent in use: the program, its version, its settings, and its gaps                                 | `doctor:category-runs-alone` |
| `sandbox` | inside a sandbox, each need, and what is open without a need                                            | `doctor:category-runs-alone` |
| `places`  | the terminal, the desktop, and the names of the desktops in the configuration                           | `doctor:category-runs-alone` |
| `scripts` | `uv`, the script environment, and the tools of the checks                                               | `doctor:category-runs-alone` |

These results are fixed:

| What the check finds                                                                                                               | Result                                               |
| ---------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `uv` is missing, and a script in Python waits                                                                                      | `failed`                                             |
| `uv` is missing, and no script in Python waits                                                                                     | `note`                                               |
| the script environment is not built yet. The first check of a script in Python builds it                                           | `note`                                               |
| no service shows a notification, `inbox.notify` is `true`, and the systemd of the user holds `DISPLAY` or `WAYLAND_DISPLAY`        | `failed`                                             |
| no service shows a notification, `inbox.notify` is `true`, and the systemd of the user holds neither, as on a host with no desktop | `note`                                               |
| no service shows a notification, and `inbox.notify` is `false`                                                                     | `note`                                               |
| the service of the program runs, and cannot reach the session bus to look for the notification service                             | `note`                                               |
| the service of the program does not run, and the command cannot reach the session bus either                                       | `skipped`, for the check of the notification service |
| an agent in use is older than `version.lowest`. The next step names the lowest version that works                                  | `failed`                                             |
| the `version.args` of an agent in use fails, or prints no number. The check shows its output                                       | `failed`                                             |
| `places.terminal` or `places.desktop` names a profile whose action fails                                                           | `failed`                                             |
| no terminal profile fits, and `places.terminal` is not set                                                                         | `note`                                               |
| a key of `places` names a desktop that does not exist                                                                              | `failed`                                             |
| the desktop profile gives no names, so the check cannot compare the keys of `places`                                               | `note`                                               |
| the program cannot write a folder of its state                                                                                     | `failed`                                             |
| inside a sandbox, a need of every session is closed                                                                                | `failed`                                             |
| inside a sandbox, a need only for scripts in Python is closed                                                                      | `note`                                               |
| inside a sandbox, a need only for the plugin of an agent is closed, and the agent of this session has that plugin                  | `failed`                                             |
| inside a sandbox, a need only for the plugin of an agent is closed, and the agent of this session has no plugin                    | `note`                                               |
| inside a sandbox, a part of the state or another socket of the program is open that no session needs                               | `note`                                               |
| `agents-army doctor sandbox` runs outside a session                                                                                | `skipped`, for each check from the inside            |

The service of the program looks for the notification service, because it sends the notifications. So the result is the same in a sandbox and over SSH. The command looks itself only while the service does not run.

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
